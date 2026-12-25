//! The coding agents (Claude Code, Antigravity) that run in the sessions:
//! which one a session has, what it is doing and what it is working on
//! (`docs/superpowers/specs/2026-12-25-nexus-fx-rs-agent-tabs-design.md`).
//!
//! Another agent takes a variant here, its rules in `rules.rs` and its
//! process name in `process.rs`.

mod process;
mod rules;
pub(crate) mod watch;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentKind {
    Claude,
    Antigravity,
}

impl AgentKind {
    /// The agent's own name.
    pub fn label(self) -> &'static str {
        match self {
            AgentKind::Claude => "Claude Code",
            AgentKind::Antigravity => "Antigravity",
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
