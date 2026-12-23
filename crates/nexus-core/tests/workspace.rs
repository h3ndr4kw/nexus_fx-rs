//! The headless Workspace: sessions, events, logging and the stopped block.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use nexus_core::connection::ConnectionStatus;
use nexus_core::known_hosts::{HostKeyDecision, HostKeyPrompt, Prompter};
use nexus_core::paths::{AppPaths, FirstRunImport};
use nexus_core::settings::SettingsStore;
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::{JumpHostMode, SessionProfile};
use nexus_core::terminal::TextScope;
use nexus_core::workspace::{SessionId, Workspace, WorkspaceConfig, WorkspaceError, WorkspaceEvent};
use support::{ServerOptions, TestServer};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;

struct TrustAlways;

impl Prompter for TrustAlways {
    fn host_key(&self, _prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(HostKeyDecision::TrustAlways);
        rx
    }
}

struct Env {
    dir: tempfile::TempDir,
    paths: AppPaths,
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_roots(dir.path(), &dir.path().join("Documents"));
        Env { dir, paths }
    }

    fn start(&self) -> Workspace {
        Workspace::start(WorkspaceConfig {
            paths: self.paths.clone(),
            prompter: Arc::new(TrustAlways),
            runtime: Some(tokio::runtime::Handle::current()),
        })
    }

    fn logs(&self) -> PathBuf {
        self.dir.path().join("my-logs")
    }
}

fn now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

fn ssh_profile(ws: &Workspace, name: &str, port: u16) -> SessionProfile {
    let mut p = SessionProfile::new(format!("sess_{name}"), name.to_string(), now());
    p.host = "127.0.0.1".into();
    p.port = port;
    p.username = "root".into();
    p.password = "pw".into();
    ws.sessions().lock().unwrap().create_session(p).unwrap()
}

async fn server() -> TestServer {
    TestServer::start(ServerOptions::password("pw")).await
}

async fn event(rx: &mut UnboundedReceiver<WorkspaceEvent>) -> WorkspaceEvent {
    tokio::time::timeout(Duration::from_secs(15), rx.recv())
        .await
        .expect("no event within 15 s")
        .expect("event channel closed")
}

/// Events until one matches; returns everything seen, the match last.
async fn until(
    rx: &mut UnboundedReceiver<WorkspaceEvent>,
    mut pred: impl FnMut(&WorkspaceEvent) -> bool,
) -> Vec<WorkspaceEvent> {
    let mut seen = Vec::new();
    loop {
        let e = event(rx).await;
        let hit = pred(&e);
        seen.push(e);
        if hit {
            return seen;
        }
    }
}

fn is_connected(e: &WorkspaceEvent) -> bool {
    matches!(e, WorkspaceEvent::StateChanged { status: ConnectionStatus::Connected { .. }, .. })
}

fn is_stopped(e: &WorkspaceEvent) -> bool {
    matches!(e, WorkspaceEvent::StateChanged { status: ConnectionStatus::Stopped { .. }, .. })
}

