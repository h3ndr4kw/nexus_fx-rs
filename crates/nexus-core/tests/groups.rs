//! Session groups: the `groups.nxgroups` file in the sessions folder
//! (docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md §4).

use std::fs;
use std::path::Path;

use std::collections::{BTreeSet, HashSet};

use nexus_core::groups::{GROUPS_FILE, Group, GroupColor, GroupOp, Groups, GroupsError, edit_ops};
use serde_json::Value;
use tempfile::TempDir;

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn create(name: &str, sessions: &[&str]) -> GroupOp {
    GroupOp::Create { name: name.into(), sessions: strings(sessions) }
}

fn on_disk(dir: &Path) -> Value {
    serde_json::from_slice(&fs::read(dir.join(GROUPS_FILE)).unwrap()).unwrap()
}

fn folder() -> TempDir {
    tempfile::tempdir().unwrap()
}

fn write(dir: &Path, text: &str) {
    fs::write(dir.join(GROUPS_FILE), text).unwrap();
}

const TWO: &str = r#"{
  "format": "nxgroups",
  "version": 1,
  "groups": [
    { "id": "grp_2", "name": "b-app", "sessions": ["s2", "s1", "s2"] },
    { "id": "grp_1", "name": "A-db", "sessions": [] }
  ]
}"#;

fn names(g: &Groups) -> Vec<String> {
    g.groups().iter().map(|g| g.name.clone()).collect()
}

#[test]
fn a_missing_file_is_no_groups() {
    let d = folder();
    let g = Groups::load(d.path());
    assert!(g.groups().is_empty());
    assert_eq!(g.broken(), None);
    assert!(g.conflicts().is_empty());
    assert_eq!(g.folder(), d.path());
}

#[test]
fn groups_are_read_and_sorted_by_name() {
    let d = folder();
    write(d.path(), TWO);
    let g = Groups::load(d.path());
    assert_eq!(names(&g), ["A-db", "b-app"]);
    assert_eq!(g.get("grp_2").unwrap().sessions, ["s2", "s1"], "duplicates dropped, order kept");
    assert_eq!(g.broken(), None);
}

#[test]
fn notepad_files_are_read() {
    let d = folder();
    write(d.path(), &format!("\u{feff}{}", TWO.replace('\n', "\r\n")));
    let g = Groups::load(d.path());
    assert_eq!(g.broken(), None);
    assert_eq!(g.groups().len(), 2);

    write(d.path(), "  \r\n");
    let g = Groups::load(d.path());
    assert_eq!(g.broken(), None);
    assert!(g.groups().is_empty());
}

#[test]
fn an_unreadable_file_is_reported() {
    let bad = [
        "{not json",
        r#"{"format":"other","version":1,"groups":[]}"#,
        r#"{"format":"nxgroups","version":2,"groups":[]}"#,
        r#"{"format":"nxgroups","version":1,"groups":[
            {"id":"grp_1","name":"a","sessions":[]},{"id":"grp_1","name":"b","sessions":[]}]}"#,
        r#"{"format":"nxgroups","version":1,"groups":[{"id":"grp_1","name":"a","sessions":"s1"}]}"#,
    ];
    for text in bad {
        let d = folder();
        write(d.path(), text);
        let g = Groups::load(d.path());
        assert!(g.groups().is_empty(), "{text}");
        let why = g.broken().unwrap_or_else(|| panic!("not reported: {text}"));
        assert!(why.starts_with("groups.nxgroups cannot be read: "), "{why}");
    }
}

#[test]
fn conflict_copies_are_listed() {
    let d = folder();
    write(d.path(), TWO);
    for name in ["groups-PC.nxgroups", "groups (1).nxgroups", "groups.nxgroups.tmp", "other.nxgroups", "a.nxsh"] {
        fs::write(d.path().join(name), "{}").unwrap();
    }
    let g = Groups::load(d.path());
    assert_eq!(g.conflicts(), ["groups (1).nxgroups", "groups-PC.nxgroups"]);
}

