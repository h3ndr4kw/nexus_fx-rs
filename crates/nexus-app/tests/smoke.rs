//! `nexus-app --smoke` on a throwaway home: the window opens, the LOCAL
//! session answers a typed command, the app quits with "smoke ok".

use std::path::PathBuf;
use std::process::Command;

fn temp_root() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("nexus-app-smoke-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(root.join("Documents")).unwrap();
    root
}

#[test]
fn smoke_run_opens_the_local_session_and_quits() {
    let root = temp_root();
    let output = Command::new(env!("CARGO_BIN_EXE_nexus-app"))
        .arg("--smoke")
        .env("USERPROFILE", &root)
        .env("HOME", &root)
        .env("NEXUS_DOCUMENTS_DIR", root.join("Documents"))
        .output()
        .expect("could not start nexus-app");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = std::fs::remove_dir_all(&root);
    assert!(output.status.success(), "exit {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}", output.status);
    assert!(stdout.contains("smoke ok"), "stdout:\n{stdout}\nstderr:\n{stderr}");
}
