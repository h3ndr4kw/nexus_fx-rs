//! A direct SSH shell, as in the Dart `_connectDirect`: key (if any), then
//! password, then keyboard-interactive answered with the password, with the
//! host key checked against `known_hosts` before any credential is sent.
//!
//! With a jump host, one dedicated SSH connection to the jump host carries a
//! direct-tcpip channel to the target, and the target's SSH session runs over
//! that channel. Both hops check their host key before any credential.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use regex::Regex;
use russh::client::{self, DisconnectReason, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{Channel, ChannelMsg, Disconnect};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;

use super::algorithms::{AlgorithmPrefs, build_algorithms, to_russh};
use super::end::SessionEnd;
use super::keys::load_private_key;
use super::{ConnCommand, ConnectionHandle, ConnectionIo, ConnectionStatus};
use crate::known_hosts::HostKeyVerifier;
use crate::sessions::manager::ResolvedRoute;
use crate::sessions::model::AuthMethod;

pub const TCP_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the SSH handshake may take to reach host-key verification after
/// the TCP connection is up. The clock stands still while a host-key question
/// is open, since that wait is the user's.
pub const BANNER_TIMEOUT: Duration = Duration::from_secs(10);
pub const KEEPALIVE: Duration = Duration::from_secs(15);
/// Delay before a local resize is forwarded to the remote PTY (Dart `ptyResizeDebounce`).
pub const RESIZE_DEBOUNCE: Duration = Duration::from_millis(800);
pub const TERM: &str = "xterm-256color";
/// Dart's default when a session has no user name.
const DEFAULT_USER: &str = "root";
/// Sent before closing a connected session (Dart `\x03\rexit\r\n`).
const CLOSE_COURTESY: &[u8] = b"\x03\rexit\r\n";
/// Keyboard-interactive rounds before giving up.
const MAX_KBD_ROUNDS: usize = 8;

#[derive(Clone, PartialEq, Eq)]
pub enum SshAuth {
    Password(String),
    /// Key first; `password` (when not empty) is tried if the key is refused.
    Key { path: String, passphrase: Option<String>, password: String },
}

impl std::fmt::Debug for SshAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SshAuth::Password(p) => f.debug_tuple("Password").field(&crate::redact::Secret(p)).finish(),
            SshAuth::Key { path, passphrase, password } => f
                .debug_struct("Key")
                .field("path", path)
                .field("passphrase", &crate::redact::SecretOpt(passphrase))
                .field("password", &crate::redact::Secret(password))
                .finish(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshEndpoint {
    pub host: String,
    pub port: u16,
    pub fallback_host: Option<String>,
    pub username: String,
    pub auth: SshAuth,
}

#[derive(Clone, Debug)]
pub struct SshSpec {
    pub target: SshEndpoint,
    pub jump: Option<SshEndpoint>,
    pub algorithms: AlgorithmPrefs,
    pub home: PathBuf,
}

fn username_or_root(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() { DEFAULT_USER.to_string() } else { name.to_string() }
}

impl SshSpec {
    pub fn from_route(route: &ResolvedRoute, home: &Path) -> SshSpec {
        let t = &route.target;
        let key_path = t.private_key_path.as_deref().map(str::trim).filter(|p| !p.is_empty());
        let auth = match (&t.auth_method, key_path) {
            (AuthMethod::PrivateKey, Some(path)) => SshAuth::Key {
                path: path.to_string(),
                passphrase: t.private_key_passphrase.clone(),
                password: t.password.clone(),
            },
            _ => SshAuth::Password(t.password.clone()),
        };
        let target = SshEndpoint {
            host: t.host.clone(),
            port: t.port,
            fallback_host: t.fallback_host.clone(),
            username: username_or_root(&t.username),
            auth,
        };
        let jump = route.has_jump_host().then(|| {
            let password = route.jump_password.clone().unwrap_or_default();
            let auth = match &route.jump_private_key {
                Some(k) => SshAuth::Key {
                    path: k.path.clone(),
                    passphrase: k.passphrase.clone(),
                    password,
                },
                None => SshAuth::Password(password),
            };
            SshEndpoint {
                host: route.jump_host.clone().unwrap_or_default(),
                port: route.jump_port,
                fallback_host: route.jump_fallback_host.clone(),
                username: username_or_root(route.jump_username.as_deref().unwrap_or("")),
                auth,
            }
        });
        SshSpec {
            target,
            jump,
            algorithms: build_algorithms(&t.ssh_macs, &t.custom_ssh_options),
            home: home.to_path_buf(),
        }
    }
}

/// Starts connecting in the background and returns at once. Reports
/// `Connecting`, then `Connected` or `Failed`, and `Stopped` when a connected
/// session ends.
pub fn spawn_ssh(
    spec: SshSpec,
    size: (u16, u16),
    io: ConnectionIo,
    verifier: Arc<HostKeyVerifier>,
    session: Option<u64>,
    runtime: &tokio::runtime::Handle,
) -> ConnectionHandle {
    let (handle, commands) = ConnectionHandle::channel();
    let _ = io.status.send(ConnectionStatus::Connecting);
    let check = HostCheck { verifier, session, cancel: handle.cancel_signal(), reply_limit: None };
    runtime.spawn(run(spec, size, io, check, commands));
    handle
}

/// Why one attempt against one host did not give a shell.
enum AttemptError {
    /// The user refused the host key: a deliberate no, so no fallback.
    HostKeyRejected(String),
    Failed(String),
    /// The server was reached, its key accepted, and the login did not work.
    /// Trying the same account on another jump host would only repeat the
    /// refusal (and risk a lockout), so this stops the jump loop.
    AuthRefused(String),
}

/// What every hop needs to ask about a host key: the verifier, the tab the
/// question is for, and the connection's cancel signal (set by `close`).
#[derive(Clone)]
struct HostCheck {
    verifier: Arc<HostKeyVerifier>,
    session: Option<u64>,
    cancel: watch::Receiver<bool>,
    /// How long the server may take to answer a login, and a jump host to
    /// open its tunnel. A tab waits as long as it takes: the user can close
    /// it. The File Explorer cannot leave a wait it shares, so it sets one.
    reply_limit: Option<Duration>,
}

/// Waits for `future`, no longer than `limit` when there is one.
async fn within<T>(limit: Option<Duration>, future: impl std::future::Future<Output = T>) -> Option<T> {
    match limit {
        Some(limit) => tokio::time::timeout(limit, future).await.ok(),
        None => Some(future.await),
    }
}

struct ClientHandler {
    check: HostCheck,
    host: String,
    port: u16,
    via: Option<String>,
    rejected: Arc<AtomicBool>,
    /// True while a host-key question is open (pauses the banner clock).
    prompting: watch::Sender<bool>,
    /// Set when the transport goes away, with its error when it had one.
    closed: watch::Sender<Option<Option<String>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = server_public_key.public_key();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let check = &self.check;
        self.prompting.send_replace(true);
        let allowed = check
            .verifier
            .verify(
                &self.host,
                self.port,
                key.algorithm().as_str(),
                &fingerprint,
                self.via.clone(),
                check.session,
                check.cancel.clone(),
            )
            .await;
        self.prompting.send_replace(false);
        if !allowed {
            self.rejected.store(true, Ordering::SeqCst);
        }
        Ok(allowed)
    }

    async fn disconnected(&mut self, reason: DisconnectReason<Self::Error>) -> Result<(), Self::Error> {
        match reason {
            DisconnectReason::ReceivedDisconnect(_) => {
                self.closed.send_replace(Some(None));
                Ok(())
            }
            DisconnectReason::Error(e) => {
                self.closed.send_replace(Some(Some(e.to_string())));
                Err(e)
            }
        }
    }
}

async fn fail(io: &ConnectionIo, message: String) {
    let _ = io.status.send(ConnectionStatus::Failed { message });
}

/// A red line as Dart's `connectFailure` keeps it: without its mark, and
/// `SSHAuthFailError(All methods failed)` reduced to the reason.
fn readable(line: &str) -> String {
    static WRAPPED: OnceLock<Regex> = OnceLock::new();
    let wrapped = WRAPPED.get_or_init(|| Regex::new(r"SSH\w*Error\((.*)\)").expect("valid regex"));
    let line = line.replace('✖', "");
    wrapped.replace_all(line.trim(), "$1").into_owned()
}

/// Shows a failure in red and remembers it for the `Failed` message.
async fn red(io: Option<&ConnectionIo>, errors: &mut Vec<String>, text: &str) {
    say(io, 31, text).await;
    let line = readable(text);
    if !line.is_empty() {
        errors.push(line);
    }
}

/// Progress on screen, as Dart's `_log`: cyan and green lines (the key and
/// tunnel notices) are informational and are not shown.
///
/// A connection without a terminal (the File Explorer's) has no screen.
async fn say(io: Option<&ConnectionIo>, colour: u8, text: &str) {
    let Some(io) = io else { return };
    if matches!(colour, 32 | 36) {
        return;
    }
    io.terminal.feed(format!("\x1b[{colour}m{text}\x1b[0m\r\n").into_bytes()).await;
}

/// The key pair for key auth, loaded (and decrypted) before anything is sent.
///
/// An encrypted key's key derivation is slow on purpose, so it runs on a
/// blocking thread, not on the runtime.
async fn load_key(auth: &SshAuth, home: &Path) -> Result<Option<Arc<PrivateKey>>, String> {
    match auth {
        SshAuth::Password(_) => Ok(None),
        SshAuth::Key { path, passphrase, .. } => {
            let (path, passphrase, home) = (path.clone(), passphrase.clone(), home.to_path_buf());
            tokio::task::spawn_blocking(move || {
                load_private_key(&path, passphrase.as_deref(), &home)
                    .map(|k| Some(Arc::new(k)))
                    .map_err(|e| e.0)
            })
            .await
            .map_err(|e| format!("key loading failed: {e}"))?
        }
    }
}

fn candidate_hosts(ep: &SshEndpoint) -> Vec<String> {
    let mut hosts = vec![ep.host.trim().to_string()];
    if let Some(fb) = ep.fallback_host.as_deref().map(str::trim)
        && !fb.is_empty()
        && fb != hosts[0]
    {
        hosts.push(fb.to_string());
    }
    hosts
}

/// Shown when the user closes the connection before it was established.
const CANCELLED: &str = "Connection cancelled";

type SharedSize = Arc<std::sync::Mutex<(u16, u16)>>;

async fn run(
    spec: SshSpec,
    size: (u16, u16),
    io: ConnectionIo,
    check: HostCheck,
    mut commands: UnboundedReceiver<ConnCommand>,
) {
    let key = match load_key(&spec.target.auth, &spec.home).await {
        Ok(k) => k,
        Err(message) => return fail(&io, message).await,
    };
    let jump_key = match &spec.jump {
        Some(j) => match load_key(&j.auth, &spec.home).await {
            Ok(k) => k,
            Err(message) => return fail(&io, format!("Jump host: {message}")).await,
        },
        None => None,
    };
    let (config, jump_config) = client_configs(&spec);

    // While connecting, Close (or every handle dropped) cancels the attempt,
    // the latest Resize is what the PTY request will use, and Send is dropped
    // because there is nothing to send to yet.
    let size: SharedSize = Arc::new(std::sync::Mutex::new(size));
    let keys = Keys { target: key.as_ref(), jump: jump_key.as_ref() };
    let configs = Configs { target: &config, jump: &jump_config };
    let cancel = check.cancel.clone();
    let port = spec.target.port;
    let shell = |handle: Handle<ClientHandler>, transport: TransportEnd, host: String| {
        let size = size.clone();
        async move { open_shell(handle, transport, &host, port, &size).await.map(Box::new) }
    };
    let connect = connect_any(&spec, configs, keys, &check, Some(&io), &shell);
    tokio::pin!(connect);
    let outcome = loop {
        tokio::select! {
            outcome = &mut connect => match outcome {
                // Close cancelled the host-key question, which ended the
                // attempt before the Close command was read.
                Outcome::Failed(_) if *cancel.borrow() => {
                    break Outcome::Failed(CANCELLED.to_string())
                }
                outcome => break outcome,
            },
            command = commands.recv() => match command {
                Some(ConnCommand::Resize(cols, rows)) => {
                    *size.lock().unwrap_or_else(|e| e.into_inner()) = (cols, rows);
                }
                Some(ConnCommand::Send(_)) | Some(ConnCommand::Exited(_)) => {}
                Some(ConnCommand::Close) | None => break Outcome::Failed(CANCELLED.to_string()),
            },
        }
    };
    match outcome {
        Outcome::Connected { mut session, jump, relay, used_fallback, via } => {
            session.jump = jump;
            session.relay = relay;
            let _ = io.status.send(ConnectionStatus::Connected { used_fallback, via });
            // A resize that arrived after the PTY size was read is still owed.
            let latest = *size.lock().unwrap_or_else(|e| e.into_inner());
            session_loop(*session, latest, &io, &mut commands).await;
        }
        Outcome::Failed(message) if message.is_empty() => {
            fail(&io, format!("Could not connect to {}.", spec.target.host)).await
        }
        Outcome::Failed(message) => fail(&io, message).await,
    }
}

/// `T` is what the caller made of the authenticated connection: a shell
/// for a tab, the bare connection for the File Explorer.
enum Outcome<T> {
    Connected {
        session: T,
        /// The jump connection carrying the session, when there is one.
        jump: Option<Handle<ClientHandler>>,
        /// The tasks relaying the tunnel.
        relay: Option<RelayGuard>,
        used_fallback: bool,
        via: Option<String>,
    },
    Failed(String),
}

/// The target's configuration and the jump hop's.
fn client_configs(spec: &SshSpec) -> (Arc<client::Config>, Arc<client::Config>) {
    let config = Arc::new(client::Config {
        preferred: to_russh(&spec.algorithms),
        keepalive_interval: Some(KEEPALIVE),
        nodelay: true,
        ..Default::default()
    });
    // The jump hop always uses the default algorithms (Dart builds it with
    // `buildAlgorithms()` and no arguments): the target's restrictions are
    // for the target only.
    let jump_config = Arc::new(client::Config {
        preferred: to_russh(&build_algorithms("", "")),
        keepalive_interval: Some(KEEPALIVE),
        nodelay: true,
        ..Default::default()
    });
    (config, jump_config)
}

#[derive(Clone, Copy)]
struct Configs<'a> {
    target: &'a Arc<client::Config>,
    jump: &'a Arc<client::Config>,
}

