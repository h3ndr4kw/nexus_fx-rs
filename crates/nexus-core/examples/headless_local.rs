//! Opens the local shell through `nexus-core` alone, with no UI: proof that a
//! scheduler or an agent can drive sessions through the same `Workspace` the
//! app uses.
//!
//! Run: `cargo run -p nexus-core --example headless_local`

use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_core::known_hosts::RejectAll;
use nexus_core::paths::AppPaths;
use nexus_core::terminal::TextScope;
use nexus_core::workspace::{Workspace, WorkspaceConfig};

const MARKER: &str = "nexus-headless-ok";
const DEADLINE: Duration = Duration::from_secs(15);

fn main() {
    // A throwaway home, so the example never reads or writes the real data.
    let home = tempfile::tempdir().expect("temp home");
    let documents = home.path().join("Documents");
    let workspace = Workspace::start(WorkspaceConfig {
        paths: AppPaths::with_roots(home.path(), &documents),
        prompter: Arc::new(RejectAll),
        runtime: None,
    });

    let id = workspace
        .open_session("sess_local_default", (100, 30))
        .expect("the seeded LOCAL session opens");
    // The typed command is echoed too, so build the marker from two halves:
    // only the shell's output contains it whole.
    let (head, tail) = MARKER.split_at(6);
    workspace.send_bytes(&[id], format!("echo {head}\"\"{tail}\r").as_bytes());

    let runtime = workspace.runtime();
    let started = Instant::now();
    let screen = loop {
        let screen = runtime
            .block_on(workspace.read_text(id, TextScope::Screen))
            .unwrap_or_default();
        if screen.lines().any(|line| line.trim() == MARKER) {
            break Some(screen);
        }
        if started.elapsed() > DEADLINE {
            eprintln!("timed out after {DEADLINE:?}; screen was:\n{screen}");
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };

    runtime.block_on(workspace.close_session_and_flush(id));
    match screen {
        Some(screen) => {
            println!("{screen}");
            println!("--- {MARKER} found after {:?}", started.elapsed());
        }
        None => std::process::exit(1),
    }
}
