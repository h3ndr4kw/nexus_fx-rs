//! `SessionManager` on a folder of `.nxsh` files, and the move from
//! `sessions.json`. Port of `test/services/session_manager_folder_test.dart`
//! and of the manager tests of `test/services/nxsh_safety_test.dart`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime};
use nexus_core::sessions::manager::{ItemRef, SessionManager};
use nexus_core::sessions::model::{JumpHostMode, SessionProfile};
use nexus_core::sessions::nxsh::NxshStore;
use nexus_core::sessions::SessionsError;
use serde_json::Value;
use tempfile::TempDir;

/// A temporary directory with the sessions folder and the old
/// `sessions.json` inside it (neither created).
struct Env {
    _temp: TempDir,
    folder: PathBuf,
    legacy: PathBuf,
}

fn env() -> Env {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Sessions");
    let legacy = temp.path().join("sessions.json");
    Env { _temp: temp, folder, legacy }
}

impl Env {
    fn open(&self) -> SessionManager {
        SessionManager::open_storage(self.folder.clone(), self.legacy.clone())
    }

    /// `<legacy><suffix>`, such as `sessions.json.migrated`.
    fn beside(&self, suffix: &str) -> PathBuf {
        let mut name = OsString::from(self.legacy.as_os_str());
        name.push(suffix);
        PathBuf::from(name)
    }

    /// Every file below the sessions folder, as forward-slash relative paths.
    fn tree(&self) -> BTreeSet<String> {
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
        if self.folder.is_dir() {
            walk(&self.folder, "", &mut out);
        }
        out
    }

    /// Every file below the sessions folder with its bytes.
    fn bytes(&self) -> BTreeMap<String, Vec<u8>> {
        self.tree().into_iter().map(|rel| (rel.clone(), fs::read(self.folder.join(&rel)).unwrap())).collect()
    }

    fn put(&self, rel: &str, text: &str) {
        let path = self.folder.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Changes a session file behind the app's back.
    fn edit_outside(&self, rel: &str) {
        let path = self.folder.join(rel);
        let text = fs::read_to_string(&path).unwrap().replacen(".example", ".outside", 1);
        fs::write(path, text).unwrap();
    }

    /// An old-style sessions.json: folder F5 (described "lbs") with `node`
    /// behind jump host `jh`, the LOCAL session, and `extra`.
    fn write_legacy(&self, extra: &[SessionProfile]) {
        let mut old = SessionManager::load(self.legacy.clone());
        let f5 = old.create_folder(None, "F5", "lbs").unwrap();
        old.create_session(session("jh", "JH1", None, "jump-secret", None)).unwrap();
        old.create_session(session("node", "node", Some(&f5.id), "pw", Some("jh"))).unwrap();
        for s in extra {
            old.create_session(s.clone()).unwrap();
        }
    }

    /// The old file of the safety tests: F5 with `a`, `b` at the top, LOCAL.
    fn write_safety_legacy(&self) {
        let mut old = SessionManager::load(self.legacy.clone());
        let f5 = old.create_folder(None, "F5", "lbs").unwrap();
        old.create_session(session("a", "a", Some(&f5.id), "pw-a", None)).unwrap();
        old.create_session(session("b", "b", None, "pw-b", None)).unwrap();
    }

    fn legacy_json(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(&self.legacy).unwrap()).unwrap()
    }

    fn write_legacy_json(&self, data: &Value) {
        fs::write(&self.legacy, serde_json::to_string(data).unwrap()).unwrap();
    }
}

fn at() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()
}

fn session(id: &str, name: &str, parent: Option<&str>, password: &str, jump: Option<&str>) -> SessionProfile {
    let mut s = SessionProfile::new(id.into(), name.into(), at());
    s.parent_id = parent.map(str::to_owned);
    s.host = format!("{name}.example");
    s.username = "root".into();
    s.password = password.into();
    if let Some(jump) = jump {
        s.jump_host_mode = JumpHostMode::ExistingSession;
        s.jump_session_id = Some(jump.into());
    }
    s
}

fn simple(id: &str, name: &str) -> SessionProfile {
    session(id, name, None, "pw", None)
}

fn by_id<'a>(m: &'a SessionManager, id: &str) -> &'a SessionProfile {
    m.session(id).unwrap_or_else(|| panic!("no session {id}"))
}

