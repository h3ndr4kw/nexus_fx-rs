//! Direct SSH connections against an in-process server on 127.0.0.1.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nexus_core::connection::algorithms::build_algorithms;
use nexus_core::connection::ssh::{SshAuth, SshEndpoint, SshSpec, spawn_ssh};
use nexus_core::connection::{ConnectionHandle, ConnectionIo, ConnectionStatus};
use nexus_core::known_hosts::{
    HostKeyDecision, HostKeyPrompt, HostKeyStatus, HostKeyVerifier, KnownHosts, Prompter,
};
use nexus_core::settings::TerminalThemeMode;
use nexus_core::terminal::actor::{TerminalConfig, TerminalHandle, spawn_terminal};
use nexus_core::terminal::{TextScope, builtin_colors};
use support::{CLIENT_KEY, HOST_KEY_2, ServerOptions, TestServer, private_key};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot;

/// Answers every host-key question the same way and remembers the questions.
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

/// Remembers the questions and answers them only when told to.
struct Holding {
    prompts: Mutex<Vec<HostKeyPrompt>>,
    waiting: Mutex<Vec<oneshot::Sender<HostKeyDecision>>>,
    cancelled: Mutex<Vec<u64>>,
}

impl Holding {
    fn new() -> Arc<Holding> {
        Arc::new(Holding {
            prompts: Mutex::new(Vec::new()),
            waiting: Mutex::new(Vec::new()),
            cancelled: Mutex::new(Vec::new()),
        })
    }
    fn asked(&self) -> usize {
        self.prompts.lock().unwrap().len()
    }
    fn release(&self, decision: HostKeyDecision) {
        for tx in self.waiting.lock().unwrap().drain(..) {
            let _ = tx.send(decision);
        }
    }
}

impl Prompter for Holding {
    fn host_key(&self, prompt: HostKeyPrompt) -> oneshot::Receiver<HostKeyDecision> {
        self.prompts.lock().unwrap().push(prompt);
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().unwrap().push(tx);
        rx
    }
    fn cancel(&self, request: u64) {
        self.cancelled.lock().unwrap().push(request);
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

fn endpoint(host: &str, port: u16, user: &str, auth: SshAuth) -> SshEndpoint {
    SshEndpoint {
        host: host.into(),
        port,
        fallback_host: None,
        username: user.into(),
        auth,
    }
}

fn spec(target: SshEndpoint, home: &Path) -> SshSpec {
    SshSpec {
        target,
        jump: None,
        algorithms: build_algorithms("", ""),
        home: home.to_path_buf(),
    }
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

/// Statuses up to and including the first one that is not `Connecting`.
async fn outcome(s: &mut Session) -> ConnectionStatus {
    assert_eq!(next_status(s).await, ConnectionStatus::Connecting);
    next_status(s).await
}

/// The status channel closes without another status (the task ended).
async fn assert_ended(s: &mut Session, after: &str) {
    match tokio::time::timeout(Duration::from_secs(5), s.status.recv()).await {
        Ok(None) => {}
        Ok(Some(extra)) => panic!("unexpected status after {after}: {extra:?}"),
        Err(_) => panic!("the connection task did not end after {after}"),
    }
}

fn connected() -> ConnectionStatus {
    ConnectionStatus::Connected { used_fallback: false, via: None }
}

async fn wait_for_text(s: &Session, needle: &str) -> String {
    wait_for_text_within(s, needle, 15).await
}

async fn wait_for_text_within(s: &Session, needle: &str, secs: u64) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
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

fn password(pw: &str) -> SshAuth {
    SshAuth::Password(pw.into())
}

fn trust_always() -> Arc<Scripted> {
    Scripted::new(HostKeyDecision::TrustAlways)
}

#[tokio::test]
async fn password_login_reaches_the_shell() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let v = env.verifier(trust_always());
    let mut s = start(spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()), v);
    assert_eq!(outcome(&mut s).await, connected());
    wait_for_text(&s, "READY").await;
    s.conn.send(b"ping\r".to_vec());
    wait_for_text(&s, "ping").await;
    assert_eq!(*server.pty_requests.lock().unwrap(), [("xterm-256color".to_string(), 100, 30)]);
    assert_eq!(server.logins(), ["alice"]);
    s.conn.close();
}

#[tokio::test]
async fn an_empty_username_logs_in_as_root() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let v = env.verifier(trust_always());
    let mut s = start(spec(endpoint("127.0.0.1", server.port, "", password("pw")), &env.home()), v);
    assert_eq!(outcome(&mut s).await, connected());
    assert_eq!(server.logins(), ["root"]);
    s.conn.close();
}