#[test]
fn reload_sees_changes_made_outside() {
    let d = folder();
    write(d.path(), TWO);
    let mut g = Groups::load(d.path());
    write(
        d.path(),
        &TWO.replace(r#""sessions": [] }"#, r#""sessions": [] },
    { "id": "grp_3", "name": "c-web", "sessions": ["s9"] }"#),
    );
    g.reload();
    assert_eq!(names(&g), ["A-db", "b-app", "c-web"]);
}

// Changing groups (§4.3): operations applied to the latest file.

#[test]
fn create_writes_the_file() {
    let d = folder();
    let mut g = Groups::load(d.path());
    let ids = g.apply(&[create(" kng1-app ", &["s1", "s2"])]).unwrap();
    assert_eq!(ids.len(), 1);
    assert!(ids[0].starts_with("grp_"), "{}", ids[0]);
    let v = on_disk(d.path());
    assert_eq!(v["format"], "nxgroups");
    assert_eq!(v["version"], 1);
    assert_eq!(v["groups"][0]["name"], "kng1-app");
    assert_eq!(v["groups"][0]["sessions"], serde_json::json!(["s1", "s2"]));
    let text = fs::read_to_string(d.path().join(GROUPS_FILE)).unwrap();
    assert!(text.contains("\n  \"format\""), "two-space indent: {text}");
    assert_eq!(g.get(&ids[0]).unwrap().name, "kng1-app");
}

#[test]
fn names_collide_without_case_or_spaces() {
    let d = folder();
    let mut g = Groups::load(d.path());
    let id = g.apply(&[create("kng1-app", &[])]).unwrap().remove(0);
    let before = fs::read(d.path().join(GROUPS_FILE)).unwrap();
    assert_eq!(g.apply(&[create("KNG1-APP ", &[])]), Err(GroupsError::NameTaken));
    assert_eq!(g.apply(&[create("  ", &[])]), Err(GroupsError::NameEmpty));
    assert_eq!(fs::read(d.path().join(GROUPS_FILE)).unwrap(), before, "nothing written");
    assert!(g.apply(&[GroupOp::Rename { id: id.clone(), name: "KNG1-App".into() }]).is_ok());
    assert_eq!(g.get(&id).unwrap().name, "KNG1-App");
    assert_eq!(GroupsError::NameTaken.to_string(), "A group with this name already exists.");
}

#[test]
fn changes_apply_to_the_latest_file() {
    let d = folder();
    let mut a = Groups::load(d.path());
    let mut b = Groups::load(d.path());
    let id = a.apply(&[create("g", &["s1"])]).unwrap().remove(0);
    b.apply(&[GroupOp::AddMembers { id: id.clone(), sessions: strings(&["s2"]) }]).unwrap();
    a.apply(&[GroupOp::AddMembers { id: id.clone(), sessions: strings(&["s3", "s1"]) }]).unwrap();
    assert_eq!(on_disk(d.path())["groups"][0]["sessions"], serde_json::json!(["s1", "s2", "s3"]));
}

#[test]
fn a_group_deleted_elsewhere_stays_deleted() {
    let d = folder();
    let mut a = Groups::load(d.path());
    let id = a.apply(&[create("web", &[])]).unwrap().remove(0);
    let mut b = Groups::load(d.path());
    a.apply(&[GroupOp::Delete { id: id.clone() }]).unwrap();
    let err = b.apply(&[GroupOp::Rename { id: id.clone(), name: "web2".into() }]);
    assert_eq!(err, Err(GroupsError::Gone("web".into())));
    assert_eq!(err.unwrap_err().to_string(), "The group \"web\" was deleted elsewhere.");
    assert_eq!(on_disk(d.path())["groups"], serde_json::json!([]));
    assert!(b.apply(&[GroupOp::Delete { id }]).is_ok(), "deleting a missing group is fine");
}

#[test]
fn unknown_sessions_and_keys_survive() {
    let d = folder();
    write(
        d.path(),
        r#"{"format":"nxgroups","version":1,"note":1,
            "groups":[{"id":"x","name":"x","sessions":["gone-1","s1"],"color":"red"}]}"#,
    );
    let mut g = Groups::load(d.path());
    g.apply(&[GroupOp::AddMembers { id: "x".into(), sessions: strings(&["s2"]) }]).unwrap();
    let v = on_disk(d.path());
    assert_eq!(v["note"], 1);
    assert_eq!(v["groups"][0]["color"], "red");
    assert_eq!(v["groups"][0]["sessions"], serde_json::json!(["gone-1", "s1", "s2"]));
}