fn names(m: &SessionManager) -> BTreeSet<String> {
    m.sessions().iter().map(|s| s.name.clone()).collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---- session_manager_folder_test.dart ------------------------------------

/// Dart: "a fresh install seeds LOCAL.nxsh".
#[test]
fn a_fresh_folder_gets_the_local_session_file() {
    let e = env();
    let m = e.open();
    assert!(m.uses_folder());
    assert_eq!(m.pending_migration(), None);
    assert_eq!(m.storage_folder(), e.folder.as_path());
    assert_eq!(e.tree(), set(&["LOCAL.nxsh"]));
    assert_eq!(m.sessions()[0].id, "sess_local_default");
}

/// Dart: "a migrated install with an empty folder stays empty and writes nothing".
#[test]
fn a_migrated_marker_stops_the_seed() {
    let e = env();
    fs::write(e.beside(".migrated"), "{}").unwrap();
    let m = e.open();
    assert!(m.sessions().is_empty());
    assert!(!e.folder.exists());
}

#[test]
fn with_an_old_sessions_json_it_keeps_using_it_and_asks() {
    let e = env();
    e.write_legacy(&[]);
    let m = e.open();
    assert!(!m.uses_folder());
    assert_eq!(m.pending_migration(), Some(3));
    assert_eq!(m.storage_folder(), e.folder.as_path());
    assert!(!e.folder.exists());
}

#[test]
fn the_legacy_file_is_untouched_until_the_move() {
    let e = env();
    e.write_legacy(&[]);
    let before = fs::read(&e.legacy).unwrap();
    let m = e.open();
    assert_eq!(m.pending_migration(), Some(3));
    assert_eq!(m.name_problem("a/b", None, false, None), None, "no file names while the old file is in use");
    drop(m);
    assert_eq!(fs::read(&e.legacy).unwrap(), before);
    assert!(!e.folder.exists());
    assert!(!e.beside(".migrating").exists());
}

#[test]
fn migration_moves_folders_sessions_jump_hosts_and_passwords_then_renames_the_old_file() {
    let e = env();
    e.write_legacy(&[]);
    let mut m = e.open();

    assert_eq!(m.migrate_to_folder(), Ok(()));

    assert_eq!(e.tree(), set(&["LOCAL.nxsh", "JH1.nxsh", "F5/node.nxsh", "F5/folder.nxfolder"]));
    assert!(!e.legacy.exists());
    assert!(e.beside(".migrated").exists());
    assert!(!e.beside(".migrating").exists());
    assert!(m.uses_folder());
    assert_eq!(m.pending_migration(), None);

    let reopened = e.open();
    let node = reopened.sessions().iter().find(|s| s.name == "node").unwrap();
    assert_eq!(reopened.full_path_label(node), "F5 / node");
    let route = reopened.resolve_route(node).unwrap();
    assert_eq!(route.jump_host.as_deref(), Some("JH1.example"));
    assert_eq!(route.jump_password.as_deref(), Some("jump-secret"));
    assert_eq!(reopened.folders().len(), 1);
    assert_eq!(reopened.folders()[0].description, "lbs");
}

/// Dart: "an undecryptable password keeps its stored value through migration
/// and later edits" (the brief's placeholder value instead of `enc:v1:lost`).
#[test]
fn a_secret_the_legacy_file_could_not_decrypt_survives_the_move() {
    let e = env();
    e.write_legacy(&[]);
    let mut data = e.legacy_json();
    for s in data["sessions"].as_array_mut().unwrap() {
        if s["id"] == "jh" {
            s["password"] = "enc:v1:AAAA:BBBB".into();
        }
    }
    e.write_legacy_json(&data);
    let mut m = e.open();

    assert_eq!(m.migrate_to_folder(), Ok(()));
    let stored: Value = serde_json::from_str(&fs::read_to_string(e.folder.join("JH1.nxsh")).unwrap()).unwrap();
    assert_eq!(stored["password"], "enc:v1:AAAA:BBBB");

    let mut jh = by_id(&m, "jh").clone();
    jh.host = "moved".into();
    m.update_session(jh).unwrap();

    let stored: Value = serde_json::from_str(&fs::read_to_string(e.folder.join("JH1.nxsh")).unwrap()).unwrap();
    assert_eq!(stored["host"], "moved");
    assert_eq!(stored["password"], "enc:v1:AAAA:BBBB");
}

#[test]
fn invalid_and_clashing_names_are_adjusted_during_migration() {
    let e = env();
    e.write_legacy(&[simple("s1", "a/b"), simple("s2", "x"), simple("s3", "X")]);
    let mut m = e.open();

    assert_eq!(m.migrate_to_folder(), Ok(()));

    // `x` and `X` are two files on Linux and clash elsewhere.
    let upper = if cfg!(target_os = "linux") { "X" } else { "X (2)" };
    let tree = e.tree();
    for name in ["a_b", "x", upper] {
        assert!(tree.contains(&format!("{name}.nxsh")), "{name} in {tree:?}");
    }
    let names = names(&m);
    for name in ["a_b", "x", upper] {
        assert!(names.contains(name), "{name} in {names:?}");
    }
}

#[test]
fn a_failed_migration_leaves_sessions_json_and_no_nxsh_files() {
    let e = env();
    e.write_legacy(&[]);
    let before = fs::read(&e.legacy).unwrap();
    let mut m = e.open();
    fs::write(&e.folder, "in the way").unwrap();

    assert!(m.migrate_to_folder().is_err());

    assert_eq!(fs::read(&e.legacy).unwrap(), before);
    assert!(!m.uses_folder());
    assert_eq!(m.pending_migration(), Some(3));
    assert!(!e.beside(".migrating").exists());
}

#[test]
fn service_operations_are_persisted_as_files() {
    let e = env();
    let mut m = e.open();
    let f5 = m.create_folder(None, "F5", "").unwrap();
    m.create_session(simple("a", "a")).unwrap();
    assert_eq!(e.tree(), set(&["LOCAL.nxsh", "a.nxsh"]));

    m.duplicate_session("a").unwrap();
    assert!(e.tree().contains("a - Copy.nxsh"));

    m.cut_item(ItemRef::Session("a".into()));
    m.paste_into(Some(&f5.id)).unwrap();
    assert!(e.tree().contains("F5/a.nxsh"));

    let mut renamed = f5.clone();
    renamed.name = "F6".into();
    m.update_folder(renamed).unwrap();
    assert!(e.tree().contains("F6/a.nxsh"));

    m.delete_folder(&f5.id).unwrap();
    assert_eq!(e.tree(), set(&["LOCAL.nxsh", "a - Copy.nxsh"]));
    assert!(!e.folder.join("F6").exists());
}

#[test]
fn a_move_onto_a_taken_name_is_suffixed_and_the_model_follows() {
    let e = env();
    let mut m = e.open();
    let f5 = m.create_folder(None, "F5", "").unwrap();
    m.create_session(session("a", "node", Some(&f5.id), "pw", None)).unwrap();
    m.create_session(simple("b", "node")).unwrap();

    m.move_session("b", Some(&f5.id)).unwrap();

    assert_eq!(by_id(&m, "b").name, "node (2)");
    let tree = e.tree();
    assert!(tree.contains("F5/node.nxsh") && tree.contains("F5/node (2).nxsh"), "{tree:?}");
}

#[test]
fn an_external_edit_is_kept_reloaded_and_warned_about() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("a", "a")).unwrap();
    let file = e.folder.join("a.nxsh");
    fs::write(&file, fs::read_to_string(&file).unwrap().replacen("a.example", "outside.example", 1)).unwrap();

    let mut a = by_id(&m, "a").clone();
    a.host = "mine".into();
    assert!(matches!(m.update_session(a), Err(SessionsError::Storage(_))));

    assert!(fs::read_to_string(&file).unwrap().contains("outside.example"));
    assert_eq!(by_id(&m, "a").host, "outside.example");
    let warning = m.storage_warning().unwrap();
    assert!(warning.contains("\"a\"") && warning.contains("not saved"), "{warning}");
    m.mark_warning_seen();
    m.reload();
    assert_eq!(m.storage_warning(), None);
}

