//! Jump host, fallback hosts, resize debounce and close against in-process
//! servers on 127.0.0.1 (127.0.0.2 is a loopback address nothing listens on).

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nexus_core::connection::algorithms::build_algorithms;
use nexus_core::connection::ssh::{RESIZE_DEBOUNCE, SshAuth, SshEndpoint, SshSpec, spawn_ssh};
use nexus_core::connection::{ConnectionHandle, ConnectionIo, ConnectionStatus};
use nexus_core::known_hosts::{
    HostKeyDecision, HostKeyPrompt, HostKeyVerifier, KnownHosts, Prompter,
};
use nexus_core::settings::TerminalThemeMode;
use nexus_core::terminal::actor::{TerminalConfig, TerminalHandle, spawn_terminal};
use nexus_core::terminal::{TextScope, builtin_colors};
use support::{HOST_KEY_2, ServerOptions, TestServer};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;

struct Scripted {
    decision: HostKeyDecision,
    prompts: Mutex<Vec<HostKeyPrompt>>,
}

impl Scripted {
    fn new(decision: HostKeyDecision) -> Arc<Scripted> {
        Arc::new(Scripted { decision, prompts: Mutex::new(Vec::new()) })
    }
    fn prompts(&self) -> Vec<HostKeyPrompt> {
        self.prompts.lock().unwrap().clone()
    }
}

impl Prompter for Scripted {
    fn host_key(&self, prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        self.prompts.lock().unwrap().push(prompt);
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(self.decision);
        rx
    }
}

/// Trusts the one fingerprint it was given and rejects every other key.
struct Picky {
    trusted: String,
    prompts: Mutex<Vec<HostKeyPrompt>>,
}

impl Prompter for Picky {
    fn host_key(&self, prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        let (tx, rx) = oneshot::channel();
        let _ = tx.send(if prompt.fingerprint == self.trusted {
            HostKeyDecision::TrustAlways
        } else {
            HostKeyDecision::Reject
        });
        self.prompts.lock().unwrap().push(prompt);
        rx
    }
}

struct Env {
    dir: tempfile::TempDir,
    known: Arc<Mutex<KnownHosts>>,
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let known = Arc::new(Mutex::new(KnownHosts::load(dir.path().join("known_hosts.json"))));
        Env { dir, known }
    }
    fn verifier(&self, prompter: Arc<dyn Prompter>) -> Arc<HostKeyVerifier> {
        Arc::new(HostKeyVerifier::new(self.known.clone(), prompter))
    }
    fn home(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }
}

struct Session {
    term: TerminalHandle,
    status: UnboundedReceiver<ConnectionStatus>,
    conn: ConnectionHandle,
}

fn endpoint(host: &str, port: u16, user: &str, pw: &str) -> SshEndpoint {
    SshEndpoint {
        host: host.into(),
        port,
        fallback_host: None,
        username: user.into(),
        auth: SshAuth::Password(pw.into()),
    }
}

fn spec(target: SshEndpoint, jump: Option<SshEndpoint>, home: &Path) -> SshSpec {
    SshSpec { target, jump, algorithms: build_algorithms("", ""), home: home.to_path_buf() }
}

fn start(spec: SshSpec, verifier: Arc<HostKeyVerifier>) -> Session {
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
    Session { term, status, conn }
}

async fn next_status(s: &mut Session) -> ConnectionStatus {
    tokio::time::timeout(Duration::from_secs(15), s.status.recv())
        .await
        .expect("no status within 15 s")
        .expect("status channel closed")
}

async fn outcome(s: &mut Session) -> ConnectionStatus {
    assert_eq!(next_status(s).await, ConnectionStatus::Connecting);
    next_status(s).await
}

async fn wait_for_text(s: &Session, needle: &str) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let text = s.term.text(TextScope::ScreenAndScrollback).await;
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

fn trust_always() -> Arc<Scripted> {
    Scripted::new(HostKeyDecision::TrustAlways)
}

fn via(host: &str) -> ConnectionStatus {
    ConnectionStatus::Connected { used_fallback: false, via: Some(host.into()) }
}

async fn jump_and_target() -> (TestServer, TestServer) {
    let jump = TestServer::start(ServerOptions::password("jpw")).await;
    let target =
        TestServer::start(ServerOptions { host_key: HOST_KEY_2, ..ServerOptions::password("tpw") })
            .await;
    (jump, target)
}

fn closed_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
}