#[derive(Clone, Copy)]
struct Keys<'a> {
    target: Option<&'a Arc<PrivateKey>>,
    jump: Option<&'a Arc<PrivateKey>>,
}

/// Tries the primary host, then the fallback. Dropping this future abandons
/// the attempt, including a pending host-key question or handshake.
///
/// `finish` is given each host that let us in (its connection, the signal
/// of that connection's end, its name) and makes of it what the caller is
/// after. When it fails the next host is tried, as for a failed login.
async fn connect_any<T, F, Fut>(
    spec: &SshSpec,
    configs: Configs<'_>,
    keys: Keys<'_>,
    check: &HostCheck,
    io: Option<&ConnectionIo>,
    finish: &F,
) -> Outcome<T>
where
    F: Fn(Handle<ClientHandler>, TransportEnd, String) -> Fut + Sync,
    Fut: std::future::Future<Output = Result<T, AttemptError>> + Send,
    T: Send,
{
    match &spec.jump {
        None => connect_direct(spec, configs.target, keys.target, check, io, finish).await,
        Some(jump) => connect_via_jump(spec, jump, configs, keys, check, io, finish).await,
    }
}

async fn connect_direct<T, F, Fut>(
    spec: &SshSpec,
    config: &Arc<client::Config>,
    key: Option<&Arc<PrivateKey>>,
    check: &HostCheck,
    io: Option<&ConnectionIo>,
    finish: &F,
) -> Outcome<T>
where
    F: Fn(Handle<ClientHandler>, TransportEnd, String) -> Fut + Sync,
    Fut: std::future::Future<Output = Result<T, AttemptError>> + Send,
    T: Send,
{
    let hosts = candidate_hosts(&spec.target);
    let mut errors: Vec<String> = Vec::new();
    for (i, host) in hosts.iter().enumerate() {
        if i > 0 {
            say(io, 33, &format!("⏳ Switching to fallback target {host}...")).await;
        }
        let attempt = async {
            let stream = tcp_connect(host, spec.target.port).await?;
            let (handle, transport) =
                open_client(config, stream, &spec.target, key, host, None, check).await?;
            finish(handle, transport, host.clone()).await
        };
        match attempt.await {
            Ok(session) => {
                return Outcome::Connected { session, jump: None, relay: None, used_fallback: i > 0, via: None };
            }
            Err(AttemptError::HostKeyRejected(message)) => {
                red(io, &mut errors, &format!("✖ {message}")).await;
                return Outcome::Failed(errors.join("\n"));
            }
            Err(AttemptError::Failed(message)) | Err(AttemptError::AuthRefused(message)) => {
                red(io, &mut errors, &format!("✖ Direct connection to {host} failed: {message}")).await;
            }
        }
    }
    Outcome::Failed(errors.join("\n"))
}