#[test]
fn unreadable_files_are_counted_in_the_warning() {
    let e = env();
    e.open();
    fs::write(e.folder.join("bad.nxsh"), "{").unwrap();
    let m = e.open();
    assert!(m.uses_folder());
    let warning = m.storage_warning().unwrap();
    assert!(warning.contains("1 file could not be read"), "{warning}");
    assert_eq!(warning, "1 file could not be read and is left as it is.");
}

#[test]
fn name_problem_refuses_invalid_and_taken_names_ignoring_case() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("a", "x")).unwrap();
    let check = |name: &str, except: Option<&str>| m.name_problem(name, None, false, except);
    assert!(check("a/b", None).is_some());
    assert_eq!(check("X", None).as_deref(), Some("\"X\" already exists in this folder."));
    assert_eq!(check("X", Some("a")), None);
    assert_eq!(m.name_problem("x", None, true, None), None);
}

// ---- nxsh_safety_test.dart, the tests that go through the manager ---------

#[test]
fn keeps_what_was_already_in_the_folder_and_uses_a_directory_of_the_same_name() {
    let e = env();
    e.write_safety_legacy();
    e.put("Synced/folder.nxfolder", r#"{"description":"from the other PC"}"#);
    fs::create_dir_all(e.folder.join("F5")).unwrap();
    let mut m = e.open();
    assert_eq!(m.pending_migration(), Some(3));

    assert_eq!(m.migrate_to_folder(), Ok(()));

    assert!(e.folder.join("Synced/folder.nxfolder").is_file());
    assert!(e.folder.join("F5/a.nxsh").is_file());
    assert!(!e.folder.join("F5 (2)").exists());
}

#[test]
fn a_failed_move_removes_only_what_it_wrote() {
    let e = env();
    e.write_safety_legacy();
    e.put("Synced/folder.nxfolder", r#"{"description":"keep"}"#);
    fs::create_dir_all(e.folder.join("F5")).unwrap();
    // A directory where the second file goes makes that write fail.
    fs::create_dir_all(e.folder.join("b.nxsh.tmp")).unwrap();
    let mut m = e.open();

    assert!(m.migrate_to_folder().is_err());

    assert!(e.folder.join("Synced/folder.nxfolder").is_file());
    assert!(e.folder.join("F5").is_dir());
    assert!(!NxshStore::holds_sessions(&e.folder));
    assert!(e.legacy.exists());
    assert!(!e.beside(".migrating").exists());
    assert!(!m.uses_folder());
}

/// Final review: a move that failed and could not take back one of the files
/// it wrote (another program had it open) must not let that file pass for
/// the sessions folder at the next start. The marker stays, so the next
/// start still works from the old file and offers the move again.
#[cfg(windows)]
#[test]
fn a_failed_move_that_leaves_a_file_behind_is_offered_again() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    // The other program is a thread that opens a session file, without
    // sharing it, as soon as the move has written it. Whether it gets there
    // before the move fails is a matter of timing, so the scene is set up
    // again until it did.
    for _ in 0..500 {
        let e = env();
        e.write_safety_legacy();
        // A directory where the last file goes makes that write fail.
        fs::create_dir_all(e.folder.join("b.nxsh.tmp")).unwrap();
        let mut m = e.open();
        let candidates = [e.folder.join("LOCAL.nxsh"), e.folder.join("F5").join("a.nxsh")];
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let other_program = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                for path in &candidates {
                    if let Ok(file) = fs::OpenOptions::new().read(true).share_mode(0).open(path) {
                        return Some(file);
                    }
                }
                std::hint::spin_loop();
            }
            None
        });
        let moved = m.migrate_to_folder();
        stop.store(true, Ordering::Relaxed);
        let held = other_program.join().unwrap();
        assert!(moved.is_err());
        let Some(held) = held else { continue };

        assert!(e.tree().iter().any(|f| f.ends_with(".nxsh")), "a session file stayed behind");
        assert!(e.beside(".migrating").exists(), "the marker stays while a file could not be taken back");
        assert!(!m.uses_folder());
        // The next start: still the old file, and the move is offered again.
        let next_start = e.open();
        assert!(!next_start.uses_folder());
        assert_eq!(next_start.pending_migration(), Some(3));
        assert_eq!(names(&next_start), set(&["LOCAL", "a", "b"]));
        drop(next_start);

        // Once the other program lets go, the move finishes and takes the
        // file it left behind for its own.
        drop(held);
        fs::remove_dir(e.folder.join("b.nxsh.tmp")).unwrap();
        let mut m = e.open();
        assert_eq!(m.migrate_to_folder(), Ok(()));
        assert_eq!(names(&e.open()), set(&["LOCAL", "a", "b"]));
        assert!(!e.tree().iter().any(|f| f.contains(" (2)")), "nothing was written twice: {:?}", e.tree());
        assert!(!e.beside(".migrating").exists());
        return;
    }
    panic!("the helper thread never got hold of a session file");
}

