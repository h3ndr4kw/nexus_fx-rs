//! The coding agents (Claude Code, Antigravity, OpenCode) that run in the sessions:
//! which one a session has, what it is doing and what it is working on
//! (`docs/superpowers/specs/2026-12-25-nexus-fx-rs-agent-tabs-design.md`).
//!
//! Another agent takes a variant here, its rules and its title in `rules.rs`
//! and its process name in `process.rs`.

mod process;
mod rules;
mod sound;
pub(crate) mod watch;

pub use sound::{AgentSound, sound_of};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentKind {
    Claude,
    Antigravity,
    OpenCode,
}

impl AgentKind {
    /// The agent's own name.
    pub fn label(self) -> &'static str {
        match self {
            AgentKind::Claude => "Claude Code",
            AgentKind::Antigravity => "Antigravity",
            AgentKind::OpenCode => "OpenCode",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentState {
    /// It asked something and waits for the answer.
    Waiting,
    Working,
    Idle,
}

/// The agent of a session.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AgentInfo {
    pub kind: AgentKind,
    pub state: AgentState,
    /// What it says it works on, when it says so.
    pub title: Option<String>,
}