/// The reason goes to the card over the screen (`Failed`), not onto the
/// screen as well (owner, 2026-12-22).
#[tokio::test]
async fn a_failed_login_leaves_its_error_off_the_screen() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let v = env.verifier(trust_always());
    let mut s = start(spec(endpoint("127.0.0.1", server.port, "alice", password("nope")), &env.home()), v);
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    assert_ended(&mut s, "Failed").await;
    let text = s.term.text(TextScope::ScreenAndScrollback).await;
    assert!(!text.contains('\u{2716}') && !text.to_lowercase().contains("authentication"), "{text}");
}

#[tokio::test]
async fn a_wrong_password_reports_failed_with_a_readable_message() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let v = env.verifier(trust_always());
    let mut s = start(spec(endpoint("127.0.0.1", server.port, "alice", password("nope")), &env.home()), v);
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => {
            assert!(message.to_lowercase().contains("authentication"), "{message}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_ended(&mut s, "Failed").await;
}

fn write_client_key(env: &Env) -> String {
    let path = env.home().join("id_test");
    std::fs::write(&path, CLIENT_KEY).unwrap();
    path.to_string_lossy().into_owned()
}

fn key_auth(path: &str, password: &str) -> SshAuth {
    SshAuth::Key { path: path.into(), passphrase: None, password: password.into() }
}

#[tokio::test]
async fn key_login_works_and_falls_back_to_the_password_when_one_is_set() {
    let env = Env::new();
    let path = write_client_key(&env);
    let client_pub = private_key(CLIENT_KEY).public_key().clone();

    // The key is accepted.
    let server = TestServer::start(ServerOptions {
        public_key: Some(client_pub),
        ..ServerOptions::password("pw")
    })
    .await;
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", key_auth(&path, "")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    assert_eq!(server.auth_attempts(), ["publickey:alice"]);
    s.conn.close();

    // The key is rejected, the password is set and accepted.
    let other_pub = private_key(HOST_KEY_2).public_key().clone();
    let server = TestServer::start(ServerOptions {
        public_key: Some(other_pub),
        ..ServerOptions::password("pw")
    })
    .await;
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", key_auth(&path, "pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    assert_eq!(server.auth_attempts(), ["publickey:alice", "password:alice"]);
    s.conn.close();

    // The key is rejected and there is no password: nothing else is tried.
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "bob", key_auth(&path, "")), &env.home()),
        env.verifier(trust_always()),
    );
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    assert!(
        !server.auth_attempts().iter().any(|a| a == "password:bob" || a.starts_with("keyboard-interactive:bob")),
        "{:?}",
        server.auth_attempts()
    );
}

#[tokio::test]
async fn a_key_file_that_cannot_be_loaded_fails_before_connecting() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let missing = env.home().join("no_such_key").to_string_lossy().into_owned();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", key_auth(&missing, "pw")), &env.home()),
        env.verifier(trust_always()),
    );
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => {
            assert!(message.starts_with("Private key file not found:"), "{message}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(server.auth_attempts().is_empty());
}

#[tokio::test]
async fn keyboard_interactive_answers_every_prompt_with_the_password() {
    let server = TestServer::start(ServerOptions {
        keyboard_interactive: Some(("pw".into(), 2)),
        ..Default::default()
    })
    .await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    assert_eq!(*server.recorded.kbd_answers.lock().unwrap(), [vec!["pw".to_string(), "pw".to_string()]]);
    s.conn.close();
}

#[tokio::test]
async fn an_unknown_host_key_is_checked_before_any_credential_is_sent() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let prompter = Holding::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    eventually("the host-key question", || prompter.asked() == 1).await;
    // The question is open: no credential may have been sent yet.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(server.auth_attempts().is_empty(), "{:?}", server.auth_attempts());
    prompter.release(HostKeyDecision::Reject);
    match next_status(&mut s).await {
        ConnectionStatus::Failed { message } => {
            assert!(message.to_lowercase().contains("host key"), "{message}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(server.auth_attempts().is_empty(), "{:?}", server.auth_attempts());
}

#[tokio::test]
async fn trust_always_saves_the_key_with_the_sha256_fingerprint() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let prompter = trust_always();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    let prompts = prompter.prompts();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].status, HostKeyStatus::Unknown);
    assert_eq!(prompts[0].fingerprint, server.fingerprint);
    assert!(server.fingerprint.starts_with("SHA256:"));
    assert_eq!(
        env.known.lock().unwrap().check("127.0.0.1", server.port, "ssh-ed25519", &server.fingerprint),
        HostKeyStatus::Trusted
    );
    s.conn.close();
}