/// Primary jump host, then its fallback; through each reachable jump host the
/// target's primary, then its fallback. The jump connection is dedicated to
/// this tab and lives as long as the session.
async fn connect_via_jump<T, F, Fut>(
    spec: &SshSpec,
    jump: &SshEndpoint,
    configs: Configs<'_>,
    keys: Keys<'_>,
    check: &HostCheck,
    io: Option<&ConnectionIo>,
    finish: &F,
) -> Outcome<T>
where
    F: Fn(Handle<ClientHandler>, TransportEnd, String) -> Fut + Sync,
    Fut: std::future::Future<Output = Result<T, AttemptError>> + Send,
    T: Send,
{
    let targets = candidate_hosts(&spec.target);
    let mut errors: Vec<String> = Vec::new();
    for (ji, jump_host) in candidate_hosts(jump).iter().enumerate() {
        if ji > 0 {
            say(io, 33, &format!("⏳ Switching to fallback jump host {jump_host}...")).await;
        }
        say(io, 33, &format!("⏳ Connecting to jump host {jump_host}:{}...", jump.port)).await;
        if let SshAuth::Key { path, .. } = &jump.auth {
            say(io, 36, &format!("Using private key {path} for the jump host")).await;
        }
        let jump_attempt = async {
            let stream = tcp_connect(jump_host, jump.port).await?;
            open_client(configs.jump, stream, jump, keys.jump, jump_host, None, check)
                .await
                .map(|(handle, _)| handle)
        };
        let jump_handle = match jump_attempt.await {
            Ok(h) => h,
            Err(AttemptError::HostKeyRejected(message)) => {
                red(io, &mut errors, &format!("✖ Jump host: {message}")).await;
                return Outcome::Failed(errors.join("\n"));
            }
            Err(AttemptError::Failed(message)) | Err(AttemptError::AuthRefused(message)) => {
                red(io, &mut errors, &format!("✖ Jump host {jump_host} failed: {message}")).await;
                continue;
            }
        };
        let mut refused = false;
        for (ti, target_host) in targets.iter().enumerate() {
            if ti > 0 {
                say(io, 33, &format!("⏳ Switching to fallback target {target_host}...")).await;
            }
            let port = spec.target.port;
            let attempt = async {
                let opening = jump_handle.channel_open_direct_tcpip(target_host.clone(), port as u32, "127.0.0.1", 0);
                let channel = within(check.reply_limit, opening)
                    .await
                    .ok_or_else(|| {
                        AttemptError::Failed(format!(
                            "Jump host {jump_host} did not open a tunnel to {target_host}:{port} in time"
                        ))
                    })?
                    .map_err(|e| {
                        AttemptError::Failed(format!(
                            "Jump host {jump_host} cannot forward to {target_host}:{port}: {e}"
                        ))
                    })?;
                say(io, 32, &format!("✔ Tunnel via {jump_host} to {target_host}:{port} open"))
                    .await;
                let (stream, relay) = relay_tunnel(channel);
                let (handle, transport) = open_client(
                    configs.target,
                    stream,
                    &spec.target,
                    keys.target,
                    target_host,
                    Some(jump_host.clone()),
                    check,
                )
                .await?;
                let session = finish(handle, transport, target_host.clone()).await?;
                Ok((session, relay))
            };
            match attempt.await {
                Ok((session, relay)) => {
                    return Outcome::Connected {
                        session,
                        jump: Some(jump_handle),
                        relay: Some(relay),
                        used_fallback: ji > 0 || ti > 0,
                        via: Some(jump_host.clone()),
                    };
                }
                Err(AttemptError::HostKeyRejected(message)) => {
                    red(io, &mut errors, &format!("✖ {message}")).await;
                    return Outcome::Failed(errors.join("\n"));
                }
                Err(AttemptError::Failed(message)) => {
                    let line = format!("✖ Connection to {target_host} via {jump_host} failed: {message}");
                    red(io, &mut errors, &line).await;
                }
                Err(AttemptError::AuthRefused(message)) => {
                    let line = format!("✖ Connection to {target_host} via {jump_host} failed: {message}");
                    red(io, &mut errors, &line).await;
                    refused = true;
                }
            }
        }
        if refused {
            // The jump host works; the credentials do not. Another jump host
            // would be the same accounts again.
            break;
        }
    }
    Outcome::Failed(errors.join("\n"))
}

