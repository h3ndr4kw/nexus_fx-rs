//! What `NxshStore` must never do to a sessions folder: overwrite a change
//! made outside the app, remove what it does not know, or write outside the
//! folder. Port of the store parts of `test/services/nxsh_safety_test.dart`
//! (its tests of the session manager come with the manager).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime};
use nexus_core::sessions::model::{SessionFolder, SessionProfile};
use nexus_core::sessions::nxsh::NxshStore;
use tempfile::TempDir;

fn at() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()
}

/// A temporary directory and the sessions folder inside it (not created).
fn setup() -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Sessions");
    (temp, folder)
}

fn session(id: &str, name: &str, parent: Option<&str>) -> SessionProfile {
    let mut s = SessionProfile::new(id.into(), name.into(), at());
    s.parent_id = parent.map(str::to_owned);
    s.host = format!("{name}.example");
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

fn put(folder: &Path, rel: &str, text: &str) {
    let path = folder.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Changes a session file behind the app's back.
fn edit_outside(folder: &Path, rel: &str) {
    let path = folder.join(rel);
    let text = fs::read_to_string(&path).unwrap().replacen(".example", ".outside", 1);
    fs::write(path, text).unwrap();
}

/// What the old sessions.json of the Dart migration tests holds.
fn legacy() -> (Vec<SessionFolder>, Vec<SessionProfile>) {
    (
        vec![folder("f5", "F5", None, "lbs")],
        vec![session("a", "a", Some("f5")), session("b", "b", None)],
    )
}

/// Every file and directory below `dir`, as forward-slash relative paths;
/// directories end in `/`.
fn everything(dir: &Path) -> BTreeSet<String> {
    fn walk(dir: &Path, rel: &str, out: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            let child = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if entry.file_type().unwrap().is_dir() {
                out.insert(format!("{child}/"));
                walk(&entry.path(), &child, out);
            } else {
                out.insert(child);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(dir, "", &mut out);
    out
}

// Migration: the store the move uses is not loaded, so nothing already in
// the folder is its own.

#[test]
fn keeps_what_was_already_in_the_folder_and_uses_a_directory_of_the_same_name() {
    let (_temp, dir) = setup();
    put(&dir, "Synced/folder.nxfolder", r#"{"description":"from the other PC"}"#);
    fs::create_dir_all(dir.join("F5")).unwrap();
    let (folders, sessions) = legacy();

    let report = NxshStore::new(dir.clone()).save(&folders, &sessions);

    assert!(report.is_clean(), "{report:?}");
    assert_eq!(fs::read_to_string(dir.join("Synced/folder.nxfolder")).unwrap(), r#"{"description":"from the other PC"}"#);
    assert!(dir.join("F5/a.nxsh").is_file());
    assert!(!dir.join("F5 (2)").exists());
}

#[test]
fn a_failed_move_removes_only_what_it_wrote() {
    let (_temp, dir) = setup();
    put(&dir, "Synced/folder.nxfolder", r#"{"description":"keep"}"#);
    fs::create_dir_all(dir.join("F5")).unwrap();
    // A directory where the second file goes makes that write fail.
    fs::create_dir_all(dir.join("b.nxsh.tmp")).unwrap();
    let (folders, sessions) = legacy();
    let mut store = NxshStore::new(dir.clone());

    let report = store.save(&folders, &sessions);
    assert!(!report.failed.is_empty());
    assert!(store.remove_created(), "everything it wrote is gone");

    assert!(dir.join("Synced/folder.nxfolder").is_file());
    assert!(dir.join("F5").is_dir());
    assert!(dir.join("b.nxsh.tmp").is_dir());
    assert!(!NxshStore::holds_sessions(&dir));
}

/// Final review: a file the move wrote and another program holds open cannot
/// be taken back, and the caller has to know.
#[cfg(windows)]
#[test]
fn removing_what_it_wrote_says_when_a_file_is_still_there() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_temp, dir) = setup();
    let (folders, sessions) = legacy();
    let mut store = NxshStore::new(dir.clone());
    let report = store.save(&folders, &sessions);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    // Opened without sharing: Windows refuses to delete the file meanwhile.
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("F5/a.nxsh")).unwrap();

    assert!(!store.remove_created());

    assert!(dir.join("F5/a.nxsh").is_file());
    assert!(!dir.join("b.nxsh").exists(), "what could be removed is gone");
    drop(held);
}

#[test]
fn an_interrupted_move_is_offered_again_and_finishes() {
    let (_temp, dir) = setup();
    let (folders, sessions) = legacy();
    // What a move killed after one file leaves behind.
    assert!(NxshStore::new(dir.clone()).save(&folders, &sessions).is_clean());
    fs::remove_file(dir.join("b.nxsh")).unwrap();

    let mut store = NxshStore::new(dir.clone());
    store.adopt_sessions(&sessions.iter().map(|s| s.id.clone()).collect());
    let report = store.save(&folders, &sessions);

    assert!(report.is_clean(), "{report:?}");
    let names: BTreeSet<_> = NxshStore::new(dir.clone()).load().sessions.into_iter().map(|s| s.name).collect();
    assert_eq!(names, BTreeSet::from(["a".to_string(), "b".to_string()]));
    assert!(!dir.join("F5/a (2).nxsh").exists());
}

#[test]
fn deleting_a_folder_keeps_it_while_a_file_changed_outside_is_still_in_it() {
    let (_temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();
    let f5 = folder("f5", "F5", None, "lbs");
    store.save(
        std::slice::from_ref(&f5),
        &[session("one", "one", Some("f5")), session("two", "two", Some("f5"))],
    );
    edit_outside(&dir, "F5/one.nxsh");

    // The manager keeps the folder of a session it could not delete.
    let report = store.save(&[f5], &[]);

    assert_eq!(report.skipped, ["one"]);
    assert!(dir.join("F5/one.nxsh").is_file());
    assert!(!dir.join("F5/two.nxsh").exists());
    assert!(dir.join("F5/folder.nxfolder").is_file());

    // Removed from the lists after all, it still stays while the file is there.
    store.save(&[], &[]);
    assert!(dir.join("F5/one.nxsh").is_file());
}

#[test]
fn a_value_that_makes_decoding_throw_an_error_only_loses_that_file() {
    let (_temp, dir) = setup();
    put(&dir, "huge.nxsh", r#"{"format":"nxsh","version":1,"port":1e999}"#);
    put(&dir, "fine.nxsh", r#"{"format":"nxsh","version":1,"id":"fine"}"#);

    let load = NxshStore::new(dir.clone()).load();

    assert_eq!(load.sessions.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["fine"]);
    assert_eq!(load.unreadable, [dir.join("huge.nxsh").display().to_string()]);
}

#[test]
fn a_rename_that_died_half_way_is_finished_on_the_next_load() {
    let (_temp, dir) = setup();
    put(&dir, "jh.nxsh.renaming", r#"{"format":"nxsh","version":1,"id":"jh"}"#);
    let load = NxshStore::new(dir.clone()).load();
    assert_eq!(load.sessions.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["jh"]);
    assert!(dir.join("jh.nxsh").is_file());
}

#[test]
fn renaming_the_folder_of_an_original_keeps_its_id_away_from_a_copy() {
    let (_temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();
    store.save(&[folder("a", "A", None, "")], &[session("jh", "JH", Some("a"))]);
    put(&dir, "B/JH.nxsh", &fs::read_to_string(dir.join("A/JH.nxsh")).unwrap());
    let load = store.load();

    let folders: Vec<_> = load.folders.iter().cloned().map(|mut f| {
        if f.name == "A" {
            f.name = "Z".into();
        }
        f
    }).collect();
    store.save(&folders, &load.sessions);

    let reopened = NxshStore::new(dir.clone()).load();
    let owner = reopened.sessions.iter().find(|s| s.id == "jh").unwrap();
    let parent = reopened.folders.iter().find(|f| Some(&f.id) == owner.parent_id.as_ref()).unwrap();
    assert_eq!(parent.name, "Z");
}

// Review focus 1: a change made outside the app is never overwritten.

#[test]
fn a_file_changed_outside_the_app_is_not_overwritten() {
    let (_temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();
    let mut web01 = session("web01", "web01", None);
    web01.host = "10.0.0.1".into();
    store.save(&[], &[web01]);
    let load = store.load();
    let (folders, mut sessions) = (load.folders, load.sessions);

    // Another program rewrites the file; the app changes the same session.
    let outside = fs::read_to_string(dir.join("web01.nxsh")).unwrap().replace("10.0.0.1", "10.0.0.99");
    fs::write(dir.join("web01.nxsh"), &outside).unwrap();
    sessions[0].description = "edited in the app".into();
    let report = store.save(&folders, &sessions);

    assert!(!report.is_clean());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fs::read_to_string(dir.join("web01.nxsh")).unwrap(), outside);
}

// Review focus 4: names on a file system that ignores case and reserves some.

#[test]
fn names_that_differ_only_by_case_get_two_files() {
    let (_temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();

    let report = store.save(&[], &[session("upper", "Web", None), session("lower", "web", None)]);

    assert!(report.failed.is_empty() && report.skipped.is_empty(), "{report:?}");
    let files: Vec<_> = everything(&dir).into_iter().filter(|p| p.ends_with(".nxsh")).collect();
    assert_eq!(files.len(), 2, "{files:?}");
    let load = NxshStore::new(dir.clone()).load();
    let ids: BTreeSet<_> = load.sessions.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, BTreeSet::from(["lower", "upper"]));
    let host = |id: &str| load.sessions.iter().find(|s| s.id == id).unwrap().host.clone();
    assert_eq!(host("upper"), "Web.example");
    assert_eq!(host("lower"), "web.example");
}

#[test]
fn a_reserved_or_invalid_name_never_escapes_the_folder() {
    let (temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();
    let names = ["CON", "a/b", "..", "x."];
    let folders: Vec<_> = names.iter().enumerate().map(|(i, n)| folder(&format!("f{i}"), n, None, "")).collect();
    let mut sessions: Vec<_> = names.iter().enumerate().map(|(i, n)| session(&format!("top{i}"), n, None)).collect();
    sessions.extend(names.iter().enumerate().map(|(i, n)| session(&format!("in{i}"), n, Some(&format!("f{i}")))));

    let report = store.save(&folders, &sessions);

    assert!(report.failed.is_empty() && report.skipped.is_empty(), "{report:?}");
    assert_eq!(report.renamed.len(), 12, "{report:?}");
    let outside: Vec<_> = everything(temp.path()).into_iter().filter(|p| !p.starts_with("Sessions/")).collect();
    assert!(outside.is_empty(), "{outside:?}");
    for path in everything(&dir) {
        assert!(path.ends_with('/') || path.ends_with(".nxsh"), "{path}");
    }
    let load = NxshStore::new(dir.clone()).load();
    assert_eq!(load.sessions.len(), 8);
    assert_eq!(load.folders.len(), 4);
    assert!(load.unreadable.is_empty());
}

#[test]
fn deleting_a_folder_keeps_files_the_store_does_not_know() {
    let (_temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();
    store.save(
        &[folder("f", "F", None, "described"), folder("g", "G", Some("f"), "")],
        &[session("s", "s", Some("g"))],
    );
    fs::write(dir.join("F/G/notes.txt"), "mine").unwrap();

    let report = store.save(&[], &[]);

    assert!(report.is_clean(), "{report:?}");
    assert_eq!(fs::read_to_string(dir.join("F/G/notes.txt")).unwrap(), "mine");
    assert_eq!(everything(&dir), BTreeSet::from(["F/".to_string(), "F/G/".to_string(), "F/G/notes.txt".to_string()]));
}

// What the store cannot name exactly, it leaves alone.

/// `name` followed by something that is not valid Unicode in a file name.
fn not_unicode(name: &str) -> OsString {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let mut wide: Vec<u16> = name.encode_utf16().collect();
        wide.push(0xD800);
        OsString::from_wide(&wide)
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = name.as_bytes().to_vec();
        bytes.push(0xFF);
        OsString::from_vec(bytes)
    }
}

#[test]
fn a_directory_whose_name_is_not_unicode_is_never_renamed_written_or_removed() {
    let (_temp, dir) = setup();
    let odd = dir.join(not_unicode("odd"));
    fs::create_dir_all(&odd).unwrap();
    fs::write(odd.join("s.nxsh"), r#"{"format":"nxsh","version":1,"id":"s"}"#).unwrap();
    let before = everything(&dir);
    let mut store = NxshStore::new(dir.clone());
    let load = store.load();
    assert_eq!(load.folders.len(), 1);
    let odd_id = load.folders[0].id.clone();

    let mut renamed = load.folders[0].clone();
    renamed.name = "renamed".into();
    renamed.description = "described".into();
    let report = store.save(
        &[renamed, folder("sub", "sub", Some(&odd_id), "")],
        &[session("n", "n", Some(&odd_id))],
    );
    assert_eq!(report.failed.len(), 3, "{report:?}");
    assert_eq!(everything(&dir), before);

    let report = store.save(&[], &[]);
    assert!(report.failed.is_empty(), "{report:?}");
    assert_eq!(everything(&dir), before);
    assert!(odd.join("s.nxsh").is_file());
}

#[test]
fn a_session_never_lands_in_a_directory_named_like_the_unreadable_one() {
    let (_temp, dir) = setup();
    fs::create_dir_all(dir.join(not_unicode("odd"))).unwrap();
    let mut store = NxshStore::new(dir.clone());
    let load = store.load();
    let odd = load.folders[0].clone();
    // A directory that really has the name the unreadable one is shown with.
    fs::create_dir_all(dir.join(&odd.name)).unwrap();
    let before = everything(&dir);

    let mut moved = load.folders[0].clone();
    moved.name = "moved".into();
    let report = store.save(&[moved], &[session("n", "n", Some(&odd.id))]);

    assert!(!report.failed.is_empty(), "{report:?}");
    assert_eq!(everything(&dir), before);
}

// A rename never replaces a file that is not the item's own (unlike Dart).

#[test]
fn a_stranded_renaming_file_survives_a_case_only_rename() {
    let (_temp, dir) = setup();
    let mut store = NxshStore::new(dir.clone());
    store.load();
    store.save(&[], &[session("a", "a", None)]);
    // Left by an earlier rename that load cannot finish: a.nxsh is taken.
    let stranded = r#"{"format":"nxsh","version":1,"id":"stranded","host":"left.example"}"#;
    put(&dir, "a.nxsh.renaming", stranded);
    let load = store.load();
    assert!(dir.join("a.nxsh.renaming").is_file());

    let mut a = load.sessions[0].clone();
    a.name = "A".into();
    let report = store.save(&[], &[a]);

    assert_eq!(report.failed, ["A: a.nxsh.renaming is in the way"]);
    assert_eq!(fs::read_to_string(dir.join("a.nxsh.renaming")).unwrap(), stranded);
    assert!(exact_names(&dir).contains("a.nxsh"));
}

/// The exact names in `dir`, letter case included.
fn exact_names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
}

/// Makes the new, empty directory `dir` case-sensitive; false where that is
/// not possible.
fn case_sensitive_dir(dir: &Path) -> bool {
    fs::create_dir_all(dir).unwrap();
    #[cfg(windows)]
    {
        std::process::Command::new("fsutil.exe")
            .args(["file", "setCaseSensitiveInfo"])
            .arg(dir)
            .arg("enable")
            .output()
            .is_ok_and(|out| out.status.success())
    }
    #[cfg(not(windows))]
    {
        let probe = dir.join("probe");
        fs::write(&probe, "").unwrap();
        let sensitive = !dir.join("PROBE").exists();
        fs::remove_file(probe).unwrap();
        sensitive
    }
}

#[test]
fn a_case_only_rename_onto_another_sessions_file_takes_a_free_name() {
    let (_temp, dir) = setup();
    if !case_sensitive_dir(&dir) {
        eprintln!("skipped: no case-sensitive directory can be made here");
        return;
    }
    let mut store = NxshStore::new(dir.clone());
    store.load();
    store.save(&[], &[session("lower", "web", None), session("upper", "Web", None)]);
    assert_eq!(exact_names(&dir), BTreeSet::from(["Web.nxsh".to_string(), "web.nxsh".to_string()]));
    let upper_before = fs::read_to_string(dir.join("Web.nxsh")).unwrap();
    let load = store.load();

    let sessions: Vec<_> = load.sessions.iter().cloned().map(|mut s| {
        if s.id == "lower" {
            s.name = "Web".into();
        }
        s
    }).collect();
    let report = store.save(&[], &sessions);

    assert_eq!(report.renamed, std::collections::BTreeMap::from([("lower".to_string(), "Web (2)".to_string())]));
    assert!(report.failed.is_empty() && report.skipped.is_empty(), "{report:?}");
    assert_eq!(fs::read_to_string(dir.join("Web.nxsh")).unwrap(), upper_before);
    assert_eq!(exact_names(&dir), BTreeSet::from(["Web (2).nxsh".to_string(), "Web.nxsh".to_string()]));
    let names: BTreeSet<_> = NxshStore::new(dir.clone()).load().sessions.into_iter().map(|s| (s.id, s.name)).collect();
    assert_eq!(names, BTreeSet::from([("lower".to_string(), "Web (2)".to_string()), ("upper".to_string(), "Web".to_string())]));
}