#[tokio::test]
async fn a_changed_host_key_prompts_with_the_previous_fingerprint() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let old = "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    KnownHosts::trust_shared(&env.known, "127.0.0.1", server.port, "ssh-ed25519", old, false).unwrap();
    let prompter = Scripted::new(HostKeyDecision::Reject);
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    let prompts = prompter.prompts();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].status, HostKeyStatus::Changed);
    assert_eq!(prompts[0].previous_fingerprint.as_deref(), Some(old));
    assert_eq!(prompts[0].fingerprint, server.fingerprint);
}

#[tokio::test]
async fn a_refused_port_fails_within_the_timeout() {
    let port = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    let started = std::time::Instant::now();
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => assert!(message.contains("127.0.0.1"), "{message}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(12));
}

#[tokio::test]
async fn the_fallback_host_is_tried_when_the_primary_is_unreachable() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut target = endpoint("127.0.0.2", server.port, "alice", password("pw"));
    target.fallback_host = Some("127.0.0.1".into());
    let mut s = start(spec(target, &env.home()), env.verifier(trust_always()));
    assert_eq!(
        outcome(&mut s).await,
        ConnectionStatus::Connected { used_fallback: true, via: None }
    );
    wait_for_text(&s, "Switching to fallback target 127.0.0.1").await;
    s.conn.close();
}

#[tokio::test]
async fn refusing_a_host_key_does_not_try_the_fallback_host() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let prompter = Scripted::new(HostKeyDecision::Reject);
    let mut target = endpoint("127.0.0.1", server.port, "alice", password("pw"));
    target.fallback_host = Some("localhost".into());
    let mut s = start(spec(target, &env.home()), env.verifier(prompter.clone()));
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    assert_eq!(prompter.prompts().len(), 1, "the fallback must not ask again");
    assert!(server.auth_attempts().is_empty());
}

#[tokio::test]
async fn the_server_closing_reports_stopped_not_failed() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    wait_for_text(&s, "READY").await;
    server.close_channel().await;
    assert!(matches!(next_status(&mut s).await, ConnectionStatus::Stopped { .. }));
    assert_ended(&mut s, "Stopped").await;
}

#[tokio::test]
async fn stopped_message_has_the_exit_status() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    wait_for_text(&s, "READY").await;
    server.exit_shell(3).await;
    match next_status(&mut s).await {
        ConnectionStatus::Stopped { end } => {
            assert_eq!(end.badge(), "Exit status (3)");
        }
        other => panic!("expected Stopped, got {other:?}"),
    }
}

#[tokio::test]
async fn close_ends_the_connection() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    s.conn.close();
    assert!(matches!(next_status(&mut s).await, ConnectionStatus::Stopped { .. }));
    assert_ended(&mut s, "Stopped").await;
    eventually("the server seeing the channel close", || server.channel_closed()).await;
}

#[tokio::test]
async fn resize_sends_a_window_change() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    s.conn.resize(120, 40);
    eventually("a window change", || !server.window_changes.lock().unwrap().is_empty()).await;
    assert_eq!(*server.window_changes.lock().unwrap(), [(120, 40)]);
    s.conn.close();
}

#[tokio::test]
async fn a_restricted_kex_that_the_server_lacks_fails_cleanly() {
    let server = TestServer::start(ServerOptions {
        kex: Some(vec![russh::kex::DH_G14_SHA256]),
        ..ServerOptions::password("pw")
    })
    .await;
    let env = Env::new();
    let mut sp = spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home());
    sp.algorithms = build_algorithms("", "KexAlgorithms=curve25519-sha256");
    let mut s = start(sp, env.verifier(trust_always()));
    assert!(matches!(outcome(&mut s).await, ConnectionStatus::Failed { .. }));
    assert!(server.auth_attempts().is_empty());
}

/// Lines of text ending in a marker, `bytes` long in all.
fn paste_of(bytes: usize, marker: &str) -> Vec<u8> {
    let line = format!("{}\r\n", "x".repeat(78));
    let tail = format!("{marker}\r\n");
    let mut out = Vec::with_capacity(bytes);
    while out.len() + line.len() + tail.len() <= bytes {
        out.extend_from_slice(line.as_bytes());
    }
    out.extend_from_slice(tail.as_bytes());
    out
}