struct Established {
    handle: Handle<ClientHandler>,
    /// The jump connection carrying `handle`, when there is one.
    jump: Option<Handle<ClientHandler>>,
    /// The tasks relaying the tunnel; stopped (before the jump disconnects)
    /// when the session ends.
    relay: Option<RelayGuard>,
    channel: Channel<client::Msg>,
    /// Output that arrived while the shell was being set up.
    early: Vec<Vec<u8>>,
    /// The size the PTY was opened with.
    opened: (u16, u16),
    /// Says when, and why, the connection to the server went away.
    transport: TransportEnd,
    /// The host and port that answered, for the lost-connection line.
    host: String,
    port: u16,
}

async fn tcp_connect(host: &str, port: u16) -> Result<TcpStream, AttemptError> {
    match tokio::time::timeout(TCP_TIMEOUT, TcpStream::connect((host, port))).await {
        Err(_) => Err(AttemptError::Failed(format!(
            "Connection to {host}:{port} timed out after {} s",
            TCP_TIMEOUT.as_secs()
        ))),
        Ok(Err(e)) => Err(AttemptError::Failed(format!("Cannot connect to {host}:{port}: {e}"))),
        Ok(Ok(s)) => Ok(s),
    }
}

/// Runs `work`, giving up (`None`) when it has been running for
/// `BANNER_TIMEOUT` without a pause. The clock is paused while `prompting` is
/// true. The channel's sender must outlive this call.
async fn with_banner_clock<T>(
    work: impl std::future::Future<Output = T>,
    mut prompting: watch::Receiver<bool>,
) -> Option<T> {
    let mut work = std::pin::pin!(work);
    let mut remaining = BANNER_TIMEOUT;
    loop {
        if *prompting.borrow_and_update() {
            tokio::select! {
                out = &mut work => return Some(out),
                _ = prompting.changed() => {}
            }
        } else {
            let since = tokio::time::Instant::now();
            tokio::select! {
                out = &mut work => return Some(out),
                _ = prompting.changed() => remaining = remaining.saturating_sub(since.elapsed()),
                _ = tokio::time::sleep(remaining) => return None,
            }
        }
    }
}

