//! The sounds of the agents: one when an agent needs an answer, one when it
//! finishes, also when its terminal is on the screen (owner, 2026-12-25; herdr
//! is silent then). Which change is worth one is `nexus_core::agents::sound_of`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task};
use nexus_core::agents::{AgentSound, AgentState, sound_of};
use nexus_core::workspace::{SessionId, Workspace, WorkspaceEvent};

/// An agent has finished when it is at rest for this long: between two steps
/// of its work it can look so for a moment.
const AT_REST: Duration = Duration::from_secs(1);

/// Plays one sound, without waiting for its end.
pub trait Player: Send + Sync + 'static {
    fn play(&self, sound: AgentSound);
}

/// herdr's sounds (github.com/herdrdev/herdr, Apache-2.0, see
/// `assets/sounds/LICENSE-herdr`), made from MP3 into WAV: Windows plays those
/// from memory.
#[cfg_attr(not(any(test, target_os = "windows")), allow(dead_code))]
fn wave(sound: AgentSound) -> &'static [u8] {
    match sound {
        AgentSound::Finished => include_bytes!("../../assets/sounds/agent_finished.wav"),
        AgentSound::NeedsYou => include_bytes!("../../assets/sounds/agent_needs_you.wav"),
    }
}

/// The sounds of this system. None in a test, and none off Windows.
pub fn system_player() -> Arc<dyn Player> {
    #[cfg(all(target_os = "windows", not(test)))]
    {
        struct Windows;
        impl Player for Windows {
            fn play(&self, sound: AgentSound) {
                // On its own thread: to open the sound device can take a
                // while. A sound that still plays gives way to the new one.
                std::thread::spawn(move || play_wave(wave(sound)));
            }
        }
        Arc::new(Windows)
    }
    #[cfg(any(not(target_os = "windows"), test))]
    {
        struct Silent;
        impl Player for Silent {
            fn play(&self, _: AgentSound) {}
        }
        Arc::new(Silent)
    }
}

/// Plays a WAV file held in memory to its end. Without a sound device
/// nothing happens.
#[cfg(target_os = "windows")]
#[cfg_attr(test, allow(dead_code))]
fn play_wave(wave: &'static [u8]) -> bool {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
    use windows::core::PCWSTR;
    // SAFETY: with SND_MEMORY the pointer is a whole WAV file, which is
    // static and is only read.
    unsafe { PlaySoundW(PCWSTR(wave.as_ptr().cast()), None, SND_MEMORY | SND_NODEFAULT | SND_SYNC) }.as_bool()
}

pub struct AgentSounds {
    workspace: Workspace,
    player: Arc<dyn Player>,
    states: HashMap<SessionId, AgentState>,
    /// The agents that came to rest a moment ago.
    at_rest: HashMap<SessionId, Task<()>>,
    _events: Task<()>,
}