#[tokio::test]
async fn connects_through_a_jump_host() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let prompter = trust_always();
    let mut s = start(
        spec(
            endpoint("127.0.0.1", target.port, "alice", "tpw"),
            Some(endpoint("127.0.0.1", jump.port, "jumper", "jpw")),
            &env.home(),
        ),
        env.verifier(prompter.clone()),
    );
    assert_eq!(outcome(&mut s).await, via("127.0.0.1"));
    wait_for_text(&s, "READY").await;
    assert_eq!(jump.forwards(), [format!("127.0.0.1:{}", target.port)]);
    assert_eq!(jump.logins(), ["jumper"]);
    assert_eq!(target.logins(), ["alice"]);
    // Both host keys were asked about (before any login); the target's
    // question names the jump host.
    let prompts = prompter.prompts();
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert_eq!((prompts[0].port, prompts[0].via.clone()), (jump.port, None));
    assert_eq!(
        (prompts[1].port, prompts[1].via.clone()),
        (target.port, Some("127.0.0.1".to_string()))
    );
    assert_eq!(prompts[0].fingerprint, jump.fingerprint);
    assert_eq!(prompts[1].fingerprint, target.fingerprint);
    s.conn.close();
}

#[tokio::test]
async fn the_jump_host_logs_in_with_its_own_credentials_and_defaults_to_root() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let mut s = start(
        spec(
            endpoint("127.0.0.1", target.port, "alice", "tpw"),
            Some(endpoint("127.0.0.1", jump.port, "  ", "jpw")),
            &env.home(),
        ),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, via("127.0.0.1"));
    assert_eq!(jump.logins(), ["root"]);
    assert_eq!(jump.auth_attempts(), ["password:root"]);
    assert_eq!(target.auth_attempts(), ["password:alice"]);
    s.conn.close();
}

