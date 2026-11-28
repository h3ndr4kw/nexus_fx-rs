//! A direct SSH shell, as in the Dart `_connectDirect`: key (if any), then
//! password, then keyboard-interactive answered with the password, with the
//! host key checked against `known_hosts` before any credential is sent.
//!
//! Jump hosts, the resize debounce and the close courtesy are added in the
//! next task; `SshSpec::jump` is already part of the type.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use russh::client::{self, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{Channel, ChannelMsg, Disconnect};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;

use super::algorithms::{AlgorithmPrefs, build_algorithms, to_russh};
use super::keys::load_private_key;
use super::{ConnCommand, ConnectionHandle, ConnectionIo, ConnectionStatus};
use crate::known_hosts::HostKeyVerifier;
use crate::sessions::manager::ResolvedRoute;
use crate::sessions::model::AuthMethod;

pub const TCP_TIMEOUT: Duration = Duration::from_secs(10);
pub const KEEPALIVE: Duration = Duration::from_secs(15);
pub const TERM: &str = "xterm-256color";
/// Dart's default when a session has no user name.
const DEFAULT_USER: &str = "root";
/// Keyboard-interactive rounds before giving up.
const MAX_KBD_ROUNDS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshAuth {
    Password(String),
    /// Key first; `password` (when not empty) is tried if the key is refused.
    Key { path: String, passphrase: Option<String>, password: String },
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
    runtime: &tokio::runtime::Handle,
) -> ConnectionHandle {
    let (handle, commands) = ConnectionHandle::channel();
    let _ = io.status.send(ConnectionStatus::Connecting);
    runtime.spawn(run(spec, size, io, verifier, commands));
    handle
}

/// Why one attempt against one host did not give a shell.
enum AttemptError {
    /// The user refused the host key: a deliberate no, so no fallback.
    HostKeyRejected(String),
    Failed(String),
}

struct ClientHandler {
    verifier: Arc<HostKeyVerifier>,
    host: String,
    port: u16,
    via: Option<String>,
    rejected: Arc<AtomicBool>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let key = server_public_key.public_key();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let allowed = self
            .verifier
            .verify(&self.host, self.port, key.algorithm().as_str(), &fingerprint, self.via.clone())
            .await;
        if !allowed {
            self.rejected.store(true, Ordering::SeqCst);
        }
        Ok(allowed)
    }
}

async fn fail(io: &ConnectionIo, message: String) {
    let _ = io.status.send(ConnectionStatus::Failed { message });
}

async fn say(io: &ConnectionIo, colour: u8, text: &str) {
    io.terminal.feed(format!("\x1b[{colour}m{text}\x1b[0m\r\n").into_bytes()).await;
}

/// The key pair for key auth, loaded (and decrypted) before anything is sent.
fn load_key(auth: &SshAuth, home: &Path) -> Result<Option<Arc<PrivateKey>>, String> {
    match auth {
        SshAuth::Password(_) => Ok(None),
        SshAuth::Key { path, passphrase, .. } => load_private_key(path, passphrase.as_deref(), home)
            .map(|k| Some(Arc::new(k)))
            .map_err(|e| e.0),
    }
}

fn candidate_hosts(ep: &SshEndpoint) -> Vec<String> {
    let mut hosts = vec![ep.host.trim().to_string()];
    if let Some(fb) = ep.fallback_host.as_deref().map(str::trim) {
        if !fb.is_empty() && fb != hosts[0] {
            hosts.push(fb.to_string());
        }
    }
    hosts
}

async fn run(
    spec: SshSpec,
    size: (u16, u16),
    io: ConnectionIo,
    verifier: Arc<HostKeyVerifier>,
    mut commands: UnboundedReceiver<ConnCommand>,
) {
    if spec.jump.is_some() {
        return fail(&io, "Connecting through a jump host is not supported yet.".into()).await;
    }
    let key = match load_key(&spec.target.auth, &spec.home) {
        Ok(k) => k,
        Err(message) => return fail(&io, message).await,
    };
    let config = Arc::new(client::Config {
        preferred: to_russh(&spec.algorithms),
        keepalive_interval: Some(KEEPALIVE),
        nodelay: true,
        ..Default::default()
    });

    let hosts = candidate_hosts(&spec.target);
    let mut last_error = String::new();
    for (i, host) in hosts.iter().enumerate() {
        if i > 0 {
            say(&io, 33, &format!("⏳ Switching to fallback target {host}...")).await;
        }
        match connect_host(&config, &spec.target, key.as_ref(), host, size, &verifier).await {
            Ok(session) => {
                let _ = io.status.send(ConnectionStatus::Connected { used_fallback: i > 0, via: None });
                return session_loop(session, &io, &mut commands).await;
            }
            Err(AttemptError::HostKeyRejected(message)) => {
                say(&io, 31, &format!("✖ {message}")).await;
                return fail(&io, message).await;
            }
            Err(AttemptError::Failed(message)) => {
                say(&io, 31, &format!("✖ Direct connection to {host} failed: {message}")).await;
                last_error = message;
            }
        }
    }
    fail(&io, last_error).await
}