async fn paste_and_check(chunks: Vec<Vec<u8>>, marker: &str) {
    let total: usize = chunks.iter().map(Vec::len).sum();
    let server = TestServer::start(ServerOptions {
        window_size: Some(64 * 1024),
        packet_size: Some(1024),
        ..ServerOptions::password("pw")
    })
    .await;
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(outcome(&mut s).await, connected());
    for chunk in chunks {
        s.conn.send(chunk);
    }
    // The server receives everything, and its echo reaches the terminal.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while server.recorded.received.lock().unwrap().len() < total {
        assert!(tokio::time::Instant::now() < deadline, "the paste never arrived: {} of {total}", server.recorded.received.lock().unwrap().len());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    wait_for_text_within(&s, marker, 30).await;
    s.conn.close();
}

#[tokio::test]
async fn a_one_mebibyte_paste_into_an_echoing_shell_completes() {
    paste_and_check(vec![paste_of(1 << 20, "END-OF-ONE-PASTE")], "END-OF-ONE-PASTE").await;
}

#[tokio::test]
async fn several_large_pastes_into_an_echoing_shell_complete() {
    let mut chunks: Vec<Vec<u8>> = (0..7).map(|_| paste_of(128 * 1024, "mid")).collect();
    chunks.push(paste_of(128 * 1024, "END-OF-MANY-PASTES"));
    paste_and_check(chunks, "END-OF-MANY-PASTES").await;
}

#[tokio::test]
async fn close_while_the_host_key_question_is_open_cancels_the_connection() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let prompter = Holding::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    eventually("the host-key question", || prompter.asked() == 1).await;
    s.conn.close();
    match next_status(&mut s).await {
        ConnectionStatus::Failed { message } => assert_eq!(message, "Connection cancelled"),
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_ended(&mut s, "Failed").await;
    // Answering late changes nothing.
    prompter.release(HostKeyDecision::TrustAlways);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(server.auth_attempts().is_empty(), "{:?}", server.auth_attempts());
}

#[tokio::test]
async fn closing_during_the_host_key_prompt_ends_the_attempt() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let prompter = Holding::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    eventually("the host-key question", || prompter.asked() == 1).await;
    s.conn.close();
    match tokio::time::timeout(Duration::from_secs(2), s.status.recv()).await {
        Ok(Some(ConnectionStatus::Failed { .. })) => {}
        other => panic!("expected Failed within 2 s, got {other:?}"),
    }
    let request = prompter.prompts.lock().unwrap()[0].request;
    eventually("the prompt cancelled", || *prompter.cancelled.lock().unwrap() == vec![request]).await;
    // A late "Trust always" saves nothing.
    prompter.release(HostKeyDecision::TrustAlways);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!env.home().join("known_hosts.json").exists());
}

#[tokio::test]
async fn close_while_a_server_never_sends_its_banner_ends_the_connection() {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let _accepting = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    tokio::time::sleep(Duration::from_millis(200)).await;
    s.conn.close();
    let status = tokio::time::timeout(Duration::from_secs(2), s.status.recv())
        .await
        .expect("the connection did not end within 2 s of close");
    assert!(
        matches!(status, Some(ConnectionStatus::Failed { ref message }) if message == "Connection cancelled"),
        "{status:?}"
    );
}

#[tokio::test]
async fn a_port_that_never_sends_a_banner_fails() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    // Accepts (the OS does it) and never says a word; keep it open.
    let env = Env::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", port, "alice", password("pw")), &env.home()),
        env.verifier(trust_always()),
    );
    let started = std::time::Instant::now();
    match outcome(&mut s).await {
        ConnectionStatus::Failed { message } => {
            assert!(message.contains("timed out"), "{message}")
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    let took = started.elapsed();
    assert!(
        took >= Duration::from_secs(10) && took < Duration::from_secs(13),
        "failed after {took:?}"
    );
    drop(listener);
}

#[tokio::test]
async fn an_open_prompt_does_not_trip_the_banner_timeout() {
    let server = TestServer::start(ServerOptions::password("pw")).await;
    let env = Env::new();
    let prompter = Holding::new();
    let mut s = start(
        spec(endpoint("127.0.0.1", server.port, "alice", password("pw")), &env.home()),
        env.verifier(prompter.clone()),
    );
    assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
    eventually("the host-key question", || prompter.asked() == 1).await;
    tokio::time::sleep(Duration::from_secs(12)).await;
    assert!(s.status.try_recv().is_err(), "the attempt ended while the question was open");
    prompter.release(HostKeyDecision::TrustOnce);
    assert_eq!(next_status(&mut s).await, connected());
    s.conn.close();
}