/// Handshake (host key checked here, before anything else is sent) and login
/// over any byte stream: a socket or a jump host's forwarded channel.
async fn open_client<S>(
    config: &Arc<client::Config>,
    stream: S,
    ep: &SshEndpoint,
    key: Option<&Arc<PrivateKey>>,
    host: &str,
    via: Option<String>,
    check: &HostCheck,
) -> Result<(Handle<ClientHandler>, TransportEnd), AttemptError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let port = ep.port;
    let failed = |m: String| AttemptError::Failed(m);
    let rejected = Arc::new(AtomicBool::new(false));
    let (prompting, prompting_rx) = watch::channel(false);
    let (closed, transport) = watch::channel(None);
    let handler = ClientHandler {
        check: check.clone(),
        host: host.to_string(),
        port,
        via,
        rejected: rejected.clone(),
        prompting: prompting.clone(),
        closed,
    };
    let connecting = client::connect_stream(config.clone(), stream, handler);
    let mut handle = match with_banner_clock(connecting, prompting_rx).await {
        None => {
            return Err(failed(format!(
                "Connection to {host}:{port} timed out after {} s",
                BANNER_TIMEOUT.as_secs()
            )));
        }
        Some(Ok(h)) => h,
        Some(Err(e)) => {
            return Err(if rejected.load(Ordering::SeqCst) {
                AttemptError::HostKeyRejected(format!("Host key for {host}:{port} was rejected."))
            } else {
                failed(format!("SSH handshake with {host}:{port} failed: {e}"))
            });
        }
    };

    let user = username_or_root(&ep.username);
    let Some(authenticated) = within(check.reply_limit, authenticate(&mut handle, &user, &ep.auth, key)).await else {
        return Err(failed(format!("{host}:{port} did not answer the login in time")));
    };
    let authenticated = authenticated
        .map_err(|e| {
            AttemptError::AuthRefused(format!("Authentication with {host}:{port} failed: {e}"))
        })?;
    if !authenticated {
        let how = match (&ep.auth, key) {
            (SshAuth::Key { password, .. }, Some(_)) if password.is_empty() => "private key refused",
            (SshAuth::Key { .. }, Some(_)) => "private key and password refused",
            _ => "password refused",
        };
        return Err(AttemptError::AuthRefused(format!(
            "Authentication failed for {user}@{host}:{port} ({how})"
        )));
    }
    Ok((handle, transport))
}

async fn open_shell(
    handle: Handle<ClientHandler>,
    transport: TransportEnd,
    host: &str,
    port: u16,
    size: &SharedSize,
) -> Result<Established, AttemptError> {
    let failed = |m: String| AttemptError::Failed(m);
    let (w, h) = *size.lock().unwrap_or_else(|e| e.into_inner());
    let opened = (w.max(1), h.max(1));
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|e| failed(format!("Cannot open a session channel on {host}:{port}: {e}")))?;
    channel
        .request_pty(true, TERM, opened.0 as u32, opened.1 as u32, 0, 0, &[])
        .await
        .map_err(|e| failed(format!("PTY request failed: {e}")))?;
    channel
        .request_shell(true)
        .await
        .map_err(|e| failed(format!("Shell request failed: {e}")))?;

    // Wait for the server to accept the PTY and the shell.
    let mut early = Vec::new();
    let mut accepted = 0;
    while accepted < 2 {
        match channel.wait().await {
            Some(ChannelMsg::Success) => accepted += 1,
            Some(ChannelMsg::Failure) => {
                return Err(failed("The server refused the PTY or shell request".into()));
            }
            Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                early.push(data.to_vec())
            }
            Some(ChannelMsg::Close) | None => {
                return Err(failed("The server closed the channel during setup".into()));
            }
            Some(_) => {}
        }
    }
    Ok(Established {
        handle,
        jump: None,
        relay: None,
        channel,
        early,
        opened,
        transport,
        host: host.to_string(),
        port,
    })
}

/// Aborts the relay tasks when dropped.
struct RelayGuard(Vec<tokio::task::JoinHandle<()>>);