/// A folder that gained sessions after the app started (a sync from another
/// PC, for one) is not merged into.
#[test]
fn a_folder_that_gained_sessions_since_the_start_refuses_the_move() {
    let e = env();
    e.write_safety_legacy();
    let before = fs::read(&e.legacy).unwrap();
    let mut m = e.open();
    assert_eq!(m.pending_migration(), Some(3));
    e.put("other.nxsh", r#"{"format":"nxsh","version":1,"id":"other"}"#);

    let reason = m.migrate_to_folder().unwrap_err();

    assert!(reason.contains("already holds sessions"), "{reason}");
    assert_eq!(e.tree(), set(&["other.nxsh"]));
    assert_eq!(fs::read(&e.legacy).unwrap(), before);
    assert!(!e.beside(".migrating").exists());
    assert!(!m.uses_folder());
}

#[test]
fn an_interrupted_move_is_offered_again_and_finishes() {
    let e = env();
    e.write_safety_legacy();
    // What a move killed after one file leaves behind.
    let mut first = e.open();
    assert_eq!(first.migrate_to_folder(), Ok(()));
    fs::remove_file(e.folder.join("b.nxsh")).unwrap();
    fs::rename(e.beside(".migrated"), &e.legacy).unwrap();
    fs::write(e.beside(".migrating"), e.folder.display().to_string()).unwrap();

    let mut m = e.open();
    assert_eq!(m.pending_migration(), Some(3));
    assert_eq!(m.migrate_to_folder(), Ok(()));

    assert_eq!(names(&e.open()), set(&["LOCAL", "a", "b"]));
    assert!(!e.beside(".migrating").exists());
    assert!(!e.folder.join("F5/a (2).nxsh").exists());
}

/// Review focus 3: the same with only one of three files written.
#[test]
fn a_move_killed_halfway_starts_again_from_the_legacy_file() {
    let e = env();
    e.write_legacy(&[]);
    let local = SessionManager::load(e.legacy.clone()).session("sess_local_default").unwrap().clone();
    let mut store = NxshStore::new(e.folder.clone());
    assert!(store.save(&[], &[local]).is_clean());
    fs::write(e.beside(".migrating"), e.folder.display().to_string()).unwrap();

    let mut m = e.open();
    assert_eq!(m.pending_migration(), Some(3));
    assert!(!m.uses_folder());
    assert_eq!(m.sessions().len(), 3);

    assert_eq!(m.migrate_to_folder(), Ok(()));

    let reopened = e.open();
    assert_eq!(reopened.sessions().len(), 3);
    assert_eq!(names(&reopened), set(&["LOCAL", "JH1", "node"]));
    assert!(e.beside(".migrated").exists());
    assert!(!e.legacy.exists());
    assert!(!e.beside(".migrating").exists());
}

// The `.migrating` marker names the file the old one is renamed to (a Rust
// addition): a marker whose move finished is stale and never hides the folder.

#[test]
fn a_finished_moves_marker_never_hides_the_folder() {
    let e = env();
    let mut old = SessionManager::load(e.legacy.clone());
    old.create_session(simple("a", "a")).unwrap();
    drop(old);
    let mut m = e.open();
    assert_eq!(m.migrate_to_folder(), Ok(()));
    let mut a = by_id(&m, "a").clone();
    a.host = "new.example".into();
    m.update_session(a).unwrap();
    drop(m);
    let before = e.bytes();
    // What a move killed after its rename leaves, then an old sessions.json
    // coming back (an older build, a restored backup).
    fs::write(e.beside(".migrating"), format!("{}\nsessions.json.migrated", e.folder.display())).unwrap();
    fs::copy(e.beside(".migrated"), &e.legacy).unwrap();

    let mut m = e.open();

    assert!(m.uses_folder());
    assert_eq!(m.pending_migration(), None);
    assert_eq!(by_id(&m, "a").host, "new.example");
    assert_eq!(e.bytes(), before);
    assert!(!e.beside(".migrating").exists());
    assert_eq!(m.migrate_to_folder(), Err("There is nothing to move.".to_string()));
    assert_eq!(e.bytes(), before);
}

#[test]
fn the_marker_the_move_writes_names_the_kept_file() {
    let e = env();
    e.write_safety_legacy();
    fs::write(e.beside(".migrating"), e.folder.display().to_string()).unwrap();
    // A directory where the second file goes makes that write fail.
    fs::create_dir_all(e.folder.join("b.nxsh.tmp")).unwrap();
    let mut m = e.open();
    assert_eq!(m.pending_migration(), Some(3));

    assert!(m.migrate_to_folder().is_err());

    // A resumed move that fails keeps its marker.
    let marker = fs::read_to_string(e.beside(".migrating")).unwrap();
    let lines: Vec<&str> = marker.lines().collect();
    assert_eq!(lines, [e.folder.display().to_string().as_str(), "sessions.json.migrated"]);
}

#[test]
fn a_marker_without_an_old_file_is_removed() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("a", "a")).unwrap();
    drop(m);
    let before = e.bytes();
    fs::write(e.beside(".migrating"), e.folder.display().to_string()).unwrap();

    let m = e.open();

    assert!(m.uses_folder());
    assert_eq!(m.pending_migration(), None);
    assert!(!e.beside(".migrating").exists());
    assert!(!e.legacy.exists());
    assert_eq!(e.bytes(), before);
}

