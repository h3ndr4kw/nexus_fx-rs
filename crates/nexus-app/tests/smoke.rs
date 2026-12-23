//! `nexus-app --smoke` on a throwaway home: the window opens, the LOCAL
//! session answers a typed command, the app quits with "smoke ok".

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nexus_core::paths::AppPaths;
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::{SessionProfile, SessionProtocol};

fn temp_root() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("nexus-app-smoke-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(root.join("Documents")).unwrap();
    root
}

fn run_smoke(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nexus-app"))
        .arg("--smoke")
        .env("USERPROFILE", root)
        .env("HOME", root)
        // Not zsh: it asks a new home about its set-up before the first prompt.
        .env("SHELL", "/bin/sh")
        .env("NEXUS_DOCUMENTS_DIR", root.join("Documents"))
        .output()
        .expect("could not start nexus-app")
}

fn assert_smoke_ok(output: &Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "exit {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}", output.status);
    assert!(stdout.contains("smoke ok"), "stdout:\n{stdout}\nstderr:\n{stderr}");
}

#[test]
fn smoke_run_opens_the_local_session_and_quits() {
    let root = temp_root();
    let output = run_smoke(&root);
    let _ = std::fs::remove_dir_all(&root);
    assert_smoke_ok(&output);
}

/// A home whose sessions are still in the old single `sessions.json`: the
/// smoke run asks nothing, moves nothing and leaves the file as it was.
#[test]
fn smoke_run_leaves_a_legacy_sessions_file_as_it_was() {
    let root = temp_root();
    let paths = AppPaths::with_roots(&root, &root.join("Documents"));
    #[cfg(target_os = "linux")]
    let paths = paths.with_sessions_in_documents();
    let legacy = paths.legacy_sessions_file();
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    {
        // Seeds LOCAL; one SSH session with a made-up host is added.
        let mut sessions = SessionManager::load(legacy.clone());
        let mut ssh = SessionProfile::new("sess_smoke_ssh".into(), "web01".into(), chrono::Local::now().naive_local());
        ssh.protocol = SessionProtocol::Ssh;
        ssh.host = "web01.invalid".into();
        sessions.create_session(ssh).unwrap();
    }
    let before = std::fs::read(&legacy).expect("the legacy file was written");
    let folder = paths.default_sessions_dir();
    assert!(!folder.exists());

    let output = run_smoke(&root);
    let after = std::fs::read(&legacy);
    let moved = folder.exists();
    let _ = std::fs::remove_dir_all(&root);
    assert_smoke_ok(&output);
    assert_eq!(after.ok(), Some(before), "sessions.json is byte for byte what it was");
    assert!(!moved, "nothing was moved into the sessions folder");
}