impl Drop for RelayGuard {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// The target's byte stream over a direct-tcpip channel. The channel is
/// drained by a task of its own into an unbounded queue, so the jump
/// connection keeps reading (and sees window adjustments) even while the
/// target's session is busy writing; otherwise two russh sessions that each
/// wait for the other to read can stall each other.
fn relay_tunnel(channel: Channel<client::Msg>) -> (tokio::io::DuplexStream, RelayGuard) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (near, far) = tokio::io::duplex(64 * 1024);
    let (mut far_read, mut far_write) = tokio::io::split(far);
    let (mut reader, writer) = channel.split();
    let (queue_tx, mut queue_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();

    let drain = tokio::spawn(async move {
        loop {
            match reader.wait().await {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if queue_tx.send(data.to_vec()).is_err() {
                        break;
                    }
                }
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
    });
    let feed = tokio::spawn(async move {
        while let Some(bytes) = queue_rx.recv().await {
            if far_write.write_all(&bytes).await.is_err() {
                return;
            }
        }
        let _ = far_write.shutdown().await;
    });
    let outbound = tokio::spawn(async move {
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            match far_read.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if writer.data_bytes(buf[..n].to_vec()).await.is_err() {
                        return;
                    }
                }
            }
        }
        let _ = writer.eof().await;
    });
    (near, RelayGuard(vec![drain, feed, outbound]))
}

/// Key, then password, then keyboard-interactive answered with the password.
/// With a key and no password, only the key is tried (Dart `keyOnly`).
async fn authenticate(
    handle: &mut Handle<ClientHandler>,
    user: &str,
    auth: &SshAuth,
    key: Option<&Arc<PrivateKey>>,
) -> Result<bool, russh::Error> {
    let password = match auth {
        SshAuth::Password(p) => p.as_str(),
        SshAuth::Key { password, .. } => password.as_str(),
    };
    if let Some(key) = key {
        let hash = if key.algorithm().is_rsa() {
            handle.best_supported_rsa_hash().await?.flatten()
        } else {
            None
        };
        let result = handle
            .authenticate_publickey(user, PrivateKeyWithHashAlg::new(key.clone(), hash))
            .await?;
        if result.success() {
            return Ok(true);
        }
        if password.is_empty() {
            return Ok(false);
        }
    }

    if handle.authenticate_password(user, password).await?.success() {
        return Ok(true);
    }

    let mut response = handle.authenticate_keyboard_interactive_start(user, None).await?;
    for _ in 0..MAX_KBD_ROUNDS {
        match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let answers = prompts.iter().map(|_| password.to_string()).collect();
                response = handle.authenticate_keyboard_interactive_respond(answers).await?;
            }
        }
    }
    Ok(false)
}

/// What a command run without a terminal gave.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    /// The exit status, when the server sent one.
    pub status: Option<u32>,
}

/// An authenticated connection with no shell on it: the File Explorer's.
/// It was made as a tab's is (hosts, jump host, host keys, logins).
pub(crate) struct SshClient {
    handle: Handle<ClientHandler>,
    jump: Option<Handle<ClientHandler>>,
    relay: Option<RelayGuard>,
    transport: TransportEnd,
    /// The host that answered.
    pub(crate) host: String,
}

/// Connects and logs in, and opens nothing. `cancel` turning true (or its
/// sender going) withdraws a host-key question; dropping the future
/// abandons the attempt. The error is the text to show: the lines a tab
/// would print in red.
pub(crate) async fn connect_client(
    spec: &SshSpec,
    verifier: Arc<HostKeyVerifier>,
    cancel: watch::Receiver<bool>,
    reply_limit: Option<Duration>,
) -> Result<SshClient, String> {
    let key = load_key(&spec.target.auth, &spec.home).await?;
    let jump_key = match &spec.jump {
        Some(j) => load_key(&j.auth, &spec.home).await.map_err(|m| format!("Jump host: {m}"))?,
        None => None,
    };
    let (config, jump_config) = client_configs(spec);
    let keys = Keys { target: key.as_ref(), jump: jump_key.as_ref() };
    let configs = Configs { target: &config, jump: &jump_config };
    let check = HostCheck { verifier, session: None, cancel, reply_limit };
    let bare = |handle: Handle<ClientHandler>, transport: TransportEnd, host: String| async move {
        Ok::<_, AttemptError>((handle, transport, host))
    };
    match connect_any(spec, configs, keys, &check, None, &bare).await {
        Outcome::Connected { session: (handle, transport, host), jump, relay, .. } => {
            Ok(SshClient { handle, jump, relay, transport, host })
        }
        Outcome::Failed(message) if message.is_empty() => Err(format!("Could not connect to {}.", spec.target.host)),
        Outcome::Failed(message) => Err(message),
    }
}

impl SshClient {
    /// Whether the connection has gone.
    pub(crate) fn is_closed(&self) -> bool {
        self.transport.borrow().is_some()
            || self.handle.is_closed()
            || self.jump.as_ref().is_some_and(|jump| jump.is_closed())
    }

