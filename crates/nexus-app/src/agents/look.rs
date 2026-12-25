//! How an agent looks: its icon and its texts, the same in a tab and in the
//! Agents panel.

use std::time::Duration;

use gpui::{AnyElement, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px, svg};
use nexus_core::agents::{AgentInfo, AgentKind, AgentState};

use crate::assets::IconName;
use crate::theme::palette::{AppPalette, Rgba8};

/// A working agent's icon turns in this many steps (design §6.4).
pub const SPIN_STEPS: u8 = 8;
pub const SPIN_TICK: Duration = Duration::from_millis(125);

const ICON_SIZE: f32 = 14.0;
const BADGE_SIZE: f32 = 5.0;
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentLook {
    pub icon: IconName,
    pub color: Rgba8,
    pub turning: bool,
    /// The dot that says it waits for an answer.
    pub badge: Option<Rgba8>,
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
        turning: info.state == AgentState::Working,
        badge: (info.state == AgentState::Waiting).then_some(p.warning),
    }
}

/// The drawing of the icon, `step` steps into its turn when it turns.
fn icon_path(look: &AgentLook, step: u8) -> SharedString {
    let step = if look.turning { step % SPIN_STEPS } else { 0 };
    look.icon.turned_path(u16::from(step) * 360 / u16::from(SPIN_STEPS))
}

pub fn agent_icon(selector: String, look: &AgentLook, step: u8) -> AnyElement {
    div()
        .debug_selector(move || selector)
        .relative()
        .flex_shrink_0()
        .size(px(ICON_SIZE))
        .child(
            svg()
                .path(icon_path(look, step))
                .size(px(ICON_SIZE))
                .text_color(look.color.hsla()),
        )
        .when_some(look.badge, |d, color| {
            d.child(div().absolute().right(px(-1.0)).bottom(px(-1.0)).size(px(BADGE_SIZE)).rounded_full().bg(color.hsla()))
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
    fn the_tooltip_names_session_agent_and_state() {
        let info = agent(AgentKind::Claude, AgentState::Working, Some("Release build"));
        assert_eq!(agent_tooltip("Debian", &info), "Debian · Claude Code · Working");
        assert_eq!(state_label(AgentState::Waiting), "Waiting");
        assert_eq!(state_label(AgentState::Idle), "Idle");
    }

    #[test]
    fn only_a_working_agent_turns_and_only_a_waiting_one_has_a_badge() {
        let look = |kind, state| agent_look(&agent(kind, state, None), p());
        let claude = Rgba8::hex(0xD97757);
        let want = AgentLook { icon: IconName::AgentClaude, color: claude, turning: true, badge: None };
        assert_eq!(look(AgentKind::Claude, AgentState::Working), want);
        assert_eq!(look(AgentKind::Claude, AgentState::Waiting), AgentLook { turning: false, badge: Some(p().warning), ..want });
        assert_eq!(look(AgentKind::Claude, AgentState::Idle), AgentLook { turning: false, color: claude.with_alpha(0.6), ..want });
        assert_eq!(icon_path(&want, 0), IconName::AgentClaude.path());
        assert_eq!(icon_path(&want, 3), IconName::AgentClaude.turned_path(135));
        assert_eq!(icon_path(&want, SPIN_STEPS), IconName::AgentClaude.path());
        assert_eq!(icon_path(&look(AgentKind::Claude, AgentState::Idle), 3), IconName::AgentClaude.path());
        let agy = look(AgentKind::Antigravity, AgentState::Working);
        assert_eq!((agy.icon, agy.color), (IconName::AgentAntigravity, Rgba8::hex(0x4F8DF7)));
        // OpenCode has no colour of its own: black and white, as the theme is.
        let opencode = look(AgentKind::OpenCode, AgentState::Working);
        assert_eq!((opencode.icon, opencode.color), (IconName::AgentOpenCode, p().text));
    }
}
