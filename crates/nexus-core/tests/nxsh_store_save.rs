//! `NxshStore::save`: the disk made to match the lists, touching only what
//! changed. Port of `test/services/nxsh_store_save_test.dart`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime};
use nexus_core::sessions::model::{SessionFolder, SessionProfile};
use nexus_core::sessions::nxsh::{NxshLoad, NxshStore};
use serde_json::{json, Value};
use tempfile::TempDir;

fn at() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()
}

fn setup() -> (TempDir, NxshStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = NxshStore::new(dir.path().to_path_buf());
    (dir, store)
}

/// Every file below `root`, as forward-slash relative paths.
fn tree(root: &Path) -> BTreeSet<String> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let child = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &child, out);
            } else {
                out.insert(child);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, "", &mut out);
    out
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn contents(root: &Path) -> BTreeMap<String, String> {
    tree(root).into_iter().map(|rel| {
        let text = fs::read_to_string(root.join(&rel)).unwrap();
        (rel, text)
    }).collect()
}

fn session(id: &str, name: &str, parent: Option<&str>) -> SessionProfile {
    let mut s = SessionProfile::new(id.into(), name.into(), at());
    s.parent_id = parent.map(str::to_owned);
    s.host = "h".into();
    s.password = format!("pw-{id}");
    s
}

fn folder(id: &str, name: &str, parent: Option<&str>, description: &str) -> SessionFolder {
    SessionFolder {
        id: id.into(),
        parent_id: parent.map(str::to_owned),
        name: name.into(),
        description: description.into(),
        modified_at: at(),
    }
}

/// F5/ (described) holding a, and b at the top.
fn seed(store: &mut NxshStore) -> NxshLoad {
    store.load();
    store.save(
        &[folder("f", "F5", None, "lbs")],
        &[session("a", "a", Some("f")), session("b", "b", None)],
    );
    store.load()
}

fn by_id<'a>(load: &'a NxshLoad, id: &str) -> &'a SessionProfile {
    let found: Vec<_> = load.sessions.iter().filter(|s| s.id == id).collect();
    assert_eq!(found.len(), 1, "exactly one session {id}");
    found[0]
}

#[test]
fn new_folders_and_sessions_become_directories_and_files() {
    let (dir, mut store) = setup();
    seed(&mut store);
    assert_eq!(tree(dir.path()), set(&["F5/a.nxsh", "F5/folder.nxfolder", "b.nxsh"]));
    let description: Value = serde_json::from_str(&fs::read_to_string(dir.path().join("F5/folder.nxfolder")).unwrap()).unwrap();
    assert_eq!(description, json!({"description": "lbs"}));
}

#[test]
fn saving_unchanged_lists_rewrites_nothing() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let before = contents(dir.path());
    let report = store.save(&load.folders, &load.sessions);
    assert!(report.is_clean());
    assert_eq!(contents(dir.path()), before);
}

#[test]
fn changing_one_session_rewrites_only_its_file() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let before = contents(dir.path());
    let sessions: Vec<_> = load.sessions.iter().cloned().map(|mut s| {
        if s.id == "a" {
            s.host = "new-host".into();
        }
        s
    }).collect();
    store.save(&load.folders, &sessions);
    let after = contents(dir.path());
    let changed: Vec<_> = after.keys().filter(|k| after.get(*k) != before.get(*k)).collect();
    assert_eq!(changed, ["F5/a.nxsh"]);
}

#[test]
fn rename_move_and_delete() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let mut a = by_id(&load, "a").clone();
    a.name = "a2".into();
    a.parent_id = None;
    store.save(&load.folders, &[a]);
    assert_eq!(tree(dir.path()), set(&["F5/folder.nxfolder", "a2.nxsh"]));
    let reloaded = store.load();
    assert_eq!(reloaded.sessions.len(), 1);
    assert_eq!(reloaded.sessions[0].id, "a");
}

#[test]
fn a_case_only_rename_keeps_the_session_and_the_folder() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    assert_eq!(load.folders.len(), 1);
    let mut f = load.folders[0].clone();
    f.name = "f5".into();
    let sessions: Vec<_> = load.sessions.iter().cloned().map(|mut s| {
        if s.id == "b" {
            s.name = "B".into();
        }
        s
    }).collect();
    store.save(&[f], &sessions);
    assert_eq!(tree(dir.path()), set(&["f5/a.nxsh", "f5/folder.nxfolder", "B.nxsh"]));
}

#[test]
fn renaming_a_folder_carries_unknown_files_with_it() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    fs::write(dir.path().join("F5/note.txt"), "mine").unwrap();
    let mut f = load.folders[0].clone();
    f.name = "F6".into();
    store.save(&[f], &load.sessions);
    assert_eq!(tree(dir.path()), set(&["F6/a.nxsh", "F6/folder.nxfolder", "F6/note.txt", "b.nxsh"]));
}

#[test]
fn moving_a_folder_into_a_new_folder() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let mut f = load.folders[0].clone();
    f.parent_id = Some("p".into());
    store.save(&[folder("p", "prod", None, ""), f], &load.sessions);
    assert_eq!(tree(dir.path()), set(&["prod/F5/a.nxsh", "prod/F5/folder.nxfolder", "b.nxsh"]));
}