async fn wait_text(ws: &Workspace, id: SessionId, needle: &str) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let text = ws.read_text(id, TextScope::ScreenAndScrollback).await.unwrap_or_default();
        if text.contains(needle) {
            return text;
        }
        assert!(tokio::time::Instant::now() < deadline, "{needle:?} never appeared:\n{text}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(tokio::time::Instant::now() < deadline, "{what} never happened");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Opens an SSH session on `server` and waits until it is connected.
async fn open_connected(
    ws: &Workspace,
    rx: &mut UnboundedReceiver<WorkspaceEvent>,
    profile: &SessionProfile,
) -> SessionId {
    let id = ws.open_session(&profile.id, (100, 30)).unwrap();
    until(rx, is_connected).await;
    id
}

fn tree(dir: &Path) -> Vec<(PathBuf, u64)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                walk(&entry.path(), out);
            } else {
                out.push((entry.path(), meta.len()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out.sort();
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_imports_dart_data_on_first_run_and_never_writes_to_the_dart_folder() {
    let env = Env::new();
    let dart = env.paths.dart_data_root();
    std::fs::create_dir_all(&dart).unwrap();
    {
        let mut m = SessionManager::load(dart.join("sessions.json"));
        let p = SessionProfile::new("sess_imported".into(), "Imported".into(), now());
        m.create_session(p).unwrap();
    }
    let before = tree(&dart);
    let before_bytes = std::fs::read(dart.join("sessions.json")).unwrap();

    let ws = env.start();
    assert!(matches!(ws.first_run_import(), FirstRunImport::CopiedFromDart(_)));
    assert!(ws.sessions().lock().unwrap().session("sess_imported").is_some());
    assert!(env.paths.legacy_sessions_file().is_file());

    // Use the workspace a bit, then check the Dart side is untouched.
    SettingsStore::update_blocking(&ws.settings(), |s| s.nexus_auto_session_logging = false).unwrap();
    assert_eq!(tree(&dart), before);
    assert_eq!(std::fs::read(dart.join("sessions.json")).unwrap(), before_bytes);

    // A second start finds the new root and does not import again.
    let ws2 = env.start();
    assert!(matches!(ws2.first_run_import(), FirstRunImport::AlreadyInitialised));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_import_is_reported_leaves_no_root_and_is_retried_next_start() {
    let env = Env::new();
    let dart = env.paths.dart_data_root();
    std::fs::create_dir_all(dart.join("config")).unwrap();
    std::fs::write(dart.join("sessions.json"), b"{\"version\":1,\"folders\":[],\"sessions\":[]}").unwrap();
    // Unreadable as a file: the copy fails.
    std::fs::create_dir(dart.join("config").join("settings.yaml")).unwrap();

    let ws = env.start();
    assert!(matches!(ws.first_run_import(), FirstRunImport::Failed(_)), "{:?}", ws.first_run_import());
    // The app still starts with the local profile, but must not have created
    // the data root, or the next start would never retry.
    assert!(ws.sessions().lock().unwrap().session("sess_local_default").is_some());
    assert!(!env.paths.data_root().exists(), "a failed import must leave no data root");
    drop(ws);

    std::fs::remove_dir(dart.join("config").join("settings.yaml")).unwrap();
    std::fs::write(dart.join("config").join("settings.yaml"), b"a: 1
").unwrap();
    let ws = env.start();
    assert!(matches!(ws.first_run_import(), FirstRunImport::CopiedFromDart(_)), "{:?}", ws.first_run_import());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retry_reloads_sessions_after_a_successful_retry() {
    let env = Env::new();
    let dart = env.paths.dart_data_root();
    std::fs::create_dir_all(&dart).unwrap();
    {
        let mut m = SessionManager::load(dart.join("sessions.json"));
        m.create_session(SessionProfile::new("sess_imported".into(), "Imported".into(), now())).unwrap();
    }
    // Reading the file fails, so the first import fails: on Windows it is held
    // with no sharing, elsewhere a folder is in its place.
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(dart.join("sessions.json")).unwrap()
    };
    #[cfg(not(windows))]
    {
        std::fs::rename(dart.join("sessions.json"), dart.join("aside")).unwrap();
        std::fs::create_dir(dart.join("sessions.json")).unwrap();
    }

    let ws = env.start();
    assert!(matches!(ws.first_run_import(), FirstRunImport::Failed(_)), "{:?}", ws.first_run_import());
    let sessions = ws.sessions();
    assert!(sessions.lock().unwrap().session("sess_imported").is_none());
    assert!(matches!(ws.retry_first_run_import(), FirstRunImport::Failed(_)));
    assert!(matches!(ws.first_run_import(), FirstRunImport::Failed(_)));

    #[cfg(windows)]
    drop(held);
    #[cfg(not(windows))]
    {
        std::fs::remove_dir(dart.join("sessions.json")).unwrap();
        std::fs::rename(dart.join("aside"), dart.join("sessions.json")).unwrap();
    }
    let outcome = ws.retry_first_run_import();
    assert!(matches!(outcome, FirstRunImport::CopiedFromDart(_)), "{outcome:?}");
    assert!(matches!(ws.first_run_import(), FirstRunImport::CopiedFromDart(_)));
    // The clone taken before the retry sees the imported data.
    assert!(sessions.lock().unwrap().session("sess_imported").is_some());
    assert!(env.paths.import_marker().exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn follow_app_theme_falls_back_to_antigravity_dark_for_the_terminal_colours() {
    use nexus_core::settings::TerminalThemeMode;
    use nexus_core::terminal::builtin_colors;
    let env = Env::new();
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.nexus_terminal_theme_mode = TerminalThemeMode::FollowAppTheme)
        .unwrap();
    let dark = builtin_colors(TerminalThemeMode::AntigravityDark).unwrap();
    assert_eq!(ws.terminal_colors(), dark);
    // The session opens with the same fallback.
    let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
    ws.close_session_and_flush(id).await;
}

/// Polls `future` on the calling thread with no tokio context at all, like a
/// foreign executor (gpui's) would.
fn block_on_foreign<F: std::future::Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = std::task::Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::park();
    }
}

#[test]
fn async_methods_work_from_a_non_tokio_executor() {
    let env = Env::new();
    // runtime: None, so the workspace owns its runtime, as in the app.
    let ws = Workspace::start(WorkspaceConfig {
        paths: env.paths.clone(),
        prompter: Arc::new(TrustAlways),
        runtime: None,
    });
    let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
    block_on_foreign(async {
        let _ = ws.read_text(id, TextScope::Screen).await;
        ws.change_log_file(id, env.dir.path().join("foreign.log")).await.unwrap();
        ws.stop_logging(id).await.unwrap();
        ws.save_text(env.dir.path().join("foreign-out"), "x".into()).await.unwrap();
        ws.close_all_and_flush_within(Duration::from_secs(1)).await;
    });
    assert!(ws.open_sessions().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn opening_the_seeded_local_session_runs_a_command() {
    let env = Env::new();
    let ws = env.start();
    let mut rx = ws.subscribe();
    let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
    let (mut connected, mut framed) = (false, false);
    let all = until(&mut rx, |e| {
        connected |= is_connected(e);
        framed |= matches!(e, WorkspaceEvent::FrameReady { .. });
        connected && framed
    })
    .await;
    let states: Vec<_> = all
        .iter()
        .filter_map(|e| match e {
            WorkspaceEvent::StateChanged { status, .. } => Some(status.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(states[0], ConnectionStatus::Connecting);
    assert!(matches!(states.last(), Some(ConnectionStatus::Connected { .. })));
    assert!(all.iter().any(|e| matches!(e, WorkspaceEvent::FrameReady { id: i } if *i == id)));

    // The shell only prints after the terminal's cursor-position reply
    // reaches it, which the workspace pumps.
    ws.send_bytes(&[id], b"echo ws-ok\r");
    wait_text(&ws, id, "ws-ok").await;
    let info = ws.open_sessions();
    assert_eq!(info.len(), 1);
    assert!(info[0].is_local);
    ws.close_session(id);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_ssh_profile_connects_through_the_workspace() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "box", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    wait_text(&ws, id, "READY").await;
    assert!(matches!(ws.status(id), Some(ConnectionStatus::Connected { .. })));
    let info = ws.open_sessions();
    assert_eq!(info[0].profile_id, profile.id);
    assert_eq!(info[0].label, "box");
    assert!(!info[0].is_local);
    assert_eq!(srv.logins(), vec!["root".to_string()]);
    // Typing reaches the server and its echo comes back.
    ws.send_bytes(&[id], b"hello-ssh");
    wait_text(&ws, id, "hello-ssh").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_profile_id_is_an_error() {
    let env = Env::new();
    let ws = env.start();
    let err = ws.open_session("nope", (80, 24)).unwrap_err();
    assert!(matches!(err, WorkspaceError::UnknownProfile(ref id) if id == "nope"));
    assert!(ws.open_sessions().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_circular_jump_chain_is_an_error_before_any_connection_starts() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut a = ssh_profile(&ws, "a", srv.port);
    let mut b = ssh_profile(&ws, "b", srv.port);
    a.jump_host_mode = JumpHostMode::ExistingSession;
    a.jump_session_id = Some(b.id.clone());
    b.jump_host_mode = JumpHostMode::ExistingSession;
    b.jump_session_id = Some(a.id.clone());
    {
        let sessions = ws.sessions();
        let mut m = sessions.lock().unwrap();
        m.update_session(a.clone()).unwrap();
        m.update_session(b).unwrap();
    }
    let mut rx = ws.subscribe();
    let err = ws.open_session(&a.id, (80, 24)).unwrap_err();
    assert!(matches!(err, WorkspaceError::Route(_)), "{err:?}");
    assert!(ws.open_sessions().is_empty());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rx.try_recv().is_err(), "no event may be emitted");
    assert!(srv.auth_attempts().is_empty());
    assert_eq!(srv.connections_ended(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_bytes_reaches_every_listed_session() {
    let env = Env::new();
    let srv1 = server().await;
    let srv2 = server().await;
    let srv3 = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let p1 = ssh_profile(&ws, "one", srv1.port);
    let p2 = ssh_profile(&ws, "two", srv2.port);
    let p3 = ssh_profile(&ws, "three", srv3.port);
    let a = open_connected(&ws, &mut rx, &p1).await;
    let b = open_connected(&ws, &mut rx, &p2).await;
    let c = open_connected(&ws, &mut rx, &p3).await;
    ws.send_bytes(&[a, b], b"broadcast-1");
    wait_text(&ws, a, "broadcast-1").await;
    wait_text(&ws, b, "broadcast-1").await;
    eventually("server 1 received", || srv1.received().ends_with(b"broadcast-1")).await;
    eventually("server 2 received", || srv2.received().ends_with(b"broadcast-1")).await;
    assert!(srv3.received().is_empty(), "the unlisted session must not receive it");
    let _ = c;
}

/// Records every chunk fed to the terminal (replaces the log tap).
fn capture(ws: &Workspace, id: SessionId) -> Arc<std::sync::Mutex<Vec<u8>>> {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    ws.terminal(id).unwrap().add_output_tap(move |b| sink.lock().unwrap().extend_from_slice(b));
    seen
}

fn count(haystack: &[u8], needle: &str) -> usize {
    String::from_utf8_lossy(haystack).matches(needle).count()
}


#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_ended_session_gets_a_hidden_cursor_and_no_stopped_block() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "drop", srv.port);
    let id = ws.open_session(&profile.id, (100, 30)).unwrap();
    let fed = capture(&ws, id);
    until(&mut rx, is_connected).await;
    ws.send_bytes(&[id], b"before-the-drop");
    wait_text(&ws, id, "before-the-drop").await;

    srv.close_channel().await;
    until(&mut rx, is_stopped).await;
    // The tab covers the terminal with its overlay: no block is written.
    // (The cursor-hide sequence is; the engine's frame keeps the cursor for
    // the view, which leaves it out under the overlay.)
    let text = ws.read_text(id, TextScope::ScreenAndScrollback).await.unwrap();
    assert!(!text.contains("Session stopped"), "{text}");
    assert_eq!(count(&fed.lock().unwrap(), "\x1b[?25l"), 0, "local text bypasses the taps");
    assert!(matches!(ws.status(id), Some(ConnectionStatus::Stopped { .. })));

    ws.restart_session(id).unwrap();
    until(&mut rx, is_connected).await;
    let text = wait_text(&ws, id, "[SYS] Restarting session to ").await;
    assert!(text.contains("before-the-drop"), "the buffer is kept");
    // The new connection works with the same terminal.
    ws.send_bytes(&[id], b"after-restart");
    wait_text(&ws, id, "after-restart").await;
}

/// The status bar shows where the tab is connected, not what its profile
/// says now.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tab_keeps_its_target_when_the_profile_is_edited_or_deleted() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "kept", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    let opened = ws.session_target(id).expect("a target");
    assert_eq!((opened.username.as_str(), opened.host.as_str(), opened.port), ("root", "127.0.0.1", srv.port));

    let mut edited = profile.clone();
    edited.host = "10.9.9.9".into();
    edited.username = "other".into();
    ws.sessions().lock().unwrap().update_session(edited).unwrap();
    assert_eq!(ws.session_target(id), Some(opened.clone()), "an edit does not move an open tab");

    ws.sessions().lock().unwrap().delete_session(&profile.id).unwrap();
    assert_eq!(ws.session_target(id), Some(opened), "a deleted profile leaves the tab its target");
}

/// Dart's tab connects again with what its connection was made with: a tab
/// restarts though its profile is gone (deleted, or another sessions
/// folder was opened).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_tab_restarts_though_its_profile_is_gone() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "gone", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    ws.sessions().lock().unwrap().delete_session(&profile.id).unwrap();
    assert_eq!(ws.started_host(id).as_deref(), Some("127.0.0.1"));
    srv.close_channel().await;
    until(&mut rx, is_stopped).await;

    ws.restart_session(id).unwrap();
    until(&mut rx, is_connected).await;
    wait_text(&ws, id, "[SYS] Restarting session to 127.0.0.1...").await;
    ws.send_bytes(&[id], b"after-restart");
    wait_text(&ws, id, "after-restart").await;
}

/// `Disconnect` in the sidebar: the connection ends, the tab stays (Stopped,
/// its end screen), and `Connect` starts it again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_disconnected_tab_stays_and_connects_again() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "box", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    ws.disconnect_session(id).unwrap();
    until(&mut rx, is_stopped).await;
    assert_eq!(ws.open_sessions().len(), 1, "the tab stays");
    ws.restart_session(id).unwrap();
    until(&mut rx, is_connected).await;
}

/// Dart's `_currentHost` stays on the fallback host after the session ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_fallback_host_stays_the_target_after_the_session_ends() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let mut p = SessionProfile::new("sess_fb".to_string(), "fb".to_string(), now());
    p.host = "127.0.0.2".into();
    p.fallback_host = Some("127.0.0.1".into());
    p.port = srv.port;
    p.username = "root".into();
    p.password = "pw".into();
    let profile = ws.sessions().lock().unwrap().create_session(p).unwrap();
    let id = open_connected(&ws, &mut rx, &profile).await;
    assert_eq!(ws.session_target(id).unwrap().host, "127.0.0.1");
    srv.close_channel().await;
    until(&mut rx, is_stopped).await;
    assert_eq!(ws.session_target(id).unwrap().host, "127.0.0.1", "still the host that was used");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_close_emits_closed_after_stopped() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.nexus_auto_close_tab_on_disconnect = true).unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "auto", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    srv.close_channel().await;
    let seen = until(&mut rx, |e| matches!(e, WorkspaceEvent::Closed { .. })).await;
    assert!(seen.iter().any(is_stopped), "Stopped comes before Closed: {seen:?}");
    assert_eq!(seen.last(), Some(&WorkspaceEvent::Closed { id }));
    assert!(ws.open_sessions().is_empty());
    assert!(ws.terminal(id).is_none());
}

fn today() -> String {
    now().format("%Y-%m-%d").to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn session_logging_writes_under_the_logs_folder_setting() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let logs = env.logs();
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = logs.to_string_lossy().into_owned())
        .unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "logged", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    let path = ws.log_path(id).expect("logging is on");
    let prefix = logs.join("nexus").join(today()).join("session_");
    assert!(path.starts_with(logs.join("nexus").join(today())), "{path:?}");
    assert!(
        path.to_string_lossy().starts_with(&*prefix.to_string_lossy()),
        "{path:?} should start with {prefix:?}"
    );
    ws.send_bytes(&[id], b"log-me-please");
    eventually("the log has the output", || {
        std::fs::read_to_string(&path).is_ok_and(|t| t.contains("READY") && t.contains("log-me-please"))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn logging_is_off_when_either_switch_is_off() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = env.logs().to_string_lossy().into_owned())
        .unwrap();
    let mut rx = ws.subscribe();
    let on = ssh_profile(&ws, "on", srv.port);
    let mut off = ssh_profile(&ws, "off", srv.port);
    off.enable_session_logging = false;
    ws.sessions().lock().unwrap().update_session(off.clone()).unwrap();

    // Profile switch off.
    let id = open_connected(&ws, &mut rx, &off).await;
    assert!(ws.log_path(id).is_none());

    // Global switch off.
    SettingsStore::update_blocking(&ws.settings(), |s| s.nexus_auto_session_logging = false).unwrap();
    let id2 = open_connected(&ws, &mut rx, &on).await;
    assert!(ws.log_path(id2).is_none());
    assert!(!env.logs().exists(), "no log folder may be created");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_whole_buffer_is_saved_to_the_picked_file() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = env.logs().to_string_lossy().into_owned())
        .unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "saved", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    let mut lines = String::new();
    for i in 0..100 {
        lines.push_str(&format!("scroll-line-{i}\r\n"));
    }
    ws.terminal(id).unwrap().feed(lines.into_bytes()).await;
    wait_text(&ws, id, "scroll-line-99").await;
    let text = ws.read_text(id, TextScope::ScreenAndScrollback).await.unwrap();
    let path = ws.save_text(env.logs().join("picked").join("out"), text).await.unwrap();
    assert_eq!(path, env.logs().join("picked").join("out.log"), "a name without an extension gets .log");
    let content = std::fs::read_to_string(&path).unwrap();
    assert!(content.contains("scroll-line-0"), "scrollback is included");
    assert!(content.contains("scroll-line-99"));

    assert!(ws.read_text(SessionId(9999), TextScope::ScreenAndScrollback).await.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn close_session_emits_closed_and_forgets_the_session() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let mut rx2 = ws.subscribe();
    let profile = ssh_profile(&ws, "closing", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    until(&mut rx2, is_connected).await;
    ws.close_session(id);
    until(&mut rx, |e| *e == WorkspaceEvent::Closed { id }).await;
    until(&mut rx2, |e| *e == WorkspaceEvent::Closed { id }).await;
    assert!(ws.open_sessions().is_empty());
    assert!(ws.terminal(id).is_none());
    assert!(ws.status(id).is_none());
    assert!(ws.log_path(id).is_none());
    assert!(ws.read_text(id, TextScope::Screen).await.is_none());
    assert!(matches!(ws.restart_session(id), Err(WorkspaceError::UnknownSession(_))));
    ws.send_bytes(&[id], b"ignored");
    ws.resize(id, 10, 10, 8, 16);
    // A second close is a no-op: no second Closed event.
    ws.close_session(id);
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(e) = rx.try_recv() {
        assert!(!matches!(e, WorkspaceEvent::Closed { .. }), "Closed emitted twice");
    }
    eventually("the server saw the connection end", || srv.connections_ended() == 1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scrollback_is_clamped_to_the_dart_bounds() {
    assert_eq!(nexus_core::workspace::clamp_scrollback(10), 500);
    assert_eq!(nexus_core::workspace::clamp_scrollback(1_000), 1_000);
    assert_eq!(nexus_core::workspace::clamp_scrollback(5_000_000), 200_000);

    // A profile asking for 10 lines still gets the 500-line minimum.
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let mut profile = ssh_profile(&ws, "tiny", srv.port);
    profile.scrollback_lines = 10;
    ws.sessions().lock().unwrap().update_session(profile.clone()).unwrap();
    let id = open_connected(&ws, &mut rx, &profile).await;
    let mut lines = String::new();
    for i in 0..300 {
        lines.push_str(&format!("clamp-row-{i}\r\n"));
    }
    ws.terminal(id).unwrap().feed(lines.into_bytes()).await;
    let text = wait_text(&ws, id, "clamp-row-299").await;
    assert!(text.contains("clamp-row-0\n") || text.contains("clamp-row-0\r"), "10 lines would have dropped this");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restarting_ignores_the_old_connections_final_status() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "restart", srv.port);
    let id = ws.open_session(&profile.id, (100, 30)).unwrap();
    until(&mut rx, is_connected).await;
    srv.close_channel().await;
    until(&mut rx, is_stopped).await;
    // Auto-close on now: a late status from the old connection must not
    // close the restarted session.
    SettingsStore::update_blocking(&ws.settings(), |s| s.nexus_auto_close_tab_on_disconnect = true).unwrap();
    ws.restart_session(id).unwrap();
    let seen = until(&mut rx, is_connected).await;
    assert!(!seen.iter().any(is_stopped), "old status leaked: {seen:?}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(ws.open_sessions().len(), 1, "the restarted session stays open");
    while let Ok(e) = rx.try_recv() {
        assert!(!matches!(e, WorkspaceEvent::Closed { .. }) && !is_stopped(&e), "{e:?}");
    }
    wait_text(&ws, id, "READY").await;
}

async fn logged_workspace(env: &Env, srv: &TestServer) -> (Workspace, UnboundedReceiver<WorkspaceEvent>, SessionId) {
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = env.logs().to_string_lossy().into_owned())
        .unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "flush", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    (ws, rx, id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_a_session_flushes_the_last_output_to_its_log() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let path = ws.log_path(id).unwrap();
    ws.terminal(id).unwrap().feed(b"last-bytes-before-close".to_vec()).await;
    ws.close_session_and_flush(id).await;
    assert!(std::fs::read_to_string(&path).unwrap().contains("last-bytes-before-close"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn auto_close_does_not_log_the_stopped_block() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| {
            s.nexus_auto_close_tab_on_disconnect = true;
            s.logs_folder = env.logs().to_string_lossy().into_owned();
        })
        .unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "autolog", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    let path = ws.log_path(id).unwrap();
    ws.terminal(id).unwrap().feed(b"kept-in-log".to_vec()).await;
    srv.close_channel().await;
    until(&mut rx, |e| matches!(e, WorkspaceEvent::Closed { .. })).await;
    // The log has the session's own output only.
    eventually("the log is flushed", || {
        std::fs::read_to_string(&path).is_ok_and(|t| t.contains("kept-in-log"))
    })
    .await;
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(!log.contains("Session stopped"), "{log}");
}

#[test]
fn an_owned_runtime_workspace_opens_a_session_and_flushes_logs_on_drop() {
    let env = Env::new();
    let ws = Workspace::start(WorkspaceConfig {
        paths: env.paths.clone(),
        prompter: Arc::new(TrustAlways),
        runtime: None,
    });
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = env.logs().to_string_lossy().into_owned())
        .unwrap();
    let handle = ws.runtime();
    let (srv, path) = handle.block_on(async {
        // The seeded local session: Connecting then Connected.
        let mut rx = ws.subscribe();
        let local = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let seen = until(&mut rx, is_connected).await;
        assert!(matches!(
            seen.first(),
            Some(WorkspaceEvent::StateChanged { status: ConnectionStatus::Connecting, .. })
        ));
        ws.close_session(local);

        let srv = server().await;
        let profile = ssh_profile(&ws, "owned", srv.port);
        let id = open_connected(&ws, &mut rx, &profile).await;
        ws.terminal(id).unwrap().feed(b"bytes-at-drop".to_vec()).await;
        (srv, ws.log_path(id).unwrap())
    });
    drop(ws);
    assert!(std::fs::read_to_string(&path).unwrap().contains("bytes-at-drop"));
    drop(srv);
}

fn local_logged(env: &Env, ws: &Workspace) {
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = env.logs().to_string_lossy().into_owned())
        .unwrap();
}

async fn open_local(ws: &Workspace, rx: &mut UnboundedReceiver<WorkspaceEvent>) -> SessionId {
    let id = ws.open_session("sess_local_default", (100, 30)).unwrap();
    until(rx, is_connected).await;
    id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_is_refused_while_connected() {
    let env = Env::new();
    let ws = env.start();
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    assert!(matches!(ws.restart_session(id), Err(WorkspaceError::NotStopped(i)) if i == id));
    ws.close_session_and_flush(id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_after_stop_writes_the_sys_line() {
    let env = Env::new();
    let ws = env.start();
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    ws.send_bytes(&[id], b"exit\r");
    until(&mut rx, is_stopped).await;
    ws.restart_session(id).unwrap();
    wait_text(&ws, id, "[SYS] Restarting session to ").await;
    ws.close_session_and_flush(id).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn local_screen_text_is_not_in_the_log() {
    let env = Env::new();
    let ws = env.start();
    local_logged(&env, &ws);
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    let path = ws.log_path(id).unwrap();
    ws.send_bytes(&[id], b"exit\r");
    until(&mut rx, is_stopped).await;
    ws.restart_session(id).unwrap();
    wait_text(&ws, id, "[SYS] Restarting session to ").await;
    ws.close_session_and_flush(id).await;
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(!log.contains("[SYS] Restarting session"), "{log}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_frame_ready_after_closed() {
    let env = Env::new();
    let ws = env.start();
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    let terminal = ws.terminal(id).unwrap();
    ws.close_session(id);
    until(&mut rx, |e| *e == WorkspaceEvent::Closed { id }).await;
    let end = tokio::time::Instant::now() + Duration::from_millis(200);
    while tokio::time::Instant::now() < end {
        terminal.feed_local(b"more\r\n".to_vec());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    if let Ok(e) = rx.try_recv() {
        panic!("event after Closed: {e:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn close_all_and_flush_closes_every_session() {
    let env = Env::new();
    let ws = env.start();
    local_logged(&env, &ws);
    let mut rx = ws.subscribe();
    let a = open_local(&ws, &mut rx).await;
    let b = open_local(&ws, &mut rx).await;
    let (pa, pb) = (ws.log_path(a).unwrap(), ws.log_path(b).unwrap());
    ws.terminal(a).unwrap().feed(b"tail-of-a".to_vec()).await;
    ws.terminal(b).unwrap().feed(b"tail-of-b".to_vec()).await;
    ws.close_all_and_flush().await;
    assert!(ws.open_sessions().is_empty());
    assert!(std::fs::read_to_string(&pa).unwrap().contains("tail-of-a"));
    assert!(std::fs::read_to_string(&pb).unwrap().contains("tail-of-b"));
}

async fn recv_until(rx: &mut UnboundedReceiver<String>, needle: &str) -> String {
    let mut got = String::new();
    let end = tokio::time::Instant::now() + Duration::from_secs(10);
    while !got.contains(needle) {
        let left = end.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(left, rx.recv()).await {
            Ok(Some(t)) => got.push_str(&t),
            _ => panic!("{needle:?} never arrived: {got:?}"),
        }
    }
    got
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_output_subscribers_both_see_output() {
    let env = Env::new();
    let ws = env.start();
    local_logged(&env, &ws);
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    let path = ws.log_path(id).unwrap();
    let mut a = ws.subscribe_output(id).unwrap();
    let mut b = ws.subscribe_output(id).unwrap();
    // The marker is split in the command so only the output contains it whole.
    ws.send_bytes(&[id], b"echo split-mark\"\"er-1\r");
    recv_until(&mut a, "split-marker-1").await;
    recv_until(&mut b, "split-marker-1").await;
    ws.close_session_and_flush(id).await;
    assert!(std::fs::read_to_string(&path).unwrap().contains("split-marker-1"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dropped_subscriber_is_removed() {
    let env = Env::new();
    let ws = env.start();
    local_logged(&env, &ws);
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    let path = ws.log_path(id).unwrap();
    let a = ws.subscribe_output(id).unwrap();
    let mut b = ws.subscribe_output(id).unwrap();
    drop(a);
    ws.send_bytes(&[id], b"echo after-drop-\"\"1\r");
    recv_until(&mut b, "after-drop-1").await;
    let terminal = ws.terminal(id).unwrap();
    // The log tap and b's tap remain; a's was removed on the first send.
    eventually("a's tap removed", || terminal.output_tap_count() == 2).await;
    ws.send_bytes(&[id], b"echo after-drop-\"\"2\r");
    recv_until(&mut b, "after-drop-2").await;
    ws.close_session_and_flush(id).await;
    assert!(std::fs::read_to_string(&path).unwrap().contains("after-drop-2"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_command_writes_a_cmd_line_to_the_log() {
    let env = Env::new();
    let ws = env.start();
    local_logged(&env, &ws);
    let mut rx = ws.subscribe();
    let id = open_local(&ws, &mut rx).await;
    let path = ws.log_path(id).unwrap();
    ws.send_command(&[id], "echo cmd-ran-\"\"ok");
    wait_text(&ws, id, "cmd-ran-ok").await;
    ws.close_session_and_flush(id).await;
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.contains("\r\n[CMD] echo cmd-ran-\"\"ok\r\n"), "{log:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_fresh_start_seeds_the_local_session_as_a_file() {
    let env = Env::new();
    let ws = env.start();
    let sessions = ws.sessions();
    let sessions = sessions.lock().unwrap();
    assert!(sessions.uses_folder());
    assert_eq!(sessions.storage_folder(), env.paths.default_sessions_dir());
    assert!(env.paths.default_sessions_dir().join("LOCAL.nxsh").is_file());
    assert!(!env.paths.legacy_sessions_file().exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_existing_rust_sessions_json_is_pending_migration_and_still_opens_sessions() {
    let env = Env::new();
    drop(SessionManager::load(env.paths.legacy_sessions_file()));
    let ws = env.start();
    {
        let sessions = ws.sessions();
        let sessions = sessions.lock().unwrap();
        assert!(!sessions.uses_folder());
        assert_eq!(sessions.pending_migration(), Some(1));
    }
    assert!(ws.open_session("sess_local_default", (80, 24)).is_ok());
    assert!(!env.paths.default_sessions_dir().exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_sessions_folder_setting_is_where_sessions_are_opened() {
    let env = Env::new();
    let shared = env.dir.path().join("shared");
    std::fs::create_dir_all(env.paths.settings_file().parent().unwrap()).unwrap();
    std::fs::write(env.paths.settings_file(), format!("sessions_folder: '{}'\n", shared.display())).unwrap();
    let ws = env.start();
    assert_eq!(ws.sessions().lock().unwrap().storage_folder(), shared);
    assert!(shared.join("LOCAL.nxsh").is_file());
}

// Changing, starting and stopping a session's log file: the port of
// `test/services/ssh_change_log_file_test.dart`.

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Output as the connection would deliver it, without waiting for the
/// terminal to take it in.
async fn output(ws: &Workspace, id: SessionId, text: &str) {
    ws.terminal(id).unwrap().feed(text.as_bytes().to_vec()).await;
}

async fn log_has(path: &Path, needle: &str) {
    eventually(&format!("{needle:?} in {path:?}"), || read(path).contains(needle)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn output_after_the_change_goes_only_to_the_new_file() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let old = ws.log_path(id).unwrap();
    let picked = env.dir.path().join("picked").join("picked.log");

    output(&ws, id, "before change\r\n").await;
    assert!(ws.change_log_file(id, picked.clone()).await.unwrap());
    assert_eq!(ws.log_path(id).as_deref(), Some(picked.as_path()));
    output(&ws, id, "after change\r\n").await;
    log_has(&picked, "after change").await;

    let old_text = read(&old);
    assert!(old_text.contains("before change"), "{old_text}");
    assert!(!old_text.contains("after change"), "{old_text}");
    assert!(old_text.ends_with(&format!(" log continues in {}\r\n", picked.display())), "{old_text}");
    let new_text = read(&picked);
    assert!(new_text.starts_with("[LOG] "), "{new_text}");
    assert!(new_text.contains(&format!(" log continued from {}\r\n", old.display())), "{new_text}");
    assert!(!new_text.contains("before change"), "{new_text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changing_the_log_file_appends_to_one_that_exists() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let existing = env.dir.path().join("existing.log");
    std::fs::write(&existing, "earlier content\r\n").unwrap();

    ws.change_log_file(id, existing.clone()).await.unwrap();
    output(&ws, id, "new output\r\n").await;
    log_has(&existing, "new output").await;
    assert!(read(&existing).starts_with("earlier content\r\n[LOG] "), "{}", read(&existing));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changing_to_the_current_file_is_a_no_op() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let current = ws.log_path(id).unwrap();

    assert!(!ws.change_log_file(id, current.clone()).await.unwrap());
    // Windows file names are not case sensitive.
    let shouted = PathBuf::from(current.to_string_lossy().to_uppercase());
    if cfg!(windows) {
        assert!(!ws.change_log_file(id, shouted).await.unwrap());
    }
    assert_eq!(ws.log_path(id).as_deref(), Some(current.as_path()));
    ws.close_session_and_flush(id).await;
    assert!(!read(&current).contains("[LOG] "), "{}", read(&current));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_file_that_cannot_be_opened_leaves_the_old_log_running() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let current = ws.log_path(id).unwrap();
    let file = env.dir.path().join("a-file");
    std::fs::write(&file, b"x").unwrap();

    // The parent is a file, and a folder sits where the file should be.
    assert!(ws.change_log_file(id, file.join("under.log")).await.is_err());
    assert!(ws.change_log_file(id, env.dir.path().to_path_buf()).await.is_err());

    assert_eq!(ws.log_path(id).as_deref(), Some(current.as_path()));
    output(&ws, id, "still logging\r\n").await;
    log_has(&current, "still logging").await;
    assert!(!read(&current).contains("log continues in"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_without_a_log_can_start_one() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.nexus_auto_session_logging = false).unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "quiet", srv.port);
    let id = open_connected(&ws, &mut rx, &profile).await;
    wait_text(&ws, id, "READY").await;
    assert!(ws.log_path(id).is_none());
    let fresh = env.dir.path().join("fresh.log");

    assert!(ws.change_log_file(id, fresh.clone()).await.unwrap());
    output(&ws, id, "captured\r\n").await;
    log_has(&fresh, "captured").await;
    let text = read(&fresh);
    assert!(text.starts_with("[LOG] ") && text.contains(" logging started\r\n"), "{text}");
    assert!(!text.contains("READY"), "output from before the log started: {text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_logging_closes_the_log_with_a_marker() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let path = ws.log_path(id).unwrap();

    output(&ws, id, "kept\r\n").await;
    assert_eq!(ws.stop_logging(id).await.unwrap(), Some(path.clone()));
    // The file is complete as soon as the call returns.
    let text = read(&path);
    assert!(text.contains("kept") && text.ends_with(" logging stopped\r\n"), "{text}");

    assert!(ws.log_path(id).is_none());
    output(&ws, id, "not kept\r\n").await;
    wait_text(&ws, id, "not kept").await;
    assert_eq!(ws.stop_logging(id).await.unwrap(), None);
    assert!(!read(&path).contains("not kept"));

    // Logging can start again afterwards.
    let again = env.dir.path().join("again.log");
    ws.change_log_file(id, again.clone()).await.unwrap();
    output(&ws, id, "back on\r\n").await;
    log_has(&again, "back on").await;
    assert!(read(&again).contains(" logging started\r\n"));
}

async fn drop_and_restart(ws: &Workspace, rx: &mut UnboundedReceiver<WorkspaceEvent>, srv: &TestServer, id: SessionId) {
    srv.close_channel().await;
    until(rx, is_stopped).await;
    ws.restart_session(id).unwrap();
    until(rx, is_connected).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn change_then_restart_keeps_the_file() {
    let env = Env::new();
    let srv = server().await;
    let (ws, mut rx, id) = logged_workspace(&env, &srv).await;
    let kept = env.dir.path().join("kept.log");
    ws.change_log_file(id, kept.clone()).await.unwrap();
    output(&ws, id, "first run\r\n").await;

    drop_and_restart(&ws, &mut rx, &srv, id).await;
    output(&ws, id, "second run\r\n").await;
    log_has(&kept, "second run").await;
    assert!(read(&kept).contains("first run"));
    assert_eq!(ws.log_path(id).as_deref(), Some(kept.as_path()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_then_restart_stays_unlogged() {
    let env = Env::new();
    let srv = server().await;
    let (ws, mut rx, id) = logged_workspace(&env, &srv).await;
    let path = ws.log_path(id).unwrap();
    ws.stop_logging(id).await.unwrap();

    drop_and_restart(&ws, &mut rx, &srv, id).await;
    assert!(ws.log_path(id).is_none());
    output(&ws, id, "after restart\r\n").await;
    wait_text(&ws, id, "after restart").await;
    ws.close_session_and_flush(id).await;
    assert!(!read(&path).contains("after restart"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_command_is_logged_to_the_file_in_use() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let old = ws.log_path(id).unwrap();
    let picked = env.dir.path().join("commands.log");
    ws.change_log_file(id, picked.clone()).await.unwrap();

    ws.send_command(&[id], "uptime");
    log_has(&picked, "[CMD] uptime").await;
    assert!(!read(&old).contains("[CMD]"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_log_calls_refuse_a_closed_session() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    ws.close_session_and_flush(id).await;
    let late = env.dir.path().join("late.log");

    assert!(matches!(ws.change_log_file(id, late.clone()).await, Err(WorkspaceError::UnknownSession(_))));
    assert!(matches!(ws.stop_logging(id).await, Err(WorkspaceError::UnknownSession(_))));
    assert!(!late.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_log_that_cannot_be_opened_at_start_is_reported_and_has_no_path() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    // The logs folder is a file, so no log folder can be made under it.
    let blocked = env.dir.path().join("blocked");
    std::fs::write(&blocked, b"x").unwrap();
    SettingsStore::update_blocking(&ws.settings(), |s| s.logs_folder = blocked.to_string_lossy().into_owned())
        .unwrap();
    let mut rx = ws.subscribe();
    let profile = ssh_profile(&ws, "nolog", srv.port);
    let id = ws.open_session(&profile.id, (100, 30)).unwrap();
    let seen = until(&mut rx, is_connected).await;
    assert!(seen.iter().any(|e| matches!(e, WorkspaceEvent::LogFailed { .. })), "{seen:?}");
    assert!(ws.log_path(id).is_none());
}

// Notices, saving text to a chosen file, and the bounded exit flush.

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_workspace_notice_is_on_screen_but_not_in_the_log_or_on_the_wire() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    wait_text(&ws, id, "READY").await;
    let path = ws.log_path(id).unwrap();
    let sent_before = srv.received();

    ws.write_notice(id, "\x1b[32m\u{2714} saved-somewhere\x1b[0m");
    ws.write_notice(SessionId(9999), "ignored");
    wait_text(&ws, id, "saved-somewhere").await;
    // Checked before closing: closing sends Ctrl+C and `exit`.
    assert_eq!(srv.received(), sent_before);
    ws.close_session_and_flush(id).await;
    assert!(!read(&path).contains("saved-somewhere"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_name_without_an_extension_gets_log() {
    let env = Env::new();
    let ws = env.start();
    let dir = env.dir.path().join("out").join("deeper");

    let written = ws.save_text(dir.join("capture"), "line one\r\nline two".into()).await.unwrap();
    assert_eq!(written, dir.join("capture.log"));
    assert_eq!(read(&written), "line one\r\nline two");
    // A dot in a folder name is not an extension.
    let dotted = env.dir.path().join("v1.2").join("capture");
    assert_eq!(ws.save_text(dotted.clone(), "x".into()).await.unwrap(), dotted.with_file_name("capture.log"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_name_with_an_extension_is_kept() {
    let env = Env::new();
    let ws = env.start();
    let path = env.dir.path().join("capture.txt");
    std::fs::write(&path, "old content that is longer").unwrap();

    assert_eq!(ws.save_text(path.clone(), "new".into()).await.unwrap(), path);
    assert_eq!(read(&path), "new");
    assert!(ws.save_text(env.dir.path().to_path_buf(), "x".into()).await.is_err(), "a folder is not a file");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_output_dialog_starts_in_todays_log_folder_when_there_is_one() {
    let env = Env::new();
    let ws = env.start();
    local_logged(&env, &ws);
    assert_eq!(ws.output_dialog_dir(), env.logs());
    let day = env.logs().join("nexus").join(today());
    std::fs::create_dir_all(&day).unwrap();
    assert_eq!(ws.output_dialog_dir(), day);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn send_command_returns_a_scrolled_back_terminal_to_the_bottom() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let term = ws.terminal(id).unwrap();
    for i in 0..80 {
        output(&ws, id, &format!("row{i}\r\n")).await;
    }
    wait_text(&ws, id, "row79").await;
    term.scroll(nexus_core::terminal::Scroll::Top);
    eventually("scrolled back", || !term.frame().at_bottom).await;

    ws.send_command(&[id], "uptime");
    eventually("back at the bottom", || term.frame().at_bottom).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_exit_flush_gives_up_after_its_limit() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    // A terminal that is stuck keeps its log from being finished.
    ws.terminal(id).unwrap().add_output_tap(|_| std::thread::sleep(Duration::from_secs(4)));
    ws.terminal(id).unwrap().feed(b"stuck".to_vec()).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    let started = std::time::Instant::now();
    ws.close_all_and_flush_within(Duration::from_millis(300)).await;
    assert!(started.elapsed() < Duration::from_millis(1500), "{:?}", started.elapsed());
    assert!(ws.open_sessions().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_bounded_exit_flush_writes_the_logs_when_there_is_time() {
    let env = Env::new();
    let srv = server().await;
    let (ws, _rx, id) = logged_workspace(&env, &srv).await;
    let path = ws.log_path(id).unwrap();
    output(&ws, id, "last-words").await;
    ws.close_all_and_flush_within(Duration::from_secs(5)).await;
    assert!(read(&path).contains("last-words"));
}

/// Every file under `dir` with its bytes, sorted.
fn bytes_tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out: Vec<(PathBuf, Vec<u8>)> =
        tree(dir).into_iter().map(|(path, _)| (path.clone(), std::fs::read(&path).unwrap())).collect();
    out.sort();
    out
}

fn set_sessions_folder(ws: &Workspace, folder: &Path) {
    let folder = folder.to_string_lossy().into_owned();
    SettingsStore::update_blocking(&ws.settings(), move |s| s.sessions_folder = folder.clone()).unwrap();
}

// Settings > Sessions folder (`settings.setSessionsFolder` then `openStorage`).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reopening_reads_the_folder_the_settings_now_name() {
    let env = Env::new();
    let ws = env.start();
    let shared = ws.sessions();
    let default_before = bytes_tree(&env.paths.default_sessions_dir());
    assert!(!default_before.is_empty(), "the start put the local profile in the default folder");

    let other = env.dir.path().join("team sessions");
    {
        let mut m = SessionManager::open_storage(other.clone(), env.dir.path().join("no-legacy.json"));
        m.create_session(SessionProfile::new("sess_team".into(), "Team".into(), now())).unwrap();
    }
    let other_before = bytes_tree(&other);

    set_sessions_folder(&ws, &other);
    // The setting alone changes nothing.
    assert!(shared.lock().unwrap().session("sess_team").is_none());

    ws.reopen_sessions();
    {
        // The manager handed out before the call is the one that changed.
        let m = shared.lock().unwrap();
        assert!(m.session("sess_team").is_some());
        assert_eq!(m.storage_folder(), other);
        assert!(m.load_error().is_none(), "{:?}", m.load_error());
    }
    assert!(Arc::ptr_eq(&shared, &ws.sessions()));
    // Nothing was moved, deleted or rewritten in either folder.
    assert_eq!(bytes_tree(&env.paths.default_sessions_dir()), default_before);
    assert_eq!(bytes_tree(&other), other_before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reopening_on_a_path_that_is_a_file_makes_the_list_read_only() {
    let env = Env::new();
    let ws = env.start();
    let file = env.dir.path().join("not-a-folder.txt");
    std::fs::write(&file, b"keep me").unwrap();
    let default_before = bytes_tree(&env.paths.default_sessions_dir());

    set_sessions_folder(&ws, &file);
    ws.reopen_sessions();

    let sessions = ws.sessions();
    let mut m = sessions.lock().unwrap();
    assert!(m.load_error().is_some(), "a file cannot be a sessions folder");
    assert!(m.create_session(SessionProfile::new("sess_x".into(), "X".into(), now())).is_err());
    drop(m);
    assert_eq!(std::fs::read(&file).unwrap(), b"keep me");
    assert_eq!(bytes_tree(&env.paths.default_sessions_dir()), default_before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reopening_back_to_the_default_folder_lists_its_sessions_again() {
    let env = Env::new();
    let ws = env.start();
    ws.sessions()
        .lock()
        .unwrap()
        .create_session(SessionProfile::new("sess_home".into(), "Home".into(), now()))
        .unwrap();
    let other = env.dir.path().join("empty");
    std::fs::create_dir_all(&other).unwrap();

    set_sessions_folder(&ws, &other);
    ws.reopen_sessions();
    assert!(ws.sessions().lock().unwrap().session("sess_home").is_none());

    set_sessions_folder(&ws, Path::new(""));
    ws.reopen_sessions();
    let sessions = ws.sessions();
    let m = sessions.lock().unwrap();
    assert!(m.session("sess_home").is_some());
    assert_eq!(m.storage_folder(), env.paths.default_sessions_dir());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reopening_while_the_first_import_is_failed_writes_no_seed() {
    let env = Env::new();
    let dart = env.paths.dart_data_root();
    std::fs::create_dir_all(dart.join("config")).unwrap();
    std::fs::write(dart.join("sessions.json"), b"{\"version\":1,\"folders\":[],\"sessions\":[]}").unwrap();
    // Unreadable as a file: the copy fails.
    std::fs::create_dir(dart.join("config").join("settings.yaml")).unwrap();
    let ws = env.start();
    assert!(matches!(ws.first_run_import(), FirstRunImport::Failed(_)), "{:?}", ws.first_run_import());

    ws.reopen_sessions();

    assert!(ws.sessions().lock().unwrap().session("sess_local_default").is_some());
    // Creating the data root would end the retry of the import.
    assert!(!env.paths.data_root().exists(), "reopening must leave no data root while the import is failed");
}

#[test]
fn the_documents_folder_is_the_one_given() {
    let paths = AppPaths::with_roots(Path::new(r"C:\h"), Path::new(r"D:\Docs"));
    assert_eq!(paths.documents(), Path::new(r"D:\Docs"));
}

// A reopening that is still reading a large folder when the folder is
// changed again must not put its sessions over those of the later one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_reopening_does_not_replace_a_later_one() {
    let env = Env::new();
    let ws = env.start();
    let big = env.dir.path().join("big");
    {
        let mut m = SessionManager::open_storage(big.clone(), env.dir.path().join("no-legacy.json"));
        for n in 0..100 {
            m.create_session(SessionProfile::new(format!("sess_{n}"), format!("S{n}"), now())).unwrap();
        }
    }
    let small = env.dir.path().join("small");
    std::fs::create_dir_all(&small).unwrap();

    for round in 0..3 {
        set_sessions_folder(&ws, &big);
        let slow = {
            let ws = ws.clone();
            std::thread::spawn(move || ws.reopen_sessions())
        };
        // Long enough for the slow one to have read the settings.
        std::thread::sleep(Duration::from_millis(5));
        set_sessions_folder(&ws, &small);
        ws.reopen_sessions();
        slow.join().unwrap();
        assert_eq!(ws.sessions().lock().unwrap().storage_folder(), small, "round {round}");
    }
}

// ---- the File Explorer's terminals ----

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_local_explorer_shell_starts_in_the_folder_and_is_not_an_open_session() {
    let env = Env::new();
    let ws = env.start();
    SettingsStore::update_blocking(&ws.settings(), |s| s.local_shell = "cmd.exe".into()).unwrap();
    let dir = env.dir.path().join("fe-cli-dir");
    std::fs::create_dir(&dir).unwrap();
    let mut rx = ws.subscribe();
    let id = ws
        .open_explorer_shell(&nexus_core::files::NodeTarget::Local, dir.to_str().unwrap(), (200, 24))
        .unwrap();
    until(&mut rx, is_connected).await;
    // Not a tab of the Nexus page, but its own list; the label is the folder.
    assert!(ws.open_sessions().is_empty());
    let shells = ws.explorer_shells();
    assert_eq!((shells.len(), shells[0].id, shells[0].label.as_str(), shells[0].is_local), (1, id, "fe-cli-dir", true));
    // `cd` with no argument prints the current folder of cmd.
    ws.send_bytes(&[id], b"cd\r");
    wait_text(&ws, id, "fe-cli-dir").await;
    // A shell that ends by itself takes its session with it.
    ws.send_bytes(&[id], b"exit\r");
    until(&mut rx, |e| matches!(e, WorkspaceEvent::Closed { .. })).await;
    assert!(ws.explorer_shells().is_empty());
    assert!(ws.terminal(id).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_explorer_shell_is_sent_cd_at_every_login() {
    let env = Env::new();
    let srv = server().await;
    let ws = env.start();
    let mut rx = ws.subscribe();
    let relay = support::Relay::to(srv.port).await;
    let node = ws.custom_node("127.0.0.1", Some(relay.port), "root", "pw");
    let folder = "/home/o'neil/my dir";
    let id = ws.open_explorer_shell(&node, folder, (100, 30)).unwrap();
    until(&mut rx, is_connected).await;
    assert!(ws.open_sessions().is_empty(), "not among the open sessions");
    assert_eq!(ws.explorer_shells()[0].label, "my dir");
    let line = "cd -- '/home/o'\\''neil/my dir'\r";
    let count = |srv: &TestServer| String::from_utf8_lossy(&srv.received()).matches(line).count();
    eventually("the cd", || count(&srv) == 1).await;
    // A lost connection keeps the session; a restart lands in the folder again.
    relay.cut();
    until(&mut rx, is_stopped).await;
    assert!(ws.terminal(id).is_some(), "a lost connection keeps the tab");
    relay.heal();
    ws.restart_session(id).unwrap();
    until(&mut rx, is_connected).await;
    eventually("the second cd", || count(&srv) == 2).await;
    assert_eq!(count(&srv), 2, "once per login");
    // Closing it closes the connection and forgets the session.
    ws.close_session(id);
    assert!(ws.explorer_shells().is_empty());
}

// Session groups (docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md §4).

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn groups_live_in_the_sessions_folder() {
    use nexus_core::groups::GroupOp;
    let env = Env::new();
    let ws = env.start();
    let ops = [GroupOp::Create { name: "kng1".into(), sessions: vec!["sess_local_default".into()] }];
    assert!(ws.apply_group_ops(&ops).is_ok());
    let folder = ws.sessions().lock().unwrap().storage_folder().to_path_buf();
    assert!(folder.join("groups.nxgroups").is_file());
    let groups = ws.groups();
    let groups = groups.lock().unwrap();
    assert_eq!(groups.folder(), folder.as_path());
    let names: Vec<&str> = groups.groups().iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["kng1"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn groups_are_off_while_sessions_are_in_the_old_file() {
    use nexus_core::groups::{GroupOp, GroupsError};
    let env = Env::new();
    let mut old = SessionManager::load(env.paths.legacy_sessions_file());
    old.create_session(SessionProfile::new("s1".into(), "web".into(), now())).unwrap();
    drop(old);
    let ws = env.start();
    assert!(!ws.sessions().lock().unwrap().uses_folder());
    let err = ws.apply_group_ops(&[GroupOp::Create { name: "a".into(), sessions: vec![] }]);
    assert_eq!(err, Err(GroupsError::Unavailable("Groups are available once sessions are kept as files.".into())));
    fn any_groups_file(dir: &Path) -> bool {
        std::fs::read_dir(dir).unwrap().flatten().any(|e| {
            let p = e.path();
            if p.is_dir() { any_groups_file(&p) } else { p.extension().is_some_and(|x| x == "nxgroups") }
        })
    }
    assert!(!any_groups_file(env.dir.path()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_synced_groups_file_is_not_read_while_sessions_are_in_the_old_file() {
    let env = Env::new();
    let mut old = SessionManager::load(env.paths.legacy_sessions_file());
    old.create_session(SessionProfile::new("s1".into(), "web".into(), now())).unwrap();
    drop(old);
    // Another PC already keeps its sessions as files and synced its groups.
    let folder = env.paths.default_sessions_dir();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("groups.nxgroups"),
        r#"{"format":"nxgroups","version":1,"groups":[{"id":"g","name":"web","sessions":["s1"]}]}"#,
    )
    .unwrap();
    let ws = env.start();
    assert!(!ws.sessions().lock().unwrap().uses_folder());
    let groups = ws.groups();
    let groups = groups.lock().unwrap();
    assert!(groups.groups().is_empty(), "groups are off in the old file's mode");
    assert_eq!(groups.broken(), None);
}
