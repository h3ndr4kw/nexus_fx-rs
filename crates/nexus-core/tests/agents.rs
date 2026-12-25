//! The agents the workspace finds in its sessions, against a real shell and
//! the SSH test server. Titles are written with `write_local`: to the
//! terminal they are the same as output of the program.

mod support;

use std::sync::Arc;
use std::time::Duration;

use nexus_core::agents::{AgentInfo, AgentKind, AgentState};
use nexus_core::connection::ConnectionStatus;
use nexus_core::known_hosts::{HostKeyDecision, HostKeyPrompt, Prompter};
use nexus_core::paths::AppPaths;
use nexus_core::sessions::model::SessionProfile;
use nexus_core::settings::SettingsStore;
use nexus_core::workspace::{SessionId, Workspace, WorkspaceConfig, WorkspaceEvent};
use support::{ServerOptions, TestServer};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;

/// Longer than two of the watcher's rounds.
const SOME_ROUNDS: Duration = Duration::from_millis(1500);
const LOCAL: &str = "sess_local_default";

struct TrustAlways;

impl Prompter for TrustAlways {
    fn host_key(&self, _prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(HostKeyDecision::TrustAlways);
        rx
    }
}

fn workspace() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::start(WorkspaceConfig {
        paths: AppPaths::with_roots(dir.path(), &dir.path().join("Documents")),
        prompter: Arc::new(TrustAlways),
        runtime: Some(tokio::runtime::Handle::current()),
    });
    let shell = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
    SettingsStore::update_blocking(&ws.settings(), |s| s.local_shell = shell.into()).unwrap();
    (dir, ws)
}

async fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(tokio::time::Instant::now() < deadline, "{what} never happened");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn connected(ws: &Workspace, profile: &str) -> SessionId {
    let id = ws.open_session(profile, (100, 30)).unwrap();
    eventually("the connection", || matches!(ws.status(id), Some(ConnectionStatus::Connected { .. }))).await;
    id
}

async fn over_ssh(ws: &Workspace) -> (TestServer, SessionId) {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let mut p = SessionProfile::new("sess_web".into(), "web".into(), chrono::Local::now().naive_local());
    p.host = "127.0.0.1".into();
    p.port = server.port;
    p.username = "root".into();
    p.password = "pw".into();
    let profile = ws.sessions().lock().unwrap().create_session(p).unwrap().id;
    let id = connected(ws, &profile).await;
    (server, id)
}

fn title(ws: &Workspace, id: SessionId, title: &str) {
    ws.write_local(id, &format!("\x1b]0;{title}\x07"));
}

fn claude(state: AgentState, title: &str) -> Option<AgentInfo> {
    Some(AgentInfo { kind: AgentKind::Claude, state, title: Some(title.into()) })
}