struct Established {
    handle: Handle<ClientHandler>,
    channel: Channel<client::Msg>,
    /// Output that arrived while the shell was being set up.
    early: Vec<Vec<u8>>,
}

async fn connect_host(
    config: &Arc<client::Config>,
    ep: &SshEndpoint,
    key: Option<&Arc<PrivateKey>>,
    host: &str,
    size: (u16, u16),
    verifier: &Arc<HostKeyVerifier>,
) -> Result<Established, AttemptError> {
    let port = ep.port;
    let failed = |m: String| AttemptError::Failed(m);
    let stream = match tokio::time::timeout(TCP_TIMEOUT, TcpStream::connect((host, port))).await {
        Err(_) => {
            return Err(failed(format!(
                "Connection to {host}:{port} timed out after {} s",
                TCP_TIMEOUT.as_secs()
            )));
        }
        Ok(Err(e)) => return Err(failed(format!("Cannot connect to {host}:{port}: {e}"))),
        Ok(Ok(s)) => s,
    };
    let rejected = Arc::new(AtomicBool::new(false));
    let handler = ClientHandler {
        verifier: verifier.clone(),
        host: host.to_string(),
        port,
        via: None,
        rejected: rejected.clone(),
    };
    let mut handle = match client::connect_stream(config.clone(), stream, handler).await {
        Ok(h) => h,
        Err(e) => {
            return Err(if rejected.load(Ordering::SeqCst) {
                AttemptError::HostKeyRejected(format!("Host key for {host}:{port} was rejected."))
            } else {
                failed(format!("SSH handshake with {host}:{port} failed: {e}"))
            });
        }
    };

    let user = username_or_root(&ep.username);
    let authenticated = authenticate(&mut handle, &user, &ep.auth, key)
        .await
        .map_err(|e| failed(format!("Authentication with {host}:{port} failed: {e}")))?;
    if !authenticated {
        let how = match (&ep.auth, key) {
            (SshAuth::Key { password, .. }, Some(_)) if password.is_empty() => "private key refused",
            (SshAuth::Key { .. }, Some(_)) => "private key and password refused",
            _ => "password refused",
        };
        return Err(failed(format!(
            "Authentication failed for {user}@{host}:{port} ({how})"
        )));
    }

    let (cols, rows) = (size.0.max(1) as u32, size.1.max(1) as u32);
    let mut channel = handle
        .channel_open_session()
        .await
        .map_err(|e| failed(format!("Cannot open a session channel on {host}:{port}: {e}")))?;
    channel
        .request_pty(true, TERM, cols, rows, 0, 0, &[])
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
    Ok(Established { handle, channel, early })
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

async fn session_loop(
    session: Established,
    io: &ConnectionIo,
    commands: &mut UnboundedReceiver<ConnCommand>,
) {
    let Established { handle, mut channel, early } = session;
    for chunk in early {
        io.terminal.feed(chunk).await;
    }
    let mut exit_status: Option<u32> = None;
    let message = loop {
        tokio::select! {
            msg = channel.wait() => match msg {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    io.terminal.feed(data.to_vec()).await;
                }
                Some(ChannelMsg::ExitStatus { exit_status: code }) => exit_status = Some(code),
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) => {
                    break match exit_status {
                        Some(code) => format!("Remote shell exited with status {code}"),
                        None => "Connection closed".to_string(),
                    };
                }
                None => break "Connection lost".to_string(),
                Some(_) => {}
            },
            command = commands.recv() => match command {
                Some(ConnCommand::Send(bytes)) => {
                    if channel.data_bytes(bytes).await.is_err() {
                        break "Connection lost".to_string();
                    }
                }
                Some(ConnCommand::Resize(cols, rows)) => {
                    let _ = channel.window_change(cols as u32, rows as u32, 0, 0).await;
                }
                Some(ConnCommand::Exited(_)) => {}
                Some(ConnCommand::Close) | None => {
                    let _ = channel.close().await;
                    break "Connection closed".to_string();
                }
            },
        }
    };
    let _ = handle.disconnect(Disconnect::ByApplication, "", "en").await;
    let _ = io.status.send(ConnectionStatus::Stopped { message });
}
