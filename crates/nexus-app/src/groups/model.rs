//! What the group UI shows, worked out without gpui.

use std::collections::{BTreeSet, HashSet};

use nexus_core::groups::{Group, GroupColor, GroupOp, Groups, availability};
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::SessionProtocol;
use nexus_core::workspace::SessionId;

/// One open tab, as the tab strip shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TabRow {
    pub session: SessionId,
    pub profile_id: String,
    pub title: String,
}

/// A group in the sidebar with its open tabs (the count is `tabs.len()`).
#[derive(Clone, Debug, PartialEq)]
pub struct GroupRow {
    pub id: String,
    pub name: String,
    /// `None` for `Lainnya`.
    pub color: Option<GroupColor>,
    pub tabs: Vec<TabRow>,
}

/// The sidebar's groups, then `others` (`Lainnya`): tabs in no group.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarModel {
    pub groups: Vec<GroupRow>,
    pub others: Vec<TabRow>,
}

pub fn sidebar_model(groups: &[&Group], strip: &[TabRow]) -> SidebarModel {
    let groups: Vec<GroupRow> = groups
        .iter()
        .map(|g| GroupRow {
            id: g.id.clone(),
            name: g.name.clone(),
            color: Some(g.color),
            tabs: strip.iter().filter(|t| g.sessions.contains(&t.profile_id)).cloned().collect(),
        })
        .collect();
    let others = strip
        .iter()
        .filter(|t| !groups.iter().any(|g| g.tabs.iter().any(|x| x.session == t.session)))
        .cloned()
        .collect();
    SidebarModel { groups, others }
}

/// Which tabs the strip shows: the sidebar choice (design §5.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TabFilter {
    /// `Terminal`: every tab.
    #[default]
    All,
    /// The tabs of one group, by id.
    Group(String),
    /// `Lainnya`: the tabs in no group.
    Others,
}

/// What was picked last, in the sidebar or the tab strip: the sidebar lights
/// that row and not the group around it (owner, 2026-12-22 and 2026-12-24).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SidebarPick {
    /// The row of the tab filter: `Terminal`, a group or `Lainnya`.
    #[default]
    Filter,
    /// The tab in front.
    Tab,
    /// A member with no tab yet: its group and session, by id.
    Member { group: String, profile: String },
}

/// The sessions of `tabs`, each once, in strip order.
pub fn tab_sessions(tabs: &[TabRow]) -> Vec<String> {
    let mut seen = HashSet::new();
    tabs.iter().filter(|t| seen.insert(t.profile_id.as_str())).map(|t| t.profile_id.clone()).collect()
}

/// The tabs of any of the groups `ids`, in strip order, each tab once.
pub fn group_tabs(ids: &BTreeSet<String>, groups: &[&Group], strip: &[TabRow]) -> Vec<SessionId> {
    let picked: Vec<&&Group> = groups.iter().filter(|g| ids.contains(&g.id)).collect();
    strip.iter().filter(|t| picked.iter().any(|g| g.sessions.contains(&t.profile_id))).map(|t| t.session).collect()
}

/// The tabs `filter` hides. A group that does not exist hides nothing.
pub fn hidden_tabs(filter: &TabFilter, groups: &[&Group], strip: &[TabRow]) -> HashSet<SessionId> {
    let in_any = |t: &TabRow| groups.iter().any(|g| g.sessions.contains(&t.profile_id));
    match filter {
        TabFilter::All => HashSet::new(),
        TabFilter::Group(id) => match groups.iter().find(|g| &g.id == id) {
            None => HashSet::new(),
            Some(g) => strip.iter().filter(|t| !g.sessions.contains(&t.profile_id)).map(|t| t.session).collect(),
        },
        TabFilter::Others => strip.iter().filter(|t| in_any(t)).map(|t| t.session).collect(),
    }
}

/// A session in the group dialog's checklist.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogRow {
    pub id: String,
    pub name: String,
    pub subtitle: String,
}

