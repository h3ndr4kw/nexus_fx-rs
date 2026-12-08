//! `NxshStore::load`: a sessions folder read into folders and sessions. Port
//! of `test/services/nxsh_store_load_test.dart`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::time::SystemTime;

use nexus_core::sessions::nxsh::{NxshLoad, NxshStore};
use serde_json::{json, Value};

fn put(root: &Path, rel: &str, content: &Value) {
    let text = match content {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn session(id: Option<&str>) -> Value {
    let mut s = json!({"format": "nxsh", "version": 1, "host": "h"});
    if let Some(id) = id {
        s["id"] = id.into();
    }
    s
}

fn load(root: &Path) -> NxshLoad {
    NxshStore::new(root.to_path_buf()).load()
}

#[test]
fn nested_directories_become_folders() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "F5/dps/a.nxsh", &session(Some("a")));
    put(root, "F5/folder.nxfolder", &json!({"description": "load balancers"}));
    put(root, "b.nxsh", &session(Some("b")));
    put(root, "notes.txt", &json!("ignored"));

    let load = load(root);

    let f5 = load.folders.iter().find(|f| f.name == "F5").unwrap();
    let dps = load.folders.iter().find(|f| f.name == "dps").unwrap();
    assert_eq!(load.folders.len(), 2);
    assert_eq!(f5.parent_id, None);
    assert_eq!(dps.parent_id.as_deref(), Some(f5.id.as_str()));
    assert_eq!(f5.description, "load balancers");
    assert_eq!(dps.description, "");
    let parents: HashMap<&str, Option<&str>> =
        load.sessions.iter().map(|s| (s.name.as_str(), s.parent_id.as_deref())).collect();
    assert_eq!(parents, HashMap::from([("a", Some(dps.id.as_str())), ("b", None)]));
    assert!(load.unreadable.is_empty());
    assert_eq!(load.error, None);
}

#[test]
fn walk_order_is_depth_first_by_name_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for rel in ["b.nxsh", "A/c.nxsh", "A/z/d.nxsh", "a2.nxsh", "C.nxsh", "B/e.nxsh"] {
        put(root, rel, &session(None));
    }

    let load = load(root);

    let folders: Vec<&str> = load.folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(folders, ["A", "z", "B"]);
    let sessions: Vec<&str> = load.sessions.iter().map(|s| s.name.as_str()).collect();
    // "b" sorts before "b.nxsh".
    assert_eq!(sessions, ["c", "d", "a2", "e", "b", "C"]);
}

/// Dart reads the time with a stat of the folder; on Windows the parent's
/// listing can still hold the time from before the last change inside it.
#[test]
fn a_folder_time_comes_from_a_stat_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "F5/a.nxsh", &session(Some("a")));
    std::thread::sleep(std::time::Duration::from_millis(50));
    put(root, "F5/b.nxsh", &session(Some("b")));

    let load = load(root);

    let stat = fs::metadata(root.join("F5")).unwrap().modified().unwrap();
    let expected = chrono::DateTime::<chrono::Local>::from(stat).naive_local();
    assert_eq!(load.folders[0].modified_at, expected);
}

#[test]
fn a_broken_or_wrongly_typed_file_is_reported_and_the_rest_load() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "ok.nxsh", &session(Some("ok")));
    put(root, "broken.nxsh", &json!("{"));
    let mut typed = session(Some("t"));
    typed["port"] = "22".into();
    put(root, "typed.nxsh", &typed);

    let load = load(root);

    let names: Vec<&str> = load.sessions.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["ok"]);
    assert_eq!(load.unreadable.len(), 2);
    assert!(load.unreadable.iter().any(|p| p.ends_with("broken.nxsh")));
    assert!(load.unreadable.iter().any(|p| p.ends_with("typed.nxsh")));
}

fn ids(load: &NxshLoad) -> BTreeMap<String, String> {
    load.sessions.iter().map(|s| (s.name.clone(), s.id.clone())).collect()
}

#[test]
fn duplicate_ids_the_shortest_file_name_keeps_the_id() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for name in ["JH1", "JH1 - Copy", "JH1-PC"] {
        put(root, &format!("{name}.nxsh"), &session(Some("jh")));
    }
    let mut store = NxshStore::new(root.to_path_buf());

    let first = ids(&store.load());

    assert_eq!(first["JH1"], "jh");
    assert_eq!(first.values().collect::<std::collections::HashSet<_>>().len(), 3);
    assert_eq!(ids(&store.load()), first);
    assert_eq!(ids(&load(root)), first);
}

#[test]
fn duplicate_ids_of_equal_length_go_to_the_first_path_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "b/x.nxsh", &session(Some("jh")));
    put(root, "A/x.nxsh", &session(Some("jh")));

    let load = load(root);

    let owner = load.sessions.iter().find(|s| s.id == "jh").unwrap();
    let folder = load.folders.iter().find(|f| Some(&f.id) == owner.parent_id.as_ref()).unwrap();
    assert_eq!(folder.name, "A");
    assert_eq!(load.sessions.len(), 2);
    assert!(load.sessions.iter().any(|s| s.id != "jh" && s.id.starts_with("sess_")));
}