#[test]
fn deleting_a_folder_removes_it_but_keeps_a_directory_holding_unknown_files() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let b = by_id(&load, "b").clone();
    store.save(&[], &[b]);
    assert!(!dir.path().join("F5").exists());

    for entry in fs::read_dir(dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { fs::remove_dir_all(path).unwrap() } else { fs::remove_file(path).unwrap() }
    }
    seed(&mut store);
    fs::write(dir.path().join("F5/note.txt"), "mine").unwrap();
    store.save(&[], &[]);
    assert_eq!(tree(dir.path()), set(&["F5/note.txt"]));
}

#[test]
fn a_file_changed_on_disk_is_neither_overwritten_nor_deleted() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let path = dir.path().join("b.nxsh");
    let external = fs::read_to_string(&path).unwrap().replacen("\"h\"", "\"external\"", 1);
    fs::write(&path, &external).unwrap();
    let a = by_id(&load, "a").clone();
    let mut b = by_id(&load, "b").clone();
    b.host = "mine".into();

    let edit = store.save(&load.folders, &[a.clone(), b]);
    assert_eq!(edit.skipped, ["b"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), external);

    let delete = store.save(&load.folders, &[a]);
    assert_eq!(delete.skipped, ["b"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), external);
}

#[test]
fn a_file_removed_on_disk_is_not_recreated_by_an_edit() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    fs::remove_file(dir.path().join("b.nxsh")).unwrap();
    let sessions: Vec<_> = load.sessions.iter().cloned().map(|mut s| {
        s.host = "edited".into();
        s
    }).collect();
    let report = store.save(&load.folders, &sessions);
    assert_eq!(report.skipped, ["b"]);
    assert_eq!(tree(dir.path()), set(&["F5/a.nxsh", "F5/folder.nxfolder"]));
}

#[test]
fn an_unreadable_file_is_never_touched_a_new_session_of_that_name_gets_a_suffix() {
    let (dir, mut store) = setup();
    fs::write(dir.path().join("a.nxsh"), "{ broken").unwrap();
    store.load();
    let report = store.save(&[], &[session("n", "a", None)]);
    assert_eq!(report.renamed, BTreeMap::from([("n".to_string(), "a (2)".to_string())]));
    assert_eq!(fs::read_to_string(dir.path().join("a.nxsh")).unwrap(), "{ broken");
    assert_eq!(tree(dir.path()), set(&["a.nxsh", "a (2).nxsh"]));
}

#[test]
#[cfg_attr(not(windows), ignore = "B and b are one name only where file names ignore case")]
fn two_items_wanting_one_name_the_one_already_there_keeps_it() {
    let (dir, mut store) = setup();
    let load = seed(&mut store);
    let sessions: Vec<_> = load.sessions.iter().cloned().map(|mut s| {
        if s.id == "a" {
            s.name = "B".into();
            s.parent_id = None;
        }
        s
    }).collect();
    let report = store.save(&load.folders, &sessions);
    assert_eq!(report.renamed, BTreeMap::from([("a".to_string(), "B (2)".to_string())]));
    assert_eq!(tree(dir.path()), set(&["F5/folder.nxfolder", "b.nxsh", "B (2).nxsh"]));
}

#[test]
fn an_invalid_name_is_repaired_and_reported() {
    let (dir, mut store) = setup();
    store.load();
    let report = store.save(&[folder("f", "x/y", None, "")], &[session("s", "a:b", Some("f"))]);
    assert_eq!(
        report.renamed,
        BTreeMap::from([("f".to_string(), "x_y".to_string()), ("s".to_string(), "a_b".to_string())])
    );
    assert_eq!(tree(dir.path()), set(&["x_y/a_b.nxsh"]));
}

#[test]
fn renaming_the_original_keeps_its_id_away_from_a_copy() {
    let (dir, mut store) = setup();
    store.load();
    store.save(&[], &[session("jh", "JH1", None)]);
    fs::copy(dir.path().join("JH1.nxsh"), dir.path().join("JH1 - Copy.nxsh")).unwrap();
    let load = store.load();
    let sessions: Vec<_> = load.sessions.iter().cloned().map(|mut s| {
        if s.id == "jh" {
            s.name = "JH1 production jump host".into();
        }
        s
    }).collect();
    store.save(&[], &sessions);
    let names: BTreeMap<_, _> = NxshStore::new(dir.path().to_path_buf())
        .load()
        .sessions
        .into_iter()
        .map(|s| (s.id, s.name))
        .collect();
    assert_eq!(names.get("jh").map(String::as_str), Some("JH1 production jump host"));
}

#[test]
fn after_a_load_error_nothing_is_written() {
    let (dir, _) = setup();
    let blocked = dir.path().join("blocked");
    fs::write(&blocked, "x").unwrap();
    let mut other = NxshStore::new(blocked.clone());
    other.load();
    let report = other.save(&[], &[session("s", "s", None)]);
    assert!(!report.failed.is_empty());
    assert_eq!(fs::read_to_string(&blocked).unwrap(), "x");
}

#[test]
fn a_locked_secret_given_for_migration_is_written_as_it_was() {
    let (dir, mut store) = setup();
    store.load();
    store.lock_secrets("s", BTreeMap::from([("password".to_string(), "enc:v1:unreadable".to_string())]));
    let mut s = session("s", "s", None);
    s.password = String::new();
    store.save(&[], &[s]);
    let written: Value = serde_json::from_str(&fs::read_to_string(dir.path().join("s.nxsh")).unwrap()).unwrap();
    assert_eq!(written["password"], "enc:v1:unreadable");
}