#[test]
fn an_interruption_next_to_an_older_migrated_file_is_still_offered() {
    let e = env();
    e.write_legacy(&[]);
    fs::write(e.beside(".migrated"), "{}").unwrap();
    fs::write(e.beside(".migrating"), format!("{}\nsessions.json.migrated.2", e.folder.display())).unwrap();

    let mut m = e.open();
    assert_eq!(m.pending_migration(), Some(3));
    assert_eq!(m.migrate_to_folder(), Ok(()));

    assert!(e.beside(".migrated.2").is_file());
    assert_eq!(fs::read_to_string(e.beside(".migrated")).unwrap(), "{}");
    assert!(!e.legacy.exists());
    assert!(!e.beside(".migrating").exists());
    assert_eq!(names(&e.open()), set(&["LOCAL", "JH1", "node"]));
}

#[test]
fn a_sessions_json_that_only_partly_loads_is_neither_moved_nor_rewritten() {
    let e = env();
    e.write_safety_legacy();
    let mut data = e.legacy_json();
    // Dart's loader stops at a port that is not a number; the Rust reader
    // reads such a port as 22, and stops at a session without an id.
    data["sessions"][1]["id"] = 5.into();
    e.write_legacy_json(&data);
    let before = fs::read(&e.legacy).unwrap();

    let mut m = e.open();
    assert!(matches!(m.create_session(simple("n", "n")), Err(SessionsError::ReadOnly)));

    assert_eq!(m.pending_migration(), None);
    let warning = m.storage_warning().unwrap();
    assert!(warning.contains("could not be read"), "{warning}");
    assert_eq!(fs::read(&e.legacy).unwrap(), before);
    assert_eq!(m.migrate_to_folder(), Err("There is nothing to move.".to_string()));
    assert!(!e.folder.exists());
}