#[test]
fn a_missing_id_is_generated_and_stable_across_loads() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "hand.nxsh", &session(None));

    let first = load(root).sessions[0].id.clone();

    // sess_ + SHA-1 of "hand.nxsh", the lower-cased relative path.
    assert_eq!(first, "sess_2d0cc36af4306270d54d6de132cc53c9a72dcbdf");
    assert_eq!(load(root).sessions[0].id, first);
}

#[test]
fn the_fallback_id_ignores_the_case_of_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "F5/Hand.nxsh", &session(None));

    let id = load(root).sessions[0].id.clone();

    // sess_ + SHA-1 of "f5/hand.nxsh".
    assert_eq!(id, "sess_ff864b249ac0150d6e9d754879707d71a101fcad");
}

#[test]
fn folder_ids_stay_the_same_across_loads() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "F5/a.nxsh", &session(Some("a")));
    let mut store = NxshStore::new(root.to_path_buf());

    let first = store.load().folders[0].id.clone();

    assert_eq!(store.load().folders[0].id, first);
}

#[test]
fn a_missing_folder_is_empty_not_an_error() {
    let dir = tempfile::tempdir().unwrap();

    let load = load(&dir.path().join("nope"));

    assert_eq!(load.error, None);
    assert!(load.sessions.is_empty());
    assert!(load.folders.is_empty());
    assert!(!dir.path().join("nope").exists());
}

/// A drive letter with nothing behind it: no part of the path exists.
#[cfg(windows)]
#[test]
fn a_missing_folder_without_any_existing_ancestor_is_an_error() {
    let Some(drive) = ('D'..='Z').rev().find(|d| !Path::new(&format!("{d}:\\")).exists()) else {
        return;
    };
    let root = std::path::PathBuf::from(format!("{drive}:\\nexus-missing\\Sessions"));

    let load = load(&root);

    assert_eq!(
        load.error.as_deref(),
        Some(format!("{} is not available. Is its drive connected?", root.display()).as_str())
    );
    assert!(load.sessions.is_empty());
}

#[test]
fn a_root_that_is_a_file_reports_an_error() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "plain", &json!("x"));
    let root = dir.path().join("plain");

    let load = load(&root);

    assert_eq!(load.error, Some(format!("{} is not a folder.", root.display())));
}

#[test]
fn holds_sessions_looks_for_nxsh_at_any_depth() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(!NxshStore::holds_sessions(&root.join("nope")));
    put(root, "other.xsh", &json!("x"));
    assert!(!NxshStore::holds_sessions(root));
    put(root, "F5/dps/a.nxsh", &session(Some("a")));
    assert!(NxshStore::holds_sessions(root));
}

#[test]
fn an_interrupted_case_only_rename_gets_its_name_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "F5/web.nxsh.renaming", &session(Some("w")));

    let load = load(root);

    let names: Vec<&str> = load.sessions.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["web"]);
    assert!(root.join("F5/web.nxsh").is_file());
    assert!(!root.join("F5/web.nxsh.renaming").exists());
}

#[test]
fn a_stranded_rename_whose_name_is_taken_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "web.nxsh", &session(Some("w")));
    put(root, "web.nxsh.renaming", &session(Some("other")));

    let load = load(root);

    let ids: Vec<&str> = load.sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["w"]);
    assert!(root.join("web.nxsh.renaming").is_file());
}

/// Every entry below `root`: its kind, its bytes if a file, and when it was
/// last modified, so a rewrite with the same bytes shows too.
fn snapshot(root: &Path) -> BTreeMap<String, (Option<Vec<u8>>, SystemTime)> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeMap<String, (Option<Vec<u8>>, SystemTime)>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let child = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            // Not `entry.metadata()`: a listing can carry a stale directory time.
            let meta = fs::metadata(entry.path()).unwrap();
            let modified = meta.modified().unwrap();
            if meta.is_dir() {
                out.insert(format!("{child}/"), (None, modified));
                walk(&entry.path(), &child, out);
            } else {
                out.insert(child, (Some(fs::read(entry.path()).unwrap()), modified));
            }
        }
    }
    let mut out = BTreeMap::new();
    out.insert("/".into(), (None, fs::metadata(root).unwrap().modified().unwrap()));
    walk(root, "", &mut out);
    out
}

#[test]
fn loading_changes_nothing_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "F5/folder.nxfolder", &json!({"description": "load balancers"}));
    put(root, "F5/dps/a.nxsh", &session(Some("a")));
    put(root, "F5/broken.nxsh", &json!("{"));
    put(root, "JH1.nxsh", &session(Some("jh")));
    put(root, "JH1 - Copy.nxsh", &session(Some("jh")));
    put(root, "hand.nxsh", &session(None));
    let mut plain = session(Some("p"));
    plain["password"] = "made-up".into();
    put(root, "plain.nxsh", &plain);
    put(root, "notes.txt", &json!("not a session"));
    let before = snapshot(root);
    // File times can be coarse; a write after this pause shows as a new time.
    std::thread::sleep(std::time::Duration::from_millis(50));

    let mut store = NxshStore::new(root.to_path_buf());
    let load = store.load();
    store.load();

    assert_eq!(load.sessions.len(), 5);
    assert_eq!(load.unreadable.len(), 1);
    assert!(snapshot(root) == before, "loading changed the sessions folder");
}