#[test]
fn remove_everywhere_drops_sessions_from_all_groups() {
    let d = folder();
    let mut g = Groups::load(d.path());
    let ids = g.apply(&[create("a", &["s1", "s2"]), create("b", &["s3", "s1"])]).unwrap();
    g.apply(&[GroupOp::RemoveEverywhere { sessions: strings(&["s1"]) }]).unwrap();
    assert_eq!(g.get(&ids[0]).unwrap().sessions, ["s2"]);
    assert_eq!(g.get(&ids[1]).unwrap().sessions, ["s3"]);
}

#[test]
fn nothing_is_written_when_an_op_fails() {
    let d = folder();
    let mut g = Groups::load(d.path());
    let err = g.apply(&[create("a", &[]), GroupOp::Rename { id: "nope".into(), name: "b".into() }]);
    assert_eq!(err, Err(GroupsError::Gone("nope".into())));
    assert!(!d.path().join(GROUPS_FILE).exists());
    assert!(g.groups().is_empty());
}

#[test]
fn a_broken_file_is_never_overwritten() {
    let d = folder();
    write(d.path(), "{not json");
    let mut g = Groups::load(d.path());
    assert!(matches!(g.apply(&[create("a", &[])]), Err(GroupsError::Unavailable(_))));
    assert_eq!(fs::read_to_string(d.path().join(GROUPS_FILE)).unwrap(), "{not json");
}

#[test]
fn edit_ops_only_touch_what_the_dialog_showed() {
    let before = Group::new("g".into(), "web".into(), strings(&["s1", "s2", "gone"]));
    let shown: HashSet<String> = strings(&["s1", "s2", "s3"]).into_iter().collect();
    let picked: BTreeSet<String> = strings(&["s2", "s3"]).into_iter().collect();
    assert_eq!(
        edit_ops(&before, "web", &picked, &shown),
        [
            GroupOp::AddMembers { id: "g".into(), sessions: strings(&["s3"]) },
            GroupOp::RemoveMembers { id: "g".into(), sessions: strings(&["s1"]) },
        ]
    );
    assert_eq!(edit_ops(&before, " web-2 ", &picked, &shown)[0], GroupOp::Rename { id: "g".into(), name: "web-2".into() });
    let same: BTreeSet<String> = strings(&["s1", "s2"]).into_iter().collect();
    assert_eq!(edit_ops(&before, "web", &same, &shown), []);
}

// Ticked groups as open tabs (§7), and when groups can change (§4.2, §4.4).

use nexus_core::groups::{availability, tabs_of};
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::SessionProfile;
use nexus_core::workspace::SessionId;

#[test]
fn ticked_groups_give_their_open_tabs_once_in_strip_order() {
    let a = Group::new("a".into(), "a".into(), strings(&["p1", "p2"]));
    let b = Group::new("b".into(), "b".into(), strings(&["p2", "p3"]));
    let groups = [&a, &b];
    let tabs = [(SessionId(1), "p3"), (SessionId(2), "p2"), (SessionId(3), "p1"), (SessionId(4), "p2"), (SessionId(5), "p9")];
    let ticked = |ids: &[&str]| -> BTreeSet<String> { strings(ids).into_iter().collect() };
    let ids = |n: &[u64]| -> Vec<SessionId> { n.iter().map(|&i| SessionId(i)).collect() };
    assert_eq!(tabs_of(&groups, &ticked(&["a", "b"]), &tabs), ids(&[1, 2, 3, 4]));
    assert_eq!(tabs_of(&groups, &ticked(&["a"]), &tabs), ids(&[2, 3, 4]));
    assert_eq!(tabs_of(&groups, &ticked(&["deleted"]), &tabs), ids(&[]));
    assert_eq!(tabs_of(&groups, &ticked(&["a", "b"]), &[]), ids(&[]));
}

fn store(legacy_text: Option<&str>) -> (TempDir, SessionManager) {
    let d = folder();
    let legacy = d.path().join("sessions.json");
    if let Some(text) = legacy_text {
        fs::write(&legacy, text).unwrap();
    }
    let m = SessionManager::open_storage(d.path().join("Sessions"), legacy);
    (d, m)
}