#[test]
fn a_corrupt_legacy_file_is_not_offered_for_the_move() {
    let e = env();
    let bytes: &[u8] = b"{\"version\":1,\"sessions\":[{\"id\":\"s1\",\"na";
    fs::write(&e.legacy, bytes).unwrap();

    let m = e.open();

    assert!(m.load_error().is_some());
    assert_eq!(m.pending_migration(), None);
    assert!(!m.uses_folder());
    assert_eq!(
        m.storage_warning(),
        Some(format!("{} could not be read completely. Nothing will be saved.", e.legacy.display()))
    );
    assert_eq!(fs::read(&e.legacy).unwrap(), bytes);
    assert!(!e.folder.exists());
}

#[test]
fn a_window_still_on_sessions_json_does_not_recreate_it_after_another_one_moved_it() {
    let e = env();
    e.write_legacy(&[]);
    let mut old = e.open();
    let mut other = e.open();
    assert_eq!(other.migrate_to_folder(), Ok(()));

    let result = old.create_session(simple("n", "n"));

    assert!(matches!(&result, Err(SessionsError::Storage(text)) if text.contains("moved")), "{result:?}");
    assert!(!e.legacy.exists());
    assert_eq!(
        old.storage_warning().as_deref(),
        Some("Could not save: another window moved the sessions to files. Restart NexusFX.")
    );
    assert!(old.session("n").is_none(), "a failed save in the old file rolls memory back");
}

/// Dart: "an edit made while the folder is being read again is kept". The
/// Rust manager is synchronous, so the reload cannot interleave with the
/// edit; what remains is that an edit and a create after a reload are kept.
#[test]
fn an_edit_made_after_the_folder_is_read_again_is_kept() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("a", "a")).unwrap();

    m.reload();
    let mut a = by_id(&m, "a").clone();
    a.host = "new".into();
    m.update_session(a).unwrap();
    m.create_session(simple("b", "b")).unwrap();

    let after = e.open();
    assert_eq!(by_id(&after, "a").host, "new");
    assert!(names(&after).contains("b"));
}

