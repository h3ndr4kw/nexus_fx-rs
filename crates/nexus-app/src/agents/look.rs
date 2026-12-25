//! How an agent looks: its icon, the mark of its state and its texts, the same
//! in a tab, above its terminal and in the Agents panel.

use std::time::Duration;

use gpui::{AnyElement, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px, svg};
use nexus_core::agents::{AgentInfo, AgentKind, AgentState};
use nexus_core::workspace::SessionId;

use crate::assets::IconName;
use crate::theme::palette::{AppPalette, Rgba8};

/// The ring of a working agent turns in this many steps (design §6.4).
pub const SPIN_STEPS: u8 = 8;
pub const SPIN_TICK: Duration = Duration::from_millis(125);
/// How often the times in the panel are drawn anew while nothing turns.
pub const AGE_TICK: Duration = Duration::from_secs(30);

const ICON_SIZE: f32 = 14.0;
const STATUS_SIZE: f32 = 12.0;
const DOT_SIZE: f32 = 6.0;
/// The most characters of a title in a tab that is as wide as its text.
const AUTO_WIDTH_CHARS: usize = 40;

pub fn state_label(state: AgentState) -> &'static str {
    match state {
        AgentState::Waiting => "Waiting",
        AgentState::Working => "Working",
        AgentState::Idle => "Idle",
    }
}

/// What the agent works on, else its own name.
pub fn agent_label(info: &AgentInfo) -> String {
    info.title.clone().unwrap_or_else(|| info.kind.label().to_string())
}

/// The text of a tab: its agent's label, else the session's name.
pub fn tab_text(session_name: &str, agent: Option<&AgentInfo>, auto_width: bool) -> String {
    let Some(info) = agent else { return session_name.to_string() };
    let label = agent_label(info);
    if !auto_width || label.chars().count() <= AUTO_WIDTH_CHARS {
        return label;
    }
    label.chars().take(AUTO_WIDTH_CHARS - 1).chain(['…']).collect()
}

/// The session's name is here, as the tab does not show it.
pub fn agent_tooltip(session_name: &str, info: &AgentInfo) -> String {
    format!("{session_name} · {} · {}", info.kind.label(), state_label(info.state))
}