#[test]
fn groups_wait_for_the_move_to_files() {
    let d = folder();
    let legacy = d.path().join("sessions.json");
    let mut old = SessionManager::load(legacy.clone());
    old.create_session(SessionProfile::new("s1".into(), "web".into(), chrono::Local::now().naive_local())).unwrap();
    let m = SessionManager::open_storage(d.path().join("Sessions"), legacy);
    assert_eq!(
        availability(&m),
        Err(GroupsError::Unavailable("Groups are available once sessions are kept as files.".into()))
    );
    let (_d, m) = store(None);
    assert_eq!(availability(&m), Ok(()));
}

#[test]
fn groups_do_not_change_while_sessions_cannot_be_read() {
    let (_d, m) = store(Some("{\"version\":1,\"sessions\":[{\"id\":\"s1\",\"na"));
    assert!(m.load_error().is_some());
    assert_eq!(
        availability(&m),
        Err(GroupsError::Unavailable("Groups cannot be changed while the sessions cannot be read.".into()))
    );
}

#[test]
fn no_ops_write_nothing() {
    let d = folder();
    let mut g = Groups::load(d.path());
    assert_eq!(g.apply(&[]), Ok(vec![]));
    assert!(!d.path().join(GROUPS_FILE).exists(), "no file made for nothing");
    let text = r#"{"format":"nxgroups","version":1,"groups":[]}"#;
    write(d.path(), text);
    g.apply(&[]).unwrap();
    assert_eq!(fs::read_to_string(d.path().join(GROUPS_FILE)).unwrap(), text, "not rewritten");
}

fn colors(g: &Groups) -> Vec<(String, GroupColor)> {
    g.groups().iter().map(|g| (g.name.clone(), g.color)).collect()
}

#[test]
fn a_new_group_gets_the_colour_the_fewest_have_and_keeps_it() {
    use GroupColor::*;
    let d = folder();
    let mut g = Groups::load(d.path());
    let ids = g.apply(&["a", "b", "c", "d", "e", "f", "g"].map(|n| create(n, &[]))).unwrap();
    let all = |g: &Groups| colors(g).into_iter().map(|(_, c)| c).collect::<Vec<_>>();
    assert_eq!(all(&g), [Cyan, Yellow, Blue, Magenta, Green, Red, Cyan]);
    // Neither a rename nor a deletion moves the colours of the others.
    g.apply(&[GroupOp::Delete { id: ids[1].clone() }, GroupOp::Rename { id: ids[0].clone(), name: "z".into() }]).unwrap();
    assert_eq!(all(&g), [Blue, Magenta, Green, Red, Cyan, Cyan], "c d e f g z");
    assert_eq!(all(&Groups::load(d.path())), all(&g), "they are in the file");
    g.apply(&[create("h", &[])]).unwrap();
    assert_eq!(colors(&g).into_iter().find(|(n, _)| n == "h").unwrap().1, Yellow, "the one that came free");
}

#[test]
fn groups_from_before_the_colours_get_theirs() {
    use GroupColor::*;
    let d = folder();
    let text = r##"{"format":"nxgroups","version":1,"groups":[
        {"id":"1","name":"a","sessions":[]},
        {"id":"2","name":"b","color":"cyan","sessions":[]},
        {"id":"3","name":"c","color":"#123456","sessions":[]}]}"##;
    write(d.path(), text);
    let mut g = Groups::load(d.path());
    let want = [("a".into(), Yellow), ("b".into(), Cyan), ("c".into(), Blue)];
    assert_eq!(colors(&g), want);
    assert_eq!(fs::read_to_string(d.path().join(GROUPS_FILE)).unwrap(), text, "reading writes nothing");
    g.apply(&[GroupOp::AddMembers { id: "2".into(), sessions: strings(&["s"]) }]).unwrap();
    assert_eq!(colors(&g), want);
    let v = on_disk(d.path());
    let kept: Vec<_> = (0..3).map(|i| v["groups"][i]["color"].as_str().unwrap()).collect();
    assert_eq!(kept, ["yellow", "cyan", "#123456"], "a colour of another app stays");
}