#[tokio::test]
async fn a_wrong_jump_password_fails_naming_the_jump_host() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let mut s = start(
        spec(
            endpoint("127.0.0.1", target.port, "alice", "tpw"),
            Some(endpoint("127.0.0.1", jump.port, "jumper", "nope")),
            &env.home(),
        ),
        env.verifier(trust_always()),
    );
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => {
            assert!(
                message.starts_with("Jump host 127.0.0.1 failed:"),
                "{message}"
            );
            assert!(message.contains("Authentication"), "{message}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(jump.auth_attempts().iter().any(|a| a == "password:jumper"), "{:?}", jump.auth_attempts());
    assert!(jump.forwards().is_empty());
    assert!(target.auth_attempts().is_empty());
}

#[tokio::test]
async fn the_jump_hop_uses_default_algorithms_not_the_targets() {
    use russh::kex;
    let jump = TestServer::start(ServerOptions {
        kex: Some(vec![kex::CURVE25519]),
        ..ServerOptions::password("jpw")
    })
    .await;
    let target = TestServer::start(ServerOptions {
        host_key: HOST_KEY_2,
        kex: Some(vec![kex::DH_G14_SHA256]),
        ..ServerOptions::password("tpw")
    })
    .await;
    let env = Env::new();
    let mut sp = spec(
        endpoint("127.0.0.1", target.port, "alice", "tpw"),
        Some(endpoint("127.0.0.1", jump.port, "jumper", "jpw")),
        &env.home(),
    );
    sp.algorithms = build_algorithms("", "KexAlgorithms=diffie-hellman-group14-sha256");
    let mut s = start(sp, env.verifier(trust_always()));
    assert_eq!(outcome(&mut s).await, via("127.0.0.1"));
    wait_for_text(&s, "READY").await;
    s.conn.close();
}

#[tokio::test]
async fn a_target_credential_refusal_does_not_log_in_again_through_another_jump() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let mut jep = endpoint("127.0.0.1", jump.port, "jumper", "jpw");
    jep.fallback_host = Some("localhost".into());
    let mut tep = endpoint("127.0.0.1", target.port, "alice", "wrong");
    tep.fallback_host = Some("localhost".into());
    let mut s = start(spec(tep, Some(jep), &env.home()), env.verifier(trust_always()));
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => {
            assert!(message.contains("Authentication"), "{message}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    let attempts = |srv: &TestServer| {
        srv.auth_attempts().iter().filter(|a| a.starts_with("password:")).count()
    };
    assert_eq!(attempts(&target), 2, "primary and fallback target, once each");
    assert_eq!(jump.logins().len(), 1, "the second jump host was never contacted");
}

#[tokio::test]
async fn a_large_write_through_a_small_window_jump_comes_back_whole() {
    let jump = TestServer::start(ServerOptions {
        window_size: Some(4096),
        packet_size: Some(1024),
        ..ServerOptions::password("jpw")
    })
    .await;
    let target =
        TestServer::start(ServerOptions { host_key: HOST_KEY_2, ..ServerOptions::password("tpw") })
            .await;
    let env = Env::new();
    let mut s = start(
        spec(
            endpoint("127.0.0.1", target.port, "alice", "tpw"),
            Some(endpoint("127.0.0.1", jump.port, "jumper", "jpw")),
            &env.home(),
        ),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, via("127.0.0.1"));
    wait_for_text(&s, "READY").await;
    let payload = 512 * 1024;
    let mut bytes = vec![b'a'; payload];
    bytes.extend_from_slice(b"
ENDMARK");
    s.conn.send(bytes);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while target.received().len() < payload + 8 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "stalled: target received {} of {}",
            target.received().len(),
            payload + 8
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    wait_for_text(&s, "ENDMARK").await;
    s.conn.close();
}

#[tokio::test]
async fn after_stopped_the_jump_connection_is_closed_too() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let mut s = start(
        spec(
            endpoint("127.0.0.1", target.port, "alice", "tpw"),
            Some(endpoint("127.0.0.1", jump.port, "jumper", "jpw")),
            &env.home(),
        ),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, via("127.0.0.1"));
    s.conn.close();
    assert!(matches!(next_status(&mut s).await, ConnectionStatus::Stopped { .. }));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while jump.connections_ended() == 0 || target.connections_ended() == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "jump ended {}, target ended {}",
            jump.connections_ended(),
            target.connections_ended()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_rejected_host_key_on_either_hop_does_not_fall_back_or_log_in() {
    let (jump, target) = jump_and_target().await;

    // Jump key rejected: no fallback jump host, no credential anywhere.
    let env = Env::new();
    let mut jep = endpoint("127.0.0.1", jump.port, "jumper", "jpw");
    jep.fallback_host = Some("localhost".into());
    let prompter = Scripted::new(HostKeyDecision::Reject);
    let mut s = start(
        spec(endpoint("127.0.0.1", target.port, "alice", "tpw"), Some(jep), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    assert_eq!(prompter.prompts().len(), 1);
    assert!(jump.auth_attempts().is_empty());
    assert!(target.auth_attempts().is_empty());

    // Jump key trusted, target key rejected: the jump logged in, the target
    // never saw a credential, and its fallback host was not tried.
    let env = Env::new();
    let mut tgt = endpoint("127.0.0.1", target.port, "alice", "tpw");
    tgt.fallback_host = Some("localhost".into());
    let picky = Arc::new(Picky { trusted: jump.fingerprint.clone(), prompts: Mutex::default() });
    let mut s = start(
        spec(tgt, Some(endpoint("127.0.0.1", jump.port, "jumper", "jpw")), &env.home()),
        env.verifier(picky.clone()),
    );
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    assert_eq!(picky.prompts.lock().unwrap().len(), 2);
    assert_eq!(jump.logins(), ["jumper"]);
    assert!(target.auth_attempts().is_empty());
}

#[tokio::test]
async fn a_dead_primary_target_falls_back_to_the_fallback_host() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut ep = endpoint("127.0.0.2", server.port, "alice", "pw");
    ep.fallback_host = Some("127.0.0.1".into());
    let mut s = start(spec(ep, None, &env.home()), env.verifier(trust_always()));
    assert_eq!(
        outcome(&mut s).await,
        ConnectionStatus::Connected { used_fallback: true, via: None }
    );
    wait_for_text(&s, "Switching to fallback target 127.0.0.1").await;
    s.conn.close();
}

#[tokio::test]
async fn a_dead_primary_target_behind_a_jump_falls_back_through_the_same_jump() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let mut ep = endpoint("127.0.0.2", target.port, "alice", "tpw");
    ep.fallback_host = Some("127.0.0.1".into());
    let mut s = start(
        spec(ep, Some(endpoint("127.0.0.1", jump.port, "jumper", "jpw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(
        outcome(&mut s).await,
        ConnectionStatus::Connected { used_fallback: true, via: Some("127.0.0.1".into()) }
    );
    assert_eq!(jump.logins(), ["jumper"], "one dedicated jump connection");
    s.conn.close();
}

#[tokio::test]
async fn a_dead_primary_jump_host_falls_back_to_the_jump_fallback_host() {
    let (jump, target) = jump_and_target().await;
    let env = Env::new();
    let mut jep = endpoint("127.0.0.2", jump.port, "jumper", "jpw");
    jep.fallback_host = Some("127.0.0.1".into());
    let mut s = start(
        spec(endpoint("127.0.0.1", target.port, "alice", "tpw"), Some(jep), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(
        outcome(&mut s).await,
        ConnectionStatus::Connected { used_fallback: true, via: Some("127.0.0.1".into()) }
    );
    wait_for_text(&s, "READY").await;
    s.conn.close();
}

#[tokio::test]
async fn both_hosts_dead_reports_failed_naming_the_last_error() {
    let env = Env::new();
    let port = closed_port();
    let mut ep = endpoint("127.0.0.2", port, "alice", "pw");
    ep.fallback_host = Some("localhost".into());
    let mut s = start(spec(ep, None, &env.home()), env.verifier(trust_always()));
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => {
            // Every red line of the attempt, one per line (Dart `connectFailure`).
            let lines: Vec<&str> = message.lines().collect();
            assert_eq!(lines.len(), 2, "{message}");
            assert!(lines[0].starts_with("Direct connection to 127.0.0.2 failed:"), "{message}");
            assert!(lines[1].starts_with("Direct connection to localhost failed:"), "{message}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[tokio::test]
async fn closing_while_the_jump_is_pending_cancels() {
    let env = Env::new();
    // A listener that accepts and never speaks keeps the jump handshake open.
    let silent = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = silent.local_addr().unwrap().port();
    let _keep = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((sock, _)) = silent.accept().await {
            held.push(sock);
        }
    });
    let mut s = start(
        spec(
            endpoint("127.0.0.1", 1, "alice", "pw"),
            Some(endpoint("127.0.0.1", port, "jumper", "pw")),
            &env.home(),
        ),
        env.verifier(trust_always()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    tokio::time::sleep(Duration::from_millis(200)).await;
    s.conn.close();
    assert_eq!(
        next_status(&mut s).await,
        ConnectionStatus::Failed { message: "Connection cancelled".into() }
    );
}

fn resize_changes(server: &TestServer) -> Vec<(u32, u32)> {
    server.window_changes.lock().unwrap().clone()
}

#[tokio::test]
async fn resizes_are_debounced_and_duplicates_dropped() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", "pw"), None, &env.home()),
        env.verifier(trust_always()),
    );
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Connected { .. }));
    s.conn.resize(100, 30); // the size the PTY was opened with
    s.conn.resize(110, 30);
    s.conn.resize(120, 40);
    tokio::time::sleep(RESIZE_DEBOUNCE / 2).await;
    assert!(resize_changes(&server).is_empty(), "sent before the debounce elapsed");
    tokio::time::sleep(RESIZE_DEBOUNCE + Duration::from_millis(400)).await;
    assert_eq!(resize_changes(&server), [(120, 40)]);
    s.conn.resize(120, 40);
    tokio::time::sleep(RESIZE_DEBOUNCE + Duration::from_millis(400)).await;
    assert_eq!(resize_changes(&server), [(120, 40)]);
    s.conn.close();
}

#[tokio::test]
async fn a_resize_between_reading_the_pty_size_and_connected_is_sent_afterwards() {
    let server = TestServer::start(ServerOptions {
        pty_delay: Some(Duration::from_millis(600)),
        ..ServerOptions::password("pw")
    })
    .await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", "pw"), None, &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    eventually("the PTY request", || !server.pty_requests.lock().unwrap().is_empty()).await;
    s.conn.resize(120, 40);
    assert!(matches!(next_status(&mut s).await, ConnectionStatus::Connected { .. }));
    assert_eq!(*server.pty_requests.lock().unwrap(), [("xterm-256color".to_string(), 100, 30)]);
    tokio::time::sleep(RESIZE_DEBOUNCE + Duration::from_millis(500)).await;
    assert_eq!(resize_changes(&server), [(120, 40)]);
    s.conn.close();
}

#[tokio::test]
async fn close_sends_ctrl_c_and_exit_then_disconnects() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", "pw"), None, &env.home()),
        env.verifier(trust_always()),
    );
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Connected { .. }));
    s.conn.close();
    assert!(matches!(next_status(&mut s).await, ConnectionStatus::Stopped { .. }));
    eventually("the channel closing", || server.channel_closed()).await;
    let received = server.received();
    let text = String::from_utf8_lossy(&received).into_owned();
    assert!(received.starts_with(b"\x03"), "{text:?}");
    assert!(
        text.lines().any(|l| l.trim_matches(|c| c == '\x03' || c == '\r') == "exit"),
        "{text:?}"
    );
}