#[test]
fn a_value_that_makes_decoding_throw_an_error_only_loses_that_file() {
    let e = env();
    let mut m = e.open();
    e.put("huge.nxsh", r#"{"format":"nxsh","version":1,"port":1e999}"#);

    m.reload();

    assert_eq!(names(&m), set(&["LOCAL"]));
    assert!(m.storage_warning().unwrap().contains("1 file could not be read"));
}

#[test]
fn renaming_the_folder_of_an_original_keeps_its_id_away_from_a_copy() {
    let e = env();
    let mut m = e.open();
    let a = m.create_folder(None, "A", "").unwrap();
    m.create_session(session("jh", "JH", Some(&a.id), "pw", None)).unwrap();
    e.put("B/JH.nxsh", &fs::read_to_string(e.folder.join("A/JH.nxsh")).unwrap());
    m.reload();

    let mut folder = m.folders().iter().find(|f| f.name == "A").unwrap().clone();
    folder.name = "Z".into();
    m.update_folder(folder).unwrap();

    let reopened = e.open();
    let owner = by_id(&reopened, "jh");
    assert_eq!(reopened.full_path_label(owner), "Z / JH");
}

#[test]
fn a_save_problem_stays_until_the_warning_has_been_shown() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("a", "a")).unwrap();
    e.edit_outside("a.nxsh");
    let mut a = by_id(&m, "a").clone();
    a.host = "mine".into();
    assert!(m.update_session(a).is_err());

    m.reload();
    assert!(m.storage_warning().unwrap().contains("not saved"));

    m.mark_warning_seen();
    m.reload();
    assert_eq!(m.storage_warning(), None);
}

// ---- the brief's review focus ---------------------------------------------

#[test]
fn an_outside_change_is_reported_and_memory_follows_the_disk() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("w", "web01")).unwrap();
    e.edit_outside("web01.nxsh");

    let mut w = by_id(&m, "w").clone();
    w.host = "mine.example".into();
    let result = m.update_session(w);

    assert!(matches!(&result, Err(SessionsError::Storage(_))), "{result:?}");
    let expected = "\"web01\" changed outside the app, so your change was not saved. Make it again.";
    assert_eq!(m.storage_warning().as_deref(), Some(expected));
    if let Err(SessionsError::Storage(text)) = result {
        assert_eq!(text, expected);
    }
    assert_eq!(by_id(&m, "w").host, "web01.outside");
    assert!(fs::read_to_string(e.folder.join("web01.nxsh")).unwrap().contains("web01.outside"));
}

#[test]
fn a_folder_path_that_is_a_file_is_an_error_not_a_fresh_start() {
    let e = env();
    e.write_legacy(&[]);
    fs::write(&e.folder, "not a folder").unwrap();
    let legacy_before = fs::read(&e.legacy).unwrap();
    let folder_before = fs::read(&e.folder).unwrap();

    let mut m = e.open();

    assert!(m.load_error().unwrap().ends_with("is not a folder."), "{:?}", m.load_error());
    assert!(m.sessions().is_empty());
    assert_eq!(m.pending_migration(), None);
    assert!(matches!(m.create_session(simple("n", "n")), Err(SessionsError::ReadOnly)));
    m.reload();
    assert!(matches!(m.create_folder(None, "F", ""), Err(SessionsError::ReadOnly)));
    assert_eq!(fs::read(&e.legacy).unwrap(), legacy_before);
    assert_eq!(fs::read(&e.folder).unwrap(), folder_before);
}

#[test]
fn a_reload_that_succeeds_ends_read_only() {
    let e = env();
    fs::write(&e.folder, "not a folder").unwrap();
    let mut m = e.open();
    assert!(m.load_error().is_some());

    fs::remove_file(&e.folder).unwrap();
    fs::create_dir(&e.folder).unwrap();
    m.reload();

    assert_eq!(m.load_error(), None);
    m.create_session(simple("n", "n")).unwrap();
    assert!(e.folder.join("n.nxsh").is_file());
}

#[test]
fn name_problems_use_darts_words() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("p", "Prod")).unwrap();
    let check = |name: &str, except: Option<&str>| m.name_problem(name, None, false, except);
    assert_eq!(check("prod", None).as_deref(), Some("\"prod\" already exists in this folder."));
    assert_eq!(check("CON", None).as_deref(), Some("\"CON\" is reserved by Windows."));
    assert_eq!(check("a:b", None).as_deref(), Some("A name cannot contain < > : \" / \\ | ? *"));
    assert_eq!(check("x.", None).as_deref(), Some("A name cannot end with a dot or a space."));
    assert_eq!(check("Prod", Some("p")), None);
}

