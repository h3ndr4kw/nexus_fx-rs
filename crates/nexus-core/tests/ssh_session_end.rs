//! How an SSH session reports its end, and why a login failed. Port of
//! `test/services/ssh_session_end_e2e_test.dart`, against the in-process
//! server.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_core::connection::algorithms::build_algorithms;
use nexus_core::connection::end::{EndKind, SessionEnd};
use nexus_core::connection::ssh::{SshAuth, SshEndpoint, SshSpec, spawn_ssh};
use nexus_core::connection::{ConnectionHandle, ConnectionIo, ConnectionStatus};
use nexus_core::known_hosts::{HostKeyDecision, HostKeyPrompt, HostKeyVerifier, KnownHosts, Prompter};
use nexus_core::settings::TerminalThemeMode;
use nexus_core::terminal::actor::{TerminalConfig, TerminalHandle, spawn_terminal};
use nexus_core::terminal::{TextScope, builtin_colors};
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

struct Session {
    term: TerminalHandle,
    status: UnboundedReceiver<ConnectionStatus>,
    conn: ConnectionHandle,
    _home: tempfile::TempDir,
}

fn connect(port: u16, password: &str) -> Session {
    let home = tempfile::tempdir().unwrap();
    let hosts = Arc::new(std::sync::Mutex::new(KnownHosts::load(home.path().join("known_hosts.json"))));
    let verifier = Arc::new(HostKeyVerifier::new(hosts, Arc::new(TrustAlways)));
    let spec = SshSpec {
        target: SshEndpoint {
            host: "127.0.0.1".into(),
            fallback_host: None,
            port,
            username: "tester".into(),
            auth: SshAuth::Password(password.into()),
        },
        jump: None,
        algorithms: build_algorithms("", ""),
        home: home.path().to_path_buf(),
    };
    let (term, mut replies) = spawn_terminal(TerminalConfig {
        cols: 100,
        rows: 30,
        scrollback_lines: 2000,
        colors: builtin_colors(TerminalThemeMode::AntigravityDark).unwrap(),
    });
    let (tx, status) = tokio::sync::mpsc::unbounded_channel();
    let conn = spawn_ssh(
        spec,
        (100, 30),
        ConnectionIo { terminal: term.clone(), status: tx },
        verifier,
        None,
        &tokio::runtime::Handle::current(),
    );
    let pump = conn.clone();
    tokio::spawn(async move {
        while let Some(bytes) = replies.recv().await {
            pump.send(bytes);
        }
    });
    Session { term, status, conn, _home: home }
}

async fn next(s: &mut Session) -> ConnectionStatus {
    tokio::time::timeout(Duration::from_secs(15), s.status.recv())
        .await
        .expect("no status within 15 s")
        .expect("status channel closed")
}

async fn text(s: &Session) -> String {
    s.term.text(TextScope::ScreenAndScrollback).await
}

async fn wait_for(s: &Session, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !text(s).await.contains(needle) {
        assert!(Instant::now() < deadline, "{needle:?} never appeared:\n{}", text(s).await);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn open(server: &TestServer) -> Session {
    let mut s = connect(server.port, "secret");
    assert_eq!(next(&mut s).await, ConnectionStatus::Connecting);
    assert!(matches!(next(&mut s).await, ConnectionStatus::Connected { .. }));
    wait_for(&s, "READY").await;
    s
}

async fn ended(s: &mut Session) -> SessionEnd {
    match next(s).await {
        ConnectionStatus::Stopped { end } => end,
        other => panic!("expected Stopped, got {other:?}"),
    }
}

async fn server() -> TestServer {
    TestServer::start(ServerOptions::password("secret")).await
}

#[tokio::test]
async fn exit_reports_a_normal_exit() {
    let server = server().await;
    let mut s = open(&server).await;
    server.exit_shell(0).await;
    let end = ended(&mut s).await;
    assert_eq!(end.badge(), "Normal exit (0)");
    assert!(!text(&s).await.contains("Connection to 127.0.0.1"));
}

#[tokio::test]
async fn an_exit_status_ends_the_session_even_while_the_channel_stays_open() {
    let server = server().await;
    let mut s = open(&server).await;
    let started = Instant::now();
    server.exit_but_stay_open(0).await;
    let end = ended(&mut s).await;
    assert_eq!((end.badge().as_str(), end.title()), ("Normal exit (0)", "Session ended"));
    // The last output is let in first.
    assert!(started.elapsed() >= Duration::from_millis(450), "{:?}", started.elapsed());
}

#[tokio::test]
async fn an_exit_signal_is_reported_by_name() {
    let server = server().await;
    let mut s = open(&server).await;
    server.kill_shell().await;
    let end = ended(&mut s).await;
    assert_eq!((end.kind, end.badge().as_str()), (EndKind::Signaled, "SIGKILL"));
}

#[tokio::test]
async fn a_lost_connection_says_so_in_the_terminal() {
    let server = server().await;
    let relay = support::Relay::to(server.port).await;
    let mut s = connect(relay.port, "secret");
    assert_eq!(next(&mut s).await, ConnectionStatus::Connecting);
    assert!(matches!(next(&mut s).await, ConnectionStatus::Connected { .. }));
    wait_for(&s, "READY").await;
    relay.cut();
    let end = ended(&mut s).await;
    assert_eq!((end.kind, end.code), (EndKind::ConnectionLost, Some(255)));
    wait_for(&s, &format!("Connection to 127.0.0.1 port {}: {}", relay.port, end.reason)).await;
}

/// Dart writes the line with `writeLocal`: it is the app's own text, so it
/// is on the screen and not in the session log (the log sees what the
/// output taps see).
#[tokio::test]
async fn the_lost_connection_line_is_not_logged() {
    let server = server().await;
    let relay = support::Relay::to(server.port).await;
    let mut s = connect(relay.port, "secret");
    assert_eq!(next(&mut s).await, ConnectionStatus::Connecting);
    assert!(matches!(next(&mut s).await, ConnectionStatus::Connected { .. }));
    wait_for(&s, "READY").await;
    let logged = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink = logged.clone();
    s.term.add_output_tap(move |bytes| sink.lock().unwrap().extend_from_slice(bytes));
    relay.cut();
    ended(&mut s).await;
    wait_for(&s, &format!("Connection to 127.0.0.1 port {}", relay.port)).await;
    let logged = String::from_utf8_lossy(&logged.lock().unwrap()).into_owned();
    assert!(!logged.contains("Connection to 127.0.0.1"), "the line reached the log: {logged:?}");
}

#[tokio::test]
async fn closing_the_session_prints_no_lost_connection_line() {
    let server = server().await;
    let mut s = open(&server).await;
    s.conn.close();
    ended(&mut s).await;
    assert!(!text(&s).await.contains("Connection to 127.0.0.1"));
}

#[tokio::test]
async fn a_wrong_password_records_why_the_login_failed() {
    let server = server().await;
    let mut s = connect(server.port, "wrong");
    assert_eq!(next(&mut s).await, ConnectionStatus::Connecting);
    let ConnectionStatus::Failed { message } = next(&mut s).await else {
        panic!("expected Failed");
    };
    assert!(message.to_lowercase().contains("authentication"), "{message}");
    // The red line on screen, without its mark.
    assert!(message.starts_with("Direct connection to 127.0.0.1 failed:"), "{message}");
}