impl AgentSounds {
    pub fn new(workspace: Workspace, player: Arc<dyn Player>, cx: &mut Context<Self>) -> Self {
        let mut events = workspace.subscribe();
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let (WorkspaceEvent::AgentChanged { id } | WorkspaceEvent::Closed { id }) = event else { continue };
                if this.update(cx, |this, cx| this.on_agent(id, cx)).is_err() {
                    break;
                }
            }
        });
        AgentSounds { workspace, player, states: HashMap::new(), at_rest: HashMap::new(), _events: events }
    }

    fn on_agent(&mut self, id: SessionId, cx: &mut Context<Self>) {
        let now = self.state(id);
        let before = match now {
            Some(state) => self.states.insert(id, state),
            None => self.states.remove(&id),
        };
        // Only its title changed.
        if before == now {
            return;
        }
        self.at_rest.remove(&id);
        match sound_of(before, now) {
            Some(AgentSound::NeedsYou) => self.play(AgentSound::NeedsYou),
            Some(AgentSound::Finished) => {
                let rest = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(AT_REST).await;
                    let _ = this.update(cx, |this, _| {
                        if this.state(id) == Some(AgentState::Idle) {
                            this.play(AgentSound::Finished);
                        }
                        this.at_rest.remove(&id);
                    });
                });
                self.at_rest.insert(id, rest);
            }
            None => {}
        }
    }

    fn state(&self, id: SessionId) -> Option<AgentState> {
        self.workspace.agent(id).map(|agent| agent.state)
    }

    fn play(&self, sound: AgentSound) {
        let settings = self.workspace.settings();
        let on = settings.lock().unwrap_or_else(|e| e.into_inner()).get().agent_sounds;
        if on {
            self.player.play(sound);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Entity, TestAppContext, VisualTestContext, Window};
    use nexus_core::agents::AgentState::{Idle, Waiting, Working};
    use nexus_core::agents::{AgentInfo, AgentKind};
    use nexus_core::paths::AppPaths;
    use nexus_core::settings::SettingsStore;
    use nexus_core::workspace::WorkspaceConfig;
    use std::sync::Mutex;

    impl gpui::Render for AgentSounds {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
            gpui::div()
        }
    }

    #[derive(Default)]
    struct Fake(Mutex<Vec<AgentSound>>);

    impl Player for Fake {
        fn play(&self, sound: AgentSound) {
            self.0.lock().unwrap().push(sound);
        }
    }

    struct Rig {
        _sounds: Entity<AgentSounds>,
        player: Arc<Fake>,
        workspace: Workspace,
        id: SessionId,
    }

    impl Rig {
        fn agent(&self, state: Option<AgentState>, cx: &mut VisualTestContext) {
            let info = |state| AgentInfo { kind: AgentKind::Claude, state, title: None };
            self.workspace.pin_agent(self.id, state.map(info));
            cx.run_until_parked();
        }

        /// What was heard since the last call.
        fn heard(&self) -> Vec<AgentSound> {
            std::mem::take(&mut *self.player.0.lock().unwrap())
        }
    }

    fn rig(cx: &mut TestAppContext) -> (Rig, &mut VisualTestContext) {
        // The workspace has threads of its own.
        cx.executor().allow_parking();
        let home = std::env::temp_dir().join(format!("nexus-sounds-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let workspace = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(&home, &home.join("Documents")),
            prompter: Arc::new(nexus_core::known_hosts::RejectAll),
            runtime: None,
        });
        let id = workspace.open_session("sess_local_default", (80, 24)).unwrap();
        let player = Arc::new(Fake::default());
        let (ws, p) = (workspace.clone(), player.clone());
        let (sounds, cx) = cx.add_window_view(move |_, cx| AgentSounds::new(ws, p, cx));
        (Rig { _sounds: sounds, player, workspace, id }, cx)
    }

    fn wait(by: Duration, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(by);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_question_is_heard_at_once(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        rig.agent(Some(Working), cx);
        assert_eq!(rig.heard(), []);
        rig.agent(Some(Waiting), cx);
        assert_eq!(rig.heard(), [AgentSound::NeedsYou]);
        rig.workspace.close_session(rig.id);
    }

    #[gpui::test]
    fn an_agent_is_heard_once_it_stays_at_rest(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        rig.agent(Some(Working), cx);
        rig.agent(Some(Idle), cx);
        wait(AT_REST / 2, cx);
        assert_eq!(rig.heard(), []);
        // It went on: that was only a pause.
        rig.agent(Some(Working), cx);
        wait(AT_REST * 2, cx);
        assert_eq!(rig.heard(), []);
        rig.agent(Some(Idle), cx);
        wait(AT_REST, cx);
        assert_eq!(rig.heard(), [AgentSound::Finished]);
        wait(AT_REST * 5, cx);
        assert_eq!(rig.heard(), [], "once");
        rig.workspace.close_session(rig.id);
    }

    #[gpui::test]
    fn an_agent_that_leaves_is_silent(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        rig.agent(Some(Working), cx);
        rig.agent(Some(Idle), cx);
        rig.agent(None, cx);
        wait(AT_REST * 2, cx);
        assert_eq!(rig.heard(), []);
        // The same with its whole tab.
        rig.agent(Some(Working), cx);
        rig.agent(Some(Idle), cx);
        rig.workspace.close_session(rig.id);
        wait(AT_REST * 2, cx);
        assert_eq!(rig.heard(), []);
    }

    #[gpui::test]
    fn the_setting_turns_both_sounds_off(cx: &mut TestAppContext) {
        let (rig, cx) = rig(cx);
        SettingsStore::update_blocking(&rig.workspace.settings(), |s| s.agent_sounds = false).unwrap();
        rig.agent(Some(Waiting), cx);
        rig.agent(Some(Idle), cx);
        wait(AT_REST, cx);
        assert_eq!(rig.heard(), []);
        SettingsStore::update_blocking(&rig.workspace.settings(), |s| s.agent_sounds = true).unwrap();
        rig.agent(Some(Waiting), cx);
        assert_eq!(rig.heard(), [AgentSound::NeedsYou]);
        rig.workspace.close_session(rig.id);
    }

    #[test]
    fn both_sounds_are_short_wave_files() {
        for sound in [AgentSound::Finished, AgentSound::NeedsYou] {
            let bytes = wave(sound);
            assert_eq!((&bytes[..4], &bytes[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
            assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 8, bytes.len(), "whole");
        }
        assert_ne!(wave(AgentSound::Finished), wave(AgentSound::NeedsYou));
    }
}