#[test]
fn reload_picks_up_a_file_added_outside() {
    let e = env();
    let mut m = e.open();
    e.put("outside.nxsh", r#"{"format":"nxsh","version":1,"id":"o","host":"outside.example"}"#);
    assert!(m.session("o").is_none());

    m.reload();

    assert_eq!(by_id(&m, "o").name, "outside");
    assert_eq!(by_id(&m, "o").host, "outside.example");
    assert_eq!(m.storage_warning(), None);
}

#[test]
fn a_rename_the_store_had_to_adjust_shows_in_memory() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("a", "one")).unwrap();
    m.create_session(simple("b", "two")).unwrap();

    let mut a = by_id(&m, "a").clone();
    a.name = "web".into();
    m.update_session(a).unwrap();
    let mut b = by_id(&m, "b").clone();
    b.name = "web".into();
    assert!(m.update_session(b).is_ok());

    assert_eq!(by_id(&m, "a").name, "web");
    assert_eq!(by_id(&m, "b").name, "web (2)");
    assert!(e.tree().contains("web (2).nxsh"));
    assert_eq!(m.storage_warning(), None);
}

// Dart `nxsh_safety_test.dart`: the delete tests.

#[test]
fn a_folder_with_a_session_that_could_not_be_deleted_stays() {
    let e = env();
    let mut m = e.open();
    let f5 = m.create_folder(None, "F5", "lbs").unwrap();
    let sub = m.create_folder(Some(&f5.id), "Sub", "").unwrap();
    let empty = m.create_folder(Some(&f5.id), "Empty", "").unwrap();
    m.create_session(session("one", "one", Some(&sub.id), "pw", None)).unwrap();
    m.create_session(session("two", "two", Some(&f5.id), "pw", None)).unwrap();
    e.edit_outside("F5/Sub/one.nxsh");

    assert!(matches!(m.delete_folder(&f5.id), Err(SessionsError::Storage(_))));
    m.create_session(simple("other", "other")).unwrap();

    assert!(e.folder.join("F5/Sub/one.nxsh").is_file());
    assert!(!e.folder.join("F5/two.nxsh").exists());
    assert!(!e.folder.join("F5/Empty").exists());
    assert!(e.folder.join("F5/folder.nxfolder").is_file());
    let path: Vec<_> = m.breadcrumb(Some(&sub.id)).iter().map(|f| f.name.clone()).collect();
    assert_eq!(path, ["F5", "Sub"]);
    assert!(m.folders().iter().all(|f| f.id != empty.id));
    assert_eq!(by_id(&m, "one").host, "one.outside");
}

#[test]
fn a_jump_host_that_could_not_be_deleted_keeps_its_dependents() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("jh", "jh")).unwrap();
    m.create_session(session("t", "t", None, "pw", Some("jh"))).unwrap();
    m.create_session(simple("free", "free")).unwrap();
    m.create_session(session("u", "u", None, "pw", Some("free"))).unwrap();
    e.edit_outside("jh.nxsh");

    let result = m.delete_sessions(&["jh".to_owned(), "free".to_owned()]);

    assert!(matches!(result, Err(SessionsError::Storage(_))), "{result:?}");
    let t = by_id(&m, "t");
    assert_eq!((t.jump_host_mode, t.jump_session_id.as_deref()), (JumpHostMode::ExistingSession, Some("jh")));
    // The one that is really gone releases its dependants, on disk too.
    assert_eq!(by_id(&e.open(), "u").jump_host_mode, JumpHostMode::Direct);
}

#[test]
fn deleting_while_the_folder_is_gone_resets_nobody() {
    let e = env();
    let mut m = e.open();
    m.create_session(simple("jh", "jh")).unwrap();
    m.create_session(session("t", "t", None, "pw", Some("jh"))).unwrap();
    fs::remove_dir_all(&e.folder).unwrap();
    fs::write(&e.folder, "not a folder").unwrap();

    assert!(matches!(m.delete_session("jh"), Err(SessionsError::Storage(_))));

    assert_eq!(by_id(&m, "t").jump_session_id.as_deref(), Some("jh"));
    assert!(m.load_error().is_some());
}

/// Session groups keep `groups.nxgroups` beside the session files; the store
/// must leave it alone (2026-12-21 session groups design §4.2).
#[test]
fn the_session_store_leaves_groups_alone() {
    let e = env();
    let mut m = e.open();
    let s = m.create_session(session("a", "alpha", None, "", None)).unwrap();
    let groups = e.folder.join("groups.nxgroups");
    let bytes = br#"{"format":"nxgroups","version":1,"groups":[]}"#;
    fs::write(&groups, bytes).unwrap();
    m.create_session(session("b", "beta", None, "", None)).unwrap();
    let mut renamed = s.clone();
    renamed.name = "alpha-2".into();
    m.update_session(renamed).unwrap();
    m.delete_session("b").unwrap();
    m.reload();
    assert_eq!(fs::read(&groups).unwrap(), bytes);
    assert_eq!(m.storage_warning(), None);
}