pub fn dialog_rows(m: &SessionManager) -> Vec<DialogRow> {
    let mut rows: Vec<DialogRow> = m
        .sessions()
        .iter()
        .map(|s| {
            let folder: Vec<&str> = m.breadcrumb(s.parent_id.as_deref()).iter().map(|f| f.name.as_str()).collect();
            let target = if s.protocol == SessionProtocol::Local {
                "Local System Shell".to_string()
            } else {
                format!("Connect SSH to {}:{}", s.host, s.port)
            };
            let subtitle = if folder.is_empty() { target } else { format!("{}  {target}", folder.join(" / ")) };
            DialogRow { id: s.id.clone(), name: s.name.clone(), subtitle }
        })
        .collect();
    rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    rows
}

pub fn row_matches(row: &DialogRow, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || row.name.to_lowercase().contains(&q) || row.subtitle.to_lowercase().contains(&q)
}

/// How many of some sessions a group holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Membership {
    All,
    Some,
    None,
}

pub fn membership(group: &Group, sessions: &[String]) -> Membership {
    let held = sessions.iter().filter(|s| group.sessions.contains(s)).count();
    if held == 0 {
        Membership::None
    } else if held == sessions.len() {
        Membership::All
    } else {
        Membership::Some
    }
}

pub fn toggle_ops(group: &Group, sessions: &[String]) -> Vec<GroupOp> {
    if membership(group, sessions) == Membership::All {
        return vec![GroupOp::RemoveMembers { id: group.id.clone(), sessions: sessions.to_vec() }];
    }
    let missing = sessions.iter().filter(|s| !group.sessions.contains(s)).cloned().collect();
    vec![GroupOp::AddMembers { id: group.id.clone(), sessions: missing }]
}

pub fn members_to_open(group: &Group, m: &SessionManager, strip: &[TabRow]) -> Vec<String> {
    m.sessions()
        .iter()
        .filter(|s| group.sessions.contains(&s.id) && !strip.iter().any(|t| t.profile_id == s.id))
        .map(|s| s.id.clone())
        .collect()
}

/// A group's members this PC knows that have no tab yet, with their names,
/// in session-list order: the dimmed rows under the group (design §5).
pub fn member_names(group: &Group, m: &SessionManager, strip: &[TabRow]) -> Vec<(String, String)> {
    let closed = members_to_open(group, m, strip);
    closed.into_iter().filter_map(|id| m.session(&id).map(|s| (id.clone(), s.name.clone()))).collect()
}

/// `(open, total)` for the group header: members with at least one tab, of
/// the members this PC knows.
pub fn member_counts(group: &Group, m: &SessionManager, strip: &[TabRow]) -> (usize, usize) {
    let total = group.sessions.iter().filter(|id| m.session(id).is_some()).count();
    (total - members_to_open(group, m, strip).len(), total)
}

pub fn notice(m: &SessionManager, groups: &Groups) -> Option<String> {
    if let Err(e) = availability(m) {
        return Some(e.to_string());
    }
    if let Some(broken) = groups.broken() {
        return Some(broken.to_string());
    }
    if !groups.conflicts().is_empty() {
        return Some(format!("Conflict copy of groups: {}", groups.conflicts().join(", ")));
    }
    None
}