/// For how long, in the largest unit that fits.
pub fn time_text(time: Duration) -> String {
    match time.as_secs() {
        0..60 => "<1m".to_string(),
        s @ 60..3600 => format!("{}m", s / 60),
        s @ 3600..86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentLook {
    pub icon: IconName,
    pub color: Rgba8,
}

pub fn agent_look(info: &AgentInfo, p: &AppPalette) -> AgentLook {
    let (icon, color) = match info.kind {
        AgentKind::Claude => (IconName::AgentClaude, Rgba8::hex(0xD97757)),
        AgentKind::Antigravity => (IconName::AgentAntigravity, Rgba8::hex(0x4F8DF7)),
        AgentKind::OpenCode => (IconName::AgentOpenCode, p.text),
    };
    AgentLook {
        icon,
        color: if info.state == AgentState::Idle { color.with_alpha(0.6) } else { color },
    }
}

/// What tells an agent's state at the end of its tab, its line and its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusMark {
    /// Turns while the agent works.
    Ring,
    /// It waits for an answer.
    Dot,
}

pub fn status_mark(state: AgentState) -> Option<StatusMark> {
    match state {
        AgentState::Working => Some(StatusMark::Ring),
        AgentState::Waiting => Some(StatusMark::Dot),
        AgentState::Idle => None,
    }
}

/// Golden as in herdr, not the theme's warning: that is orange in some themes.
const RING_COLOR: Rgba8 = Rgba8::hex(0xE5C07B);

fn mark_color(mark: StatusMark, p: &AppPalette) -> Rgba8 {
    match mark {
        StatusMark::Ring => p.adaptive(RING_COLOR),
        StatusMark::Dot => p.error,
    }
}

/// The drawing of the ring, `step` steps into its turn.
fn ring_path(step: u8) -> SharedString {
    IconName::ProgressRing.turned_path(u16::from(step % SPIN_STEPS) * 360 / u16::from(SPIN_STEPS))
}

pub fn agent_icon(selector: String, look: &AgentLook) -> AnyElement {
    div()
        .debug_selector(move || selector)
        .flex_shrink_0()
        .size(px(ICON_SIZE))
        .child(svg().path(look.icon.path()).size(px(ICON_SIZE)).text_color(look.color.hsla()))
        .into_any_element()
}

/// The mark of the agent of `session`; an idle one has its place empty, so
/// that nothing moves when the state changes. `place` names it for the tests.
pub fn agent_status(place: &'static str, session: SessionId, state: AgentState, step: u8, p: &AppPalette) -> AnyElement {
    let selector = move |part: &str| format!("{place}-{part}-{}", session.0);
    let mark = status_mark(state);
    div()
        .debug_selector(move || selector("status"))
        .flex_shrink_0()
        .size(px(STATUS_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .when_some(mark, |d, mark| {
            let color = mark_color(mark, p).hsla();
            match mark {
                StatusMark::Ring => d.child(
                    div()
                        .debug_selector(move || selector("ring"))
                        .size(px(STATUS_SIZE))
                        .child(svg().path(ring_path(step)).size(px(STATUS_SIZE)).text_color(color)),
                ),
                StatusMark::Dot => {
                    d.child(div().debug_selector(move || selector("dot")).size(px(DOT_SIZE)).rounded_full().bg(color))
                }
            }
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::palette;
    use nexus_core::settings::AppTheme;

    fn agent(kind: AgentKind, state: AgentState, title: Option<&str>) -> AgentInfo {
        AgentInfo { kind, state, title: title.map(str::to_string) }
    }

    fn p() -> &'static AppPalette {
        palette(AppTheme::Dracula)
    }

    #[test]
    fn the_label_is_the_title_or_the_agents_name() {
        assert_eq!(agent_label(&agent(AgentKind::Claude, AgentState::Idle, Some("Release build"))), "Release build");
        assert_eq!(agent_label(&agent(AgentKind::Claude, AgentState::Idle, None)), "Claude Code");
        assert_eq!(agent_label(&agent(AgentKind::Antigravity, AgentState::Idle, None)), "Antigravity");
    }

    #[test]
    fn long_titles_are_cut_in_auto_width_only() {
        let long = "é".repeat(60);
        let info = agent(AgentKind::Claude, AgentState::Working, Some(&long));
        assert_eq!(tab_text("LOCAL", Some(&info), true), format!("{}…", "é".repeat(39)));
        assert_eq!(tab_text("LOCAL", Some(&info), false), long);
        let fits = "é".repeat(40);
        assert_eq!(tab_text("LOCAL", Some(&agent(AgentKind::Claude, AgentState::Working, Some(&fits))), true), fits);
        assert_eq!(tab_text(&long, None, true), long, "a session name is never cut");
    }

    #[test]
    fn times_are_short() {
        let text = |secs| time_text(Duration::from_secs(secs));
        assert_eq!([text(0), text(59)], ["<1m", "<1m"]);
        assert_eq!([text(60), text(11 * 60 + 40), text(3599)], ["1m", "11m", "59m"]);
        assert_eq!([text(3600), text(86_399)], ["1h", "23h"]);
        assert_eq!([text(86_400), text(3 * 86_400 + 5)], ["1d", "3d"]);
    }

    #[test]
    fn the_tooltip_names_session_agent_and_state() {
        let info = agent(AgentKind::Claude, AgentState::Working, Some("Release build"));
        assert_eq!(agent_tooltip("Debian", &info), "Debian · Claude Code · Working");
        assert_eq!(state_label(AgentState::Waiting), "Waiting");
        assert_eq!(state_label(AgentState::Idle), "Idle");
    }

    /// The ring is golden as herdr's, whatever the theme calls a warning, and
    /// an agent that waits is not taken for one that works.
    #[test]
    fn the_ring_is_golden_and_the_dot_red_in_every_theme() {
        for p in AppTheme::ALL.iter().map(|t| palette(*t)) {
            let ring = mark_color(StatusMark::Ring, p);
            if p.is_light {
                assert_eq!(ring, p.adaptive(Rgba8::hex(0xE5C07B)), "{:?}", p.theme);
            } else {
                assert_eq!(ring, Rgba8::hex(0xE5C07B), "{:?}", p.theme);
            }
            assert_eq!(mark_color(StatusMark::Dot, p), p.error, "{:?}", p.theme);
        }
    }

    #[test]
    fn a_working_agent_has_the_turning_ring_and_a_waiting_one_a_dot() {
        let look = |kind, state| agent_look(&agent(kind, state, None), p());
        let claude = Rgba8::hex(0xD97757);
        let want = AgentLook { icon: IconName::AgentClaude, color: claude };
        assert_eq!(look(AgentKind::Claude, AgentState::Working), want);
        assert_eq!(look(AgentKind::Claude, AgentState::Waiting), want);
        assert_eq!(look(AgentKind::Claude, AgentState::Idle), AgentLook { color: claude.with_alpha(0.6), ..want });
        assert_eq!(status_mark(AgentState::Working), Some(StatusMark::Ring));
        assert_eq!(status_mark(AgentState::Waiting), Some(StatusMark::Dot));
        assert_eq!(status_mark(AgentState::Idle), None);
        assert_eq!(ring_path(0), IconName::ProgressRing.path());
        assert_eq!(ring_path(3), IconName::ProgressRing.turned_path(135));
        assert_eq!(ring_path(SPIN_STEPS), IconName::ProgressRing.path());
        let agy = look(AgentKind::Antigravity, AgentState::Working);
        assert_eq!((agy.icon, agy.color), (IconName::AgentAntigravity, Rgba8::hex(0x4F8DF7)));
        // OpenCode has no colour of its own: black and white, as the theme is.
        let opencode = look(AgentKind::OpenCode, AgentState::Working);
        assert_eq!((opencode.icon, opencode.color), (IconName::AgentOpenCode, p().text));
    }
}
