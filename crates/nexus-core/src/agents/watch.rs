//! The watcher: one task per workspace that follows the agents in its
//! sessions (design §4.3). It looks only at sessions with new output, so a
//! quiet one costs nothing.

use std::collections::HashMap;
use std::sync::Weak;
use std::time::{Duration, Instant};

use tokio::task::JoinSet;
use tokio::time::MissedTickBehavior;

use super::process::Processes;
use super::rules::{Tracker, by_title, look, task_title};
use super::{AgentInfo, AgentKind};
use crate::terminal::actor::{Probe, TerminalHandle};
use crate::workspace::{Inner, SessionId};

const TICK: Duration = Duration::from_millis(500);
/// How often a quiet local agent is checked to be still there.
const RECHECK: Duration = Duration::from_secs(5);
/// A terminal that is busy longer than this is looked at in the next round.
const PROBE_WAIT: Duration = Duration::from_secs(1);

/// A connected session, as it was at the start of a round.
pub(crate) struct Subject {
    pub id: SessionId,
    pub generation: u64,
    pub is_local: bool,
    /// The PID of a local session's shell.
    pub shell: Option<u32>,
    pub terminal: TerminalHandle,
}

/// What is kept of a session from round to round.
struct Watched {
    generation: u64,
    /// The terminal's `activity` at the last look; `None` before the first
    /// one and when it got no answer.
    activity: Option<u64>,
    at: Instant,
    kind: Option<AgentKind>,
    tracker: Tracker,
}

impl Watched {
    fn new(generation: u64) -> Watched {
        Watched { generation, activity: None, at: Instant::now(), kind: None, tracker: Tracker::new() }
    }

    /// Takes in what a look found: the agent, and the terminal it was read
    /// from.
    fn found(&mut self, kind: Option<AgentKind>, probe: &Probe) -> Option<AgentInfo> {
        if self.kind != kind {
            self.kind = kind;
            self.tracker = Tracker::new();
        }
        let kind = kind?;
        let state = self.tracker.next(look(kind, &probe.title, &probe.screen));
        Some(AgentInfo { kind, state, title: task_title(kind, &probe.title) })
    }
}

fn due(watched: &Watched, activity: u64, is_local: bool, now: Instant) -> bool {
    watched.activity != Some(activity)
        || watched.tracker.unsure()
        // An agent that was killed may leave without a word.
        || (is_local && watched.kind.is_some() && now.duration_since(watched.at) >= RECHECK)
}

/// Follows the agents until the workspace is gone.
pub(crate) async fn watch(workspace: Weak<Inner>) {
    let mut kept: HashMap<SessionId, Watched> = HashMap::new();
    let mut processes = Processes::new();
    let mut ticks = tokio::time::interval(TICK);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        // Not held while waiting: the workspace ends with its last user.
        let Some(subjects) = workspace.upgrade().map(|w| w.agent_subjects()) else { return };
        kept.retain(|id, w| subjects.iter().any(|s| s.id == *id && s.generation == w.generation));
        let now = Instant::now();
        let mut looks = Vec::new();
        for subject in subjects {
            let watched = kept.entry(subject.id).or_insert_with(|| Watched::new(subject.generation));
            // Read before the look: what comes during it is looked at next.
            let activity = subject.terminal.activity();
            if due(watched, activity, subject.is_local, now) {
                watched.activity = Some(activity);
                watched.at = now;
                looks.push(subject);
            }
        }

        let shells: Vec<(SessionId, u32)> =
            looks.iter().filter(|s| s.is_local).filter_map(|s| Some((s.id, s.shell?))).collect();
        let mut local: HashMap<SessionId, AgentKind> = HashMap::new();
        if !shells.is_empty() {
            let task = tokio::task::spawn_blocking(move || {
                processes.refresh();
                let found = shells.into_iter().filter_map(|(id, shell)| Some((id, processes.agent_under(shell)?)));
                (found.collect(), processes)
            });
            (local, processes) = task.await.unwrap_or_else(|_| (HashMap::new(), Processes::new()));
        }

        let mut probes = JoinSet::new();
        for subject in looks {
            let kind = local.get(&subject.id).copied();
            probes.spawn(async move {
                // Without an agent there is nothing to read.
                let probe = if subject.is_local && kind.is_none() {
                    Some(Probe::default())
                } else {
                    tokio::time::timeout(PROBE_WAIT, subject.terminal.probe()).await.ok().flatten()
                };
                (subject, kind, probe)
            });
        }
        while let Some(done) = probes.join_next().await {
            let Ok((subject, kind, probe)) = done else { continue };
            let Some(watched) = kept.get_mut(&subject.id) else { continue };
            let Some(probe) = probe else {
                watched.activity = None;
                continue;
            };
            let kind = if subject.is_local { kind } else { by_title(watched.kind, &probe.title) };
            let agent = watched.found(kind, &probe);
            let Some(workspace) = workspace.upgrade() else { return };
            workspace.store_agent(subject.id, subject.generation, agent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentState;
    use crate::agents::rules::Seen;

    #[test]
    fn a_quiet_session_is_not_read_again() {
        let now = Instant::now();
        let looked = |ago: Duration, kind: Option<AgentKind>| {
            let mut w = Watched::new(1);
            w.activity = Some(7);
            w.at = now - ago;
            w.kind = kind;
            w
        };
        let agent = Some(AgentKind::Claude);
        assert!(due(&Watched::new(1), 0, true, now), "never looked at");
        assert!(due(&looked(TICK, None), 8, true, now), "new output");
        assert!(!due(&looked(RECHECK, None), 7, true, now));
        assert!(due(&looked(RECHECK, agent), 7, true, now), "its process may be gone");
        assert!(!due(&looked(RECHECK - TICK, agent), 7, true, now));
        assert!(!due(&looked(RECHECK, agent), 7, false, now), "over SSH only the title tells");
        let mut unsure = looked(TICK, agent);
        unsure.tracker.next(Seen::State(AgentState::Working));
        unsure.tracker.next(Seen::Nothing);
        assert!(due(&unsure, 7, false, now));
    }
}
