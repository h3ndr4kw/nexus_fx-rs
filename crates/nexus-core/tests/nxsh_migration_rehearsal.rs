//! Rehearses the move to `.nxsh` files on a copy of a real sessions.json:
//!
//!     NXSH_REHEARSAL_JSON=<path to sessions.json> cargo test -p nexus-core --test nxsh_migration_rehearsal
//!
//! The named file is only read. Output is counts, never session content.
//! Port of `test/tool/nxsh_migration_rehearsal_test.dart`.

use std::collections::BTreeMap;
use std::fs;

use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::nxsh::session_signature;
use serde_json::Value;

/// id -> where the session is and what it holds.
fn describe(m: &SessionManager) -> BTreeMap<String, String> {
    m.sessions()
        .iter()
        .map(|s| (s.id.clone(), format!("{}|{}", m.full_path_label(s), session_signature(s))))
        .collect()
}

#[test]
fn a_real_sessions_json_survives_the_move_to_files() {
    let Some(source) = std::env::var_os("NXSH_REHEARSAL_JSON") else {
        println!("skipped: set NXSH_REHEARSAL_JSON to run");
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let legacy = temp.path().join("sessions.json");
    fs::copy(&source, &legacy).unwrap();
    let folder = temp.path().join("Sessions");
    let open = || SessionManager::open_storage(folder.clone(), legacy.clone());

    // Counted from the file itself, not from what the app made of it.
    let raw: Value = serde_json::from_str(&fs::read_to_string(&legacy).unwrap()).unwrap();
    let count = |key: &str| raw[key].as_array().map_or(0, Vec::len);
    let (raw_sessions, raw_folders) = (count("sessions"), count("folders"));
    let mut before = open();
    assert!(before.pending_migration().is_some());
    let expected = describe(&before);
    let folders = before.folders().len();
    let with_password = |m: &SessionManager| m.sessions().iter().filter(|s| !s.password.is_empty()).count();
    let passwords_before = with_password(&before);

    assert_eq!(before.migrate_to_folder(), Ok(()));
    let after = open();

    let actual = describe(&after);
    let different = expected.iter().filter(|(id, line)| actual.get(*id) != Some(line)).count();
    println!(
        "sessions {} -> {}, folders {folders} -> {}, with password {passwords_before} -> {}, different {different}, warning: {}",
        expected.len(),
        actual.len(),
        after.folders().len(),
        with_password(&after),
        after.storage_warning().unwrap_or_else(|| "none".into()),
    );
    assert_eq!(actual.len(), raw_sessions);
    assert_eq!(after.folders().len(), raw_folders);
    assert_eq!(actual.len(), expected.len());
    assert_eq!(different, 0);
    assert_eq!(after.folders().len(), folders);
    assert_eq!(after.storage_warning(), None);
}