/// Whether groups cannot be changed now: the sessions cannot be read, are
/// still in the old single file, or `groups.nxgroups` is unreadable. A
/// conflict copy only warns.
pub fn changes_blocked(m: &SessionManager, groups: &Groups) -> bool {
    availability(m).is_err() || groups.broken().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::sessions::model::SessionProfile;
    use std::fs;
    use std::path::Path;

    fn t(n: u64, profile: &str) -> TabRow {
        TabRow { session: SessionId(n), profile_id: profile.into(), title: profile.into() }
    }

    fn g(id: &str, members: &[&str]) -> Group {
        Group::new(id.into(), id.into(), members.iter().map(|s| s.to_string()).collect())
    }

    fn sessions_of(rows: &[TabRow]) -> Vec<u64> {
        rows.iter().map(|r| r.session.0).collect()
    }

    fn ids_of(v: &[SessionId]) -> Vec<u64> {
        v.iter().map(|s| s.0).collect()
    }

    #[test]
    fn group_tabs_has_no_duplicates_and_keeps_strip_order() {
        let strip = [t(1, "a"), t(2, "b"), t(3, "a"), t(4, "c")];
        let (g1, g2) = (g("g1", &["a", "b"]), g("g2", &["b", "c"]));
        let groups = [&g1, &g2];
        let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids_of(&group_tabs(&set(&["g1", "g2"]), &groups, &strip)), [1, 2, 3, 4]);
        assert_eq!(ids_of(&group_tabs(&set(&["g2"]), &groups, &strip)), [2, 4]);
        assert!(group_tabs(&set(&["zz"]), &groups, &strip).is_empty());
    }

    #[test]
    fn hidden_tabs_follows_the_filter() {
        let strip = [t(1, "a"), t(2, "b"), t(3, "a"), t(4, "c")];
        let g1 = g("g1", &["a", "b"]);
        let groups = [&g1];
        let sorted = |h: std::collections::HashSet<SessionId>| {
            let mut v: Vec<u64> = h.into_iter().map(|s| s.0).collect();
            v.sort();
            v
        };
        assert!(hidden_tabs(&TabFilter::All, &groups, &strip).is_empty());
        assert_eq!(sorted(hidden_tabs(&TabFilter::Group("g1".into()), &groups, &strip)), [4]);
        assert_eq!(sorted(hidden_tabs(&TabFilter::Others, &groups, &strip)), [1, 2, 3]);
        assert!(hidden_tabs(&TabFilter::Group("gone".into()), &groups, &strip).is_empty());
    }

    fn store(dir: &Path) -> SessionManager {
        SessionManager::open_storage(dir.join("Sessions"), dir.join("sessions.json"))
    }

    fn ssh(m: &mut SessionManager, id: &str, name: &str, parent: Option<&str>) -> String {
        let mut p = SessionProfile::new(id.into(), name.into(), chrono::Local::now().naive_local());
        p.parent_id = parent.map(str::to_owned);
        p.host = format!("{}.example", name.to_lowercase());
        p.port = 22;
        m.create_session(p).unwrap().id
    }

    #[test]
    fn sidebar_lists_member_tabs_in_strip_order_and_the_rest_under_others() {
        let (a, b) = (g("a", &["s1", "s2"]), g("b", &["s3"]));
        let model = sidebar_model(&[&a, &b], &[t(1, "s2"), t(2, "s9"), t(3, "s1")]);
        assert_eq!(sessions_of(&model.groups[0].tabs), [1, 3]);
        assert!(model.groups[1].tabs.is_empty());
        assert_eq!(sessions_of(&model.others), [2]);
    }

    #[test]
    fn a_tab_in_two_groups_shows_in_both() {
        let (a, b) = (g("a", &["s1"]), g("b", &["s1"]));
        let model = sidebar_model(&[&a, &b], &[t(1, "s1")]);
        assert_eq!(sessions_of(&model.groups[0].tabs), [1]);
        assert_eq!(sessions_of(&model.groups[1].tabs), [1]);
        assert!(model.others.is_empty());
    }

    #[test]
    fn a_session_open_twice_is_listed_twice() {
        let a = g("a", &["s1"]);
        let mut first = t(1, "s1");
        first.title = "x".into();
        let mut second = t(2, "s1");
        second.title = "x #2".into();
        let model = sidebar_model(&[&a], &[first, second]);
        let titles: Vec<&str> = model.groups[0].tabs.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["x", "x #2"]);
    }

    #[test]
    fn unknown_members_are_not_opened() {
        let d = tempfile::tempdir().unwrap();
        let mut m = store(d.path());
        let s2 = ssh(&mut m, "s2", "beta", None);
        let s1 = ssh(&mut m, "s1", "alpha", None);
        let group = g("a", &[&s1, "gone", &s2]);
        assert_eq!(members_to_open(&group, &m, &[t(1, &s1)]), [s2]);
    }

    #[test]
    fn counts_are_open_members_over_known_members() {
        let d = tempfile::tempdir().unwrap();
        let mut m = store(d.path());
        let (s1, s2) = (ssh(&mut m, "s1", "alpha", None), ssh(&mut m, "s2", "beta", None));
        let s3 = ssh(&mut m, "s3", "gamma", None);
        let group = g("a", &[&s1, "gone", &s2, &s3]);
        assert_eq!(member_counts(&group, &m, &[]), (0, 3), "a group nobody opened is not empty");
        assert_eq!(member_counts(&group, &m, &[t(1, &s1), t(2, &s1), t(3, &s3)]), (2, 3), "two tabs of one session count once");
        assert_eq!(member_names(&group, &m, &[t(1, &s1)]), [(s2.clone(), "beta".to_string()), (s3, "gamma".to_string())]);
    }

    #[test]
    fn membership_and_toggle() {
        let a = g("a", &["s1", "s2"]);
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(membership(&a, &v(&["s1"])), Membership::All);
        assert_eq!(membership(&a, &v(&["s1", "s3"])), Membership::Some);
        assert_eq!(membership(&a, &v(&["s3"])), Membership::None);
        assert_eq!(toggle_ops(&a, &v(&["s1", "s3"])), [GroupOp::AddMembers { id: "a".into(), sessions: v(&["s3"]) }]);
        assert_eq!(toggle_ops(&a, &v(&["s1"])), [GroupOp::RemoveMembers { id: "a".into(), sessions: v(&["s1"]) }]);
    }

    #[test]
    fn dialog_rows_are_flat_sorted_with_folder_and_target() {
        let d = tempfile::tempdir().unwrap();
        let mut m = store(d.path());
        let prod = m.create_folder(None, "prod", "").unwrap().id;
        ssh(&mut m, "s1", "Web", Some(&prod));
        ssh(&mut m, "s2", "api", None);
        let rows = dialog_rows(&m);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).filter(|n| *n == "Web" || *n == "api").collect();
        assert_eq!(names, ["api", "Web"]);
        let web = rows.iter().find(|r| r.name == "Web").unwrap();
        assert_eq!(web.subtitle, "prod  Connect SSH to web.example:22");
        let api = rows.iter().find(|r| r.name == "api").unwrap();
        assert_eq!(api.subtitle, "Connect SSH to api.example:22");
        assert!(row_matches(web, "PROD") && row_matches(web, "") && !row_matches(web, "db"));
    }

    #[test]
    fn the_notice_prefers_availability_then_broken_then_conflicts() {
        let d = tempfile::tempdir().unwrap();
        let mut legacy = SessionManager::load(d.path().join("sessions.json"));
        ssh(&mut legacy, "s1", "web", None);
        drop(legacy);
        let legacy = store(d.path());
        assert!(!legacy.uses_folder());
        let groups = Groups::off(legacy.storage_folder());
        assert_eq!(notice(&legacy, &groups).as_deref(), Some("Groups are available once sessions are kept as files."));

        let e = tempfile::tempdir().unwrap();
        let m = store(e.path());
        assert!(m.uses_folder());
        fs::create_dir_all(m.storage_folder()).unwrap();
        fs::write(m.storage_folder().join("groups-PC.nxgroups"), "{}").unwrap();
        let groups = Groups::load(m.storage_folder());
        assert_eq!(notice(&m, &groups).as_deref(), Some("Conflict copy of groups: groups-PC.nxgroups"));
        fs::write(m.storage_folder().join("groups.nxgroups"), "{not json").unwrap();
        let groups = Groups::load(m.storage_folder());
        assert!(notice(&m, &groups).unwrap().starts_with("groups.nxgroups cannot be read: "));
    }

    #[test]
    fn a_conflict_copy_warns_without_blocking_changes() {
        let e = tempfile::tempdir().unwrap();
        let m = store(e.path());
        fs::create_dir_all(m.storage_folder()).unwrap();
        fs::write(m.storage_folder().join("groups-PC.nxgroups"), "{}").unwrap();
        assert!(!changes_blocked(&m, &Groups::load(m.storage_folder())));
        fs::write(m.storage_folder().join("groups.nxgroups"), "{not json").unwrap();
        assert!(changes_blocked(&m, &Groups::load(m.storage_folder())));
    }
}
