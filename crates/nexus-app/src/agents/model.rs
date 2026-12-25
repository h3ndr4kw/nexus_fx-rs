//! What the Agents panel lists.

use std::time::Instant;

use nexus_core::agents::{AgentInfo, AgentState};
use nexus_core::workspace::SessionId;

use crate::agents::look::state_label;
use crate::groups::model::{SidebarModel, TabRow};
use crate::groups::sidebar::{OTHERS_ID, OTHERS_LABEL};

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
    /// `waiting`, `working`, `idle`, or the id of a group.
    pub id: String,
    pub label: String,
    pub rows: Vec<AgentRow>,
}

/// Those that wait for the person first.
const STATES: [(AgentState, &str); 3] =
    [(AgentState::Waiting, "waiting"), (AgentState::Working, "working"), (AgentState::Idle, "idle")];

/// The rows by state; a state no agent is in is left out.
pub fn by_state(rows: &[AgentRow]) -> Vec<AgentSection> {
    STATES
        .into_iter()
        .map(|(state, id)| AgentSection {
            id: id.into(),
            label: state_label(state).into(),
            rows: rows.iter().filter(|r| r.info.state == state).cloned().collect(),
        })
        .filter(|s| !s.rows.is_empty())
        .collect()
}

/// The rows by group in the order of the sidebar, `Lainnya` last, each group
/// by state; a group without agents is left out. An agent in two groups is
/// under the first of them.
pub fn by_group(rows: &[AgentRow], model: &SidebarModel) -> Vec<AgentSection> {
    let mut left = rows.to_vec();
    let mut take = |id: &str, label: &str, tabs: &[TabRow]| {
        let (mut rows, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut left).into_iter().partition(|r| tabs.iter().any(|t| t.session == r.session));
        left = rest;
        rows.sort_by_key(|r| STATES.iter().position(|(state, _)| *state == r.info.state));
        AgentSection { id: id.into(), label: label.into(), rows }
    };
    let mut sections: Vec<_> = model.groups.iter().map(|g| take(&g.id, &g.name, &g.tabs)).collect();
    sections.push(take(OTHERS_ID, OTHERS_LABEL, &model.others));
    sections.retain(|s| !s.rows.is_empty());
    sections
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::model::GroupRow;
    use nexus_core::agents::AgentKind;

    fn row(id: u64, state: AgentState) -> AgentRow {
        AgentRow {
            session: SessionId(id),
            session_name: format!("s{id}"),
            info: AgentInfo { kind: AgentKind::Claude, state, title: None },
            since: Instant::now(),
        }
    }

    fn found(sections: Vec<AgentSection>) -> Vec<(String, Vec<u64>)> {
        sections.into_iter().map(|s| (s.label, s.rows.iter().map(|r| r.session.0).collect())).collect()
    }

    #[test]
    fn waiting_comes_first_and_empty_states_are_left_out() {
        let rows = [row(1, AgentState::Idle), row(2, AgentState::Waiting), row(3, AgentState::Idle)];
        assert_eq!(found(by_state(&rows)), [("Waiting".into(), vec![2]), ("Idle".into(), vec![1, 3])]);
        assert!(by_state(&[]).is_empty());
    }

    #[test]
    fn by_group_lists_each_agent_once_under_its_group() {
        let tabs = |ids: &[u64]| -> Vec<TabRow> {
            ids.iter().map(|&id| TabRow { session: SessionId(id), profile_id: String::new(), title: String::new() }).collect()
        };
        let group = |name: &str, ids: &[u64]| GroupRow { id: format!("grp_{name}"), name: name.into(), color: None, tabs: tabs(ids) };
        let model = SidebarModel { groups: vec![group("app", &[1, 2]), group("db", &[5]), group("web", &[2, 3])], others: tabs(&[4]) };
        let rows = [row(4, AgentState::Idle), row(1, AgentState::Idle), row(2, AgentState::Waiting), row(3, AgentState::Working)];
        // 2 is in `app` and `web`; no agent runs in `db`.
        assert_eq!(found(by_group(&rows, &model)), [("app".into(), vec![2, 1]), ("web".into(), vec![3]), ("Lainnya".into(), vec![4])]);
    }
}