/// The `AgentChanged` events that came so far.
fn changes(rx: &mut UnboundedReceiver<WorkspaceEvent>, id: SessionId) -> usize {
    let mut n = 0;
    while let Ok(event) = rx.try_recv() {
        n += usize::from(event == WorkspaceEvent::AgentChanged { id });
    }
    n
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_over_ssh_is_followed_by_its_title() {
    let (_dir, ws) = workspace();
    let (_server, id) = over_ssh(&ws).await;
    let mut rx = ws.subscribe();
    assert_eq!(ws.agent(id), None);
    title(&ws, id, "✳ Fix login");
    eventually("an idle Claude", || ws.agent(id) == claude(AgentState::Idle, "Fix login")).await;
    title(&ws, id, "✳ Fix login");
    tokio::time::sleep(SOME_ROUNDS).await;
    assert_eq!(changes(&mut rx, id), 1, "told once, though it was looked at again");
    title(&ws, id, "⠋ Fix login");
    eventually("a busy Claude", || ws.agent(id) == claude(AgentState::Working, "Fix login")).await;
    title(&ws, id, "root@web: ~");
    eventually("the end of Claude", || ws.agent(id).is_none()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(changes(&mut rx, id), 2);
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn opencode_over_ssh_is_followed_by_its_title_and_screen() {
    let (_dir, ws) = workspace();
    let (_server, id) = over_ssh(&ws).await;
    let opencode = |state, title: Option<&str>| {
        Some(AgentInfo { kind: AgentKind::OpenCode, state, title: title.map(str::to_string) })
    };
    title(&ws, id, "OpenCode");
    eventually("OpenCode", || ws.agent(id) == opencode(AgentState::Idle, None)).await;
    title(&ws, id, "OC | Fix login");
    ws.write_local(id, "\x1b[2J\x1b[H  \u{2503}  Build\r\n   \u{25a0}\u{2b1d}\u{2b1d}\u{2b1d} esc interrupt");
    eventually("OpenCode at work", || ws.agent(id) == opencode(AgentState::Working, Some("Fix login"))).await;
    ws.write_local(id, "\x1b[2J\x1b[H  \u{2503}  \u{25b3} Permission required\r\n  \u{2503}  enter confirm");
    eventually("OpenCode's question", || ws.agent(id) == opencode(AgentState::Waiting, Some("Fix login"))).await;
    // It empties its title when it ends.
    title(&ws, id, "");
    eventually("the end of OpenCode", || ws.agent(id).is_none()).await;
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_turning_title_alone_makes_no_agent() {
    let (_dir, ws) = workspace();
    let (_server, id) = over_ssh(&ws).await;
    title(&ws, id, "⠋ build");
    tokio::time::sleep(SOME_ROUNDS).await;
    assert_eq!(ws.agent(id), None);
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_title_makes_no_agent_in_a_local_tab() {
    let (_dir, ws) = workspace();
    let id = connected(&ws, LOCAL).await;
    title(&ws, id, "✳ x");
    tokio::time::sleep(SOME_ROUNDS).await;
    assert_eq!(ws.agent(id), None, "a title an agent left behind");
    ws.close_session(id);
}

/// Not a test: the agent of `a_local_agent_comes_and_goes_with_its_process`.
/// It ends with Enter; Ctrl+C is ignored where the tests' own shell has it
/// switched off.
#[test]
#[ignore]
fn sleeper() {
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_line(&mut String::new());
        std::process::exit(0);
    });
    std::thread::sleep(Duration::from_secs(60));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_local_agent_comes_and_goes_with_its_process() {
    let (dir, ws) = workspace();
    let agent = dir.path().join(if cfg!(windows) { "agy.exe" } else { "agy" });
    std::fs::copy(std::env::current_exe().unwrap(), &agent).unwrap();
    let id = connected(&ws, LOCAL).await;
    ws.send_command(&[id], &format!("\"{}\" --ignored --exact sleeper", agent.display()));
    let agy = AgentInfo { kind: AgentKind::Antigravity, state: AgentState::Idle, title: None };
    eventually("the agent", || ws.agent(id).as_ref() == Some(&agy)).await;
    ws.send_bytes(&[id], b"\r");
    eventually("the end of the agent", || ws.agent(id).is_none()).await;
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_ended_connection_has_no_agent() {
    let (_dir, ws) = workspace();
    let (_server, id) = over_ssh(&ws).await;
    title(&ws, id, "✳ Fix login");
    eventually("Claude", || ws.agent(id).is_some()).await;
    let mut rx = ws.subscribe();
    ws.disconnect_session(id).unwrap();
    eventually("the end", || matches!(ws.status(id), Some(ConnectionStatus::Stopped { .. }))).await;
    eventually("no agent", || ws.agent(id).is_none()).await;
    tokio::time::sleep(SOME_ROUNDS).await;
    assert_eq!(ws.agent(id), None, "its title is still on the terminal");
    assert_eq!(changes(&mut rx, id), 1);
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_connection_does_not_start_with_the_old_title() {
    let (_dir, ws) = workspace();
    let (_server, id) = over_ssh(&ws).await;
    title(&ws, id, "✳ Fix login");
    eventually("Claude", || ws.agent(id).is_some()).await;
    ws.disconnect_session(id).unwrap();
    eventually("the end", || matches!(ws.status(id), Some(ConnectionStatus::Stopped { .. }))).await;
    ws.restart_session(id).unwrap();
    eventually("the connection", || matches!(ws.status(id), Some(ConnectionStatus::Connected { .. }))).await;
    tokio::time::sleep(SOME_ROUNDS).await;
    assert_eq!(ws.agent(id), None, "Claude ended with the connection before");
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_pinned_agent_stays() {
    let (_dir, ws) = workspace();
    let id = connected(&ws, LOCAL).await;
    let mut rx = ws.subscribe();
    let agent = claude(AgentState::Working, "Release build");
    ws.pin_agent(id, agent.clone());
    assert_eq!(changes(&mut rx, id), 1);
    ws.send_bytes(&[id], b"echo hello\r");
    tokio::time::sleep(SOME_ROUNDS).await;
    assert_eq!(ws.agent(id), agent);
    ws.disconnect_session(id).unwrap();
    eventually("the end", || matches!(ws.status(id), Some(ConnectionStatus::Stopped { .. }))).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(ws.agent(id), agent);
    ws.close_session(id);
}
