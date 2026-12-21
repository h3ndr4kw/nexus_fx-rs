//! Session groups: the `groups.nxgroups` file in the sessions folder
//! (docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md §4).

use std::fs;
use std::path::Path;

use nexus_core::groups::{GROUPS_FILE, Groups};
use tempfile::TempDir;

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