    /// Runs `command` on a channel of its own and waits for it to end.
    /// No limit of time here: that is the caller's.
    pub(crate) async fn exec(&self, command: &str) -> Result<ExecOutput, String> {
        let mut channel =
            self.handle.channel_open_session().await.map_err(|e| format!("Cannot open a channel on {}: {e}", self.host))?;
        channel.exec(true, command).await.map_err(|e| format!("Cannot run a command on {}: {e}", self.host))?;
        let (mut stdout, mut stderr, mut status) = (Vec::new(), Vec::new(), None);
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Data { data }) => stdout.extend_from_slice(&data),
                Some(ChannelMsg::ExtendedData { data, .. }) => stderr.extend_from_slice(&data),
                Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                Some(ChannelMsg::Failure) => {
                    return Err(format!("{} refused to run the command", self.host));
                }
                Some(ChannelMsg::Close) | None => break,
                Some(_) => {}
            }
        }
        Ok(ExecOutput {
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
            status,
        })
    }

    /// A channel on which `command` runs: what it prints comes as it is
    /// printed, and it can be sent bytes.
    pub(crate) async fn open_exec(&self, command: &str) -> Result<russh::Channel<client::Msg>, String> {
        let channel =
            self.handle.channel_open_session().await.map_err(|e| format!("Cannot open a channel on {}: {e}", self.host))?;
        channel.exec(true, command).await.map_err(|e| format!("Cannot run a command on {}: {e}", self.host))?;
        Ok(channel)
    }

    /// A channel on which the server has started `name` (`sftp`).
    pub(crate) async fn subsystem(&self, name: &str) -> Result<russh::ChannelStream<client::Msg>, String> {
        let mut channel =
            self.handle.channel_open_session().await.map_err(|e| format!("Cannot open a channel on {}: {e}", self.host))?;
        channel.request_subsystem(true, name).await.map_err(|e| format!("{name} request failed: {e}"))?;
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Success) => return Ok(channel.into_stream()),
                Some(ChannelMsg::Failure) => return Err(format!("{} has no {name} subsystem", self.host)),
                Some(ChannelMsg::Close) | None => return Err(format!("{} closed the {name} channel", self.host)),
                Some(_) => {}
            }
        }
    }

    /// Says goodbye, the target first and then the jump host.
    pub(crate) async fn close(self) {
        let SshClient { handle, jump, relay, .. } = self;
        let _ = tokio::time::timeout(Duration::from_secs(2), handle.disconnect(Disconnect::ByApplication, "", "en")).await;
        drop(relay);
        if let Some(jump) = jump {
            let _ = tokio::time::timeout(Duration::from_secs(2), jump.disconnect(Disconnect::ByApplication, "", "en")).await;
        }
    }
}

/// How long after EOF the reader waits for the exit status and the close.
const EXIT_STATUS_WAIT: Duration = Duration::from_secs(2);

/// How long after the exit status (or signal) the channel gets to close on
/// its own, so the last output gets in (Dart `_closeOnExitStatus`).
const EXIT_GRACE: Duration = Duration::from_millis(500);
/// How long the transport gets to say why it went away (Dart waits 300 ms for
/// `client.done`).
const CAUSE_WAIT: Duration = Duration::from_millis(300);

/// Turns `Some` when the transport has gone; the inner value is its error.
type TransportEnd = watch::Receiver<Option<Option<String>>>;

async fn lost_cause(transport: &mut TransportEnd) -> Option<String> {
    let end = tokio::time::timeout(CAUSE_WAIT, transport.wait_for(|end| end.is_some()))
        .await
        .ok()
        .and_then(|r| r.ok().map(|end| end.clone()));
    end.flatten().flatten()
}

/// The signal name without the `SIG` prefix.
fn signal_name(signal: &russh::Sig) -> String {
    use russh::Sig;
    match signal {
        Sig::ABRT => "ABRT".into(),
        Sig::ALRM => "ALRM".into(),
        Sig::FPE => "FPE".into(),
        Sig::HUP => "HUP".into(),
        Sig::ILL => "ILL".into(),
        Sig::INT => "INT".into(),
        Sig::KILL => "KILL".into(),
        Sig::PIPE => "PIPE".into(),
        Sig::QUIT => "QUIT".into(),
        Sig::SEGV => "SEGV".into(),
        Sig::TERM => "TERM".into(),
        Sig::USR1 => "USR1".into(),
        Sig::Custom(name) => name.clone(),
    }
}

/// Why the shell's output ended: its exit status, a signal, or (neither) a
/// lost connection (Dart `_onShellClosed`).
async fn how_it_ended(status: Option<u32>, signal: Option<String>, transport: &mut TransportEnd) -> SessionEnd {
    if let Some(code) = status {
        return SessionEnd::exited(code as i32);
    }
    if let Some(signal) = signal {
        return SessionEnd::signaled(&signal);
    }
    SessionEnd::connection_lost(lost_cause(transport).await.as_deref())
}

/// The reader's verdict, or a lost connection when it ended without one.
async fn verdict(
    end: Result<SessionEnd, tokio::sync::oneshot::error::RecvError>,
    transport: &mut TransportEnd,
) -> SessionEnd {
    match end {
        Ok(end) => end,
        Err(_) => how_it_ended(None, None, transport).await,
    }
}

