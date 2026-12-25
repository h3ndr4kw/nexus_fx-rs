//! What the Agents panel lists.

use std::time::Instant;

use nexus_core::agents::{AgentInfo, AgentState};
use nexus_core::workspace::SessionId;

/// One tab with an agent.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentRow {
    pub session: SessionId,
    pub session_name: String,
    pub info: AgentInfo,
    /// Since when it is in its state.
    pub since: Instant,
}

pub struct AgentSection {
    pub state: AgentState,
    pub rows: Vec<AgentRow>,
}

/// The rows by state, those that wait for the person first; a state no agent
/// is in is left out.
pub fn sections(rows: Vec<AgentRow>) -> Vec<AgentSection> {
    [AgentState::Waiting, AgentState::Working, AgentState::Idle]
        .into_iter()
        .map(|state| AgentSection { state, rows: rows.iter().filter(|r| r.info.state == state).cloned().collect() })
        .filter(|s| !s.rows.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::agents::AgentKind;

    #[test]
    fn waiting_comes_first_and_empty_states_are_left_out() {
        let row = |id: u64, state| AgentRow {
            session: SessionId(id),
            session_name: format!("s{id}"),
            info: AgentInfo { kind: AgentKind::Claude, state, title: None },
            since: Instant::now(),
        };
        let rows = vec![row(1, AgentState::Idle), row(2, AgentState::Waiting), row(3, AgentState::Idle)];
        let found: Vec<_> =
            sections(rows).into_iter().map(|s| (s.state, s.rows.iter().map(|r| r.session.0).collect::<Vec<_>>())).collect();
        assert_eq!(found, [(AgentState::Waiting, vec![2]), (AgentState::Idle, vec![1, 3])]);
        assert!(sections(Vec::new()).is_empty());
    }
}