/// Reads and writes run apart: a write waits for the server's window and for
/// the session task to take it, and the session task only does that while
/// someone keeps draining incoming data. So the reader is its own task, and
/// no write is ever awaited while the reader is not running.
///
/// What remains: a slow `terminal.feed` stalls the reader, which stalls the
/// session task once its channel buffer (100 messages) is full, so writes and
/// keepalive replies wait until the terminal catches up. That is the
/// intended back-pressure, not a deadlock: the terminal drains on its own.
async fn session_loop(
    session: Established,
    latest: (u16, u16),
    io: &ConnectionIo,
    commands: &mut UnboundedReceiver<ConnCommand>,
) {
    let Established { handle, jump, relay, channel, early, opened, transport, host, port } = session;
    let (mut reader, writer) = channel.split();
    let terminal = io.terminal.clone();
    let mut reader_transport = transport.clone();
    let mut transport = transport;
    let (end_tx, mut end_rx) = tokio::sync::oneshot::channel::<SessionEnd>();
    let read_task = tokio::spawn(async move {
        for chunk in early {
            terminal.feed(chunk).await;
        }
        let mut exit_status: Option<u32> = None;
        let mut signal: Option<String> = None;
        let mut eof = false;
        let mut grace: Option<tokio::time::Instant> = None;
        let end = loop {
            // After the exit status the channel normally closes right away;
            // if a background job still holds the terminal it may not, so the
            // session ends once the grace time is over. After EOF the server
            // still sends the status and the close; wait for those, but not
            // forever.
            let next = match grace {
                Some(at) => tokio::select! {
                    msg = reader.wait() => msg,
                    _ = tokio::time::sleep_until(at) => Some(ChannelMsg::Close),
                },
                None if eof => match tokio::time::timeout(EXIT_STATUS_WAIT, reader.wait()).await {
                    Ok(msg) => msg,
                    Err(_) => Some(ChannelMsg::Close),
                },
                None => reader.wait().await,
            };
            match next {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    terminal.feed(data.to_vec()).await;
                }
                Some(ChannelMsg::ExitStatus { exit_status: code }) => {
                    exit_status = Some(code);
                    // Nothing follows the status but the close.
                    if eof {
                        break how_it_ended(exit_status, signal, &mut reader_transport).await;
                    }
                    grace.get_or_insert(tokio::time::Instant::now() + EXIT_GRACE);
                }
                Some(ChannelMsg::ExitSignal { signal_name: name, .. }) => {
                    signal = Some(signal_name(&name));
                    if eof {
                        break how_it_ended(exit_status, signal, &mut reader_transport).await;
                    }
                    grace.get_or_insert(tokio::time::Instant::now() + EXIT_GRACE);
                }
                Some(ChannelMsg::Eof) => eof = true,
                Some(ChannelMsg::Close) | None => {
                    break how_it_ended(exit_status, signal, &mut reader_transport).await;
                }
                Some(_) => {}
            }
        };
        let _ = end_tx.send(end);
    });

    // Resizes wait RESIZE_DEBOUNCE for a quiet moment and are dropped when the
    // remote PTY already has that size.
    let mut last_sent = opened;
    let mut pending: Option<((u16, u16), tokio::time::Instant)> = None;
    if latest != opened && latest.0 > 0 && latest.1 > 0 {
        pending = Some((latest, tokio::time::Instant::now() + RESIZE_DEBOUNCE));
    }

    // The user closing the session is not a lost connection.
    let mut user_closed = false;
    let end = loop {
        let deadline = pending.map(|(_, at)| at);
        tokio::select! {
            _ = async {
                match deadline {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                if let Some((size, _)) = pending.take()
                    && size != last_sent
                {
                    last_sent = size;
                    // The reader may end meanwhile; its verdict is kept.
                    tokio::select! {
                        _ = writer.window_change(size.0 as u32, size.1 as u32, 0, 0) => {}
                        end = &mut end_rx => break verdict(end, &mut transport).await,
                    }
                }
            }
            end = &mut end_rx => break verdict(end, &mut transport).await,
            command = commands.recv() => match command {
                Some(ConnCommand::Send(bytes)) => {
                    // The reader may end while a large write waits; its verdict
                    // (an exit status, say) is kept, not turned into a lost
                    // connection.
                    let sent = tokio::select! {
                        r = writer.data_bytes(bytes) => r.map_err(|_| None),
                        end = &mut end_rx => Err(Some(end)),
                    };
                    match sent {
                        Ok(()) => {}
                        Err(Some(end)) => break verdict(end, &mut transport).await,
                        Err(None) => break how_it_ended(None, None, &mut transport).await,
                    }
                }
                Some(ConnCommand::Resize(cols, rows)) => {
                    if cols > 0 && rows > 0 {
                        pending = Some(((cols, rows), tokio::time::Instant::now() + RESIZE_DEBOUNCE));
                    }
                }
                Some(ConnCommand::Exited(_)) => {}
                Some(ConnCommand::Close) | None => {
                    // Courtesy as in Dart: Ctrl+C, then `exit`. Best effort and
                    // bounded; the reader is still running, so a write cannot
                    // deadlock against it, and a closed channel just fails.
                    // Then wait (bounded) for the server's own close, so the
                    // bytes are flushed before the transport goes away.
                    user_closed = true;
                    let ended = tokio::time::timeout(Duration::from_secs(2), async {
                        let _ = writer.data_bytes(CLOSE_COURTESY.to_vec()).await;
                        let _ = writer.close().await;
                        (&mut end_rx).await.ok()
                    })
                    .await
                    .ok()
                    .flatten();
                    break ended.unwrap_or_else(|| SessionEnd::connection_lost(None));
                }
            },
        }
    };
    if end.is_connection_lost() && !user_closed {
        // The app's own line (Dart `writeLocal`): on the screen, not in the log.
        io.terminal
            .feed_local(format!("\r\n\x1b[31mConnection to {host} port {port}: {}\x1b[0m\r\n", end.reason).into_bytes());
    }
    // Stop reading and drop the channel first, so the session task never
    // waits on a receiver nobody drains while it handles the disconnect.
    read_task.abort();
    let _ = read_task.await;
    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        handle.disconnect(Disconnect::ByApplication, "", "en"),
    )
    .await;
    drop(relay);
    if let Some(jump) = jump {
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            jump.disconnect(Disconnect::ByApplication, "", "en"),
        )
        .await;
    }
    drop(writer);
    let _ = io.status.send(ConnectionStatus::Stopped { end });
}

#[cfg(test)]
mod tests {
    use super::readable;

    #[test]
    fn a_red_line_loses_its_mark_and_its_error_wrapper() {
        assert_eq!(readable("✖ Direct connection to h failed: boom"), "Direct connection to h failed: boom");
        assert_eq!(readable("✖ SSHAuthFailError(All authentication methods failed)"), "All authentication methods failed");
        assert_eq!(readable("✖"), "");
    }
}
