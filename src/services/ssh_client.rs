//! Real SSH shell client (password authentication) built on `russh`.
//!
//! The connection runs on a dedicated OS thread with its own single-threaded tokio runtime and
//! talks to the UI through plain `std::sync::mpsc` channels, so the GUI never blocks.
//! Supports an optional jump host (`direct-tcpip` channel) and primary/fallback host lists.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::PublicKeyOrCertificate;
use russh::{ChannelMsg, Disconnect};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHopParams {
    /// Candidate hosts in order (primary, then fallback).
    pub hosts: Vec<String>,
    pub port: u16,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshConnectParams {
    pub target: SshHopParams,
    pub jump: Option<SshHopParams>,
    pub rows: u16,
    pub cols: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshStatus {
    Connected {
        host: String,
        via_jump: Option<String>,
        used_fallback: bool,
    },
    Failed(String),
    Closed(String),
}

/// UI-side endpoints of a running SSH shell.
pub struct SshShellChannels {
    pub writer: Sender<Vec<u8>>,
    pub resize: Sender<(u16, u16)>,
    pub output_rx: Receiver<Vec<u8>>,
    pub status_rx: Receiver<SshStatus>,
}

enum Input {
    Data(Vec<u8>),
    Resize(u16, u16),
}

struct ClientHandler;

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    // NOTE: host keys are accepted without verification (no known_hosts store yet).
    async fn check_server_key(
        &mut self,
        _server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// Starts connecting in the background and returns immediately.
pub fn spawn_ssh_shell(params: SshConnectParams) -> SshShellChannels {
    let (writer_tx, writer_rx) = mpsc::channel::<Vec<u8>>();
    let (resize_tx, resize_rx) = mpsc::channel::<(u16, u16)>();
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    let (status_tx, status_rx) = mpsc::channel::<SshStatus>();
    let (in_tx, in_rx) = unbounded_channel::<Input>();

    // Bridge blocking std receivers into the async loop.
    let data_bridge = in_tx.clone();
    thread::spawn(move || {
        while let Ok(bytes) = writer_rx.recv() {
            if data_bridge.send(Input::Data(bytes)).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        while let Ok((r, c)) = resize_rx.recv() {
            if in_tx.send(Input::Resize(r, c)).is_err() {
                break;
            }
        }
    });

    thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = status_tx.send(SshStatus::Failed(format!("runtime error: {e}")));
                return;
            }
        };
        rt.block_on(run_session(params, in_rx, out_tx, status_tx));
    });

    SshShellChannels {
        writer: writer_tx,
        resize: resize_tx,
        output_rx: out_rx,
        status_rx,
    }
}

async fn connect_hop(
    config: &Arc<client::Config>,
    via: Option<&Handle<ClientHandler>>,
    host: &str,
    hop: &SshHopParams,
) -> Result<Handle<ClientHandler>, String> {
    let mut handle = match via {
        None => tokio::time::timeout(
            CONNECT_TIMEOUT,
            client::connect(config.clone(), (host, hop.port), ClientHandler),
        )
        .await
        .map_err(|_| format!("connection to {host}:{} timed out", hop.port))?
        .map_err(|e| format!("cannot connect to {host}:{}: {e}", hop.port))?,
        Some(jump) => {
            let channel = jump
                .channel_open_direct_tcpip(host, hop.port as u32, "127.0.0.1", 0)
                .await
                .map_err(|e| format!("jump host cannot reach {host}:{}: {e}", hop.port))?;
            client::connect_stream(config.clone(), channel.into_stream(), ClientHandler)
                .await
                .map_err(|e| format!("SSH handshake with {host} via jump failed: {e}"))?
        }
    };

    let auth = handle
        .authenticate_password(hop.username.clone(), hop.password.clone())
        .await
        .map_err(|e| format!("authentication error on {host}: {e}"))?;
    if !auth.success() {
        return Err(format!(
            "authentication failed for {}@{host} (password rejected)",
            hop.username
        ));
    }
    Ok(handle)
}

/// Tries each candidate host in order. Returns the handle, host used and whether it was a fallback.
async fn connect_any(
    config: &Arc<client::Config>,
    via: Option<&Handle<ClientHandler>>,
    hop: &SshHopParams,
) -> Result<(Handle<ClientHandler>, String, bool), String> {
    let mut last_err = "no host configured".to_string();
    for (idx, host) in hop.hosts.iter().enumerate() {
        match connect_hop(config, via, host, hop).await {
            Ok(h) => return Ok((h, host.clone(), idx > 0)),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

async fn run_session(
    params: SshConnectParams,
    mut in_rx: UnboundedReceiver<Input>,
    out_tx: Sender<Vec<u8>>,
    status_tx: Sender<SshStatus>,
) {
    let config = Arc::new(client::Config {
        keepalive_interval: Some(Duration::from_secs(30)),
        ..Default::default()
    });

    // Keep the jump handle alive for the whole session.
    let mut jump_handle: Option<Handle<ClientHandler>> = None;
    let mut via_jump_label = None;
    if let Some(jump) = &params.jump {
        match connect_any(&config, None, jump).await {
            Ok((h, host, _)) => {
                via_jump_label = Some(format!("{host}:{}", jump.port));
                jump_handle = Some(h);
            }
            Err(e) => {
                let _ = status_tx.send(SshStatus::Failed(format!("jump host: {e}")));
                return;
            }
        }
    }

    let (handle, host, used_fallback) =
        match connect_any(&config, jump_handle.as_ref(), &params.target).await {
            Ok(v) => v,
            Err(e) => {
                let _ = status_tx.send(SshStatus::Failed(e));
                return;
            }
        };

    let mut channel = match handle.channel_open_session().await {
        Ok(c) => c,
        Err(e) => {
            let _ = status_tx.send(SshStatus::Failed(format!("cannot open channel: {e}")));
            return;
        }
    };
    if let Err(e) = channel
        .request_pty(
            true,
            "xterm-256color",
            params.cols as u32,
            params.rows as u32,
            0,
            0,
            &[],
        )
        .await
    {
        let _ = status_tx.send(SshStatus::Failed(format!("PTY request failed: {e}")));
        return;
    }
    if let Err(e) = channel.request_shell(true).await {
        let _ = status_tx.send(SshStatus::Failed(format!("shell request failed: {e}")));
        return;
    }

    let _ = status_tx.send(SshStatus::Connected {
        host: format!("{host}:{}", params.target.port),
        via_jump: via_jump_label,
        used_fallback,
    });

    let mut reason = "connection closed by remote host".to_string();
    loop {
        tokio::select! {
            msg = channel.wait() => match msg {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if out_tx.send(data.to_vec()).is_err() {
                        reason = "terminal closed".into();
                        break;
                    }
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => {
                    reason = format!("remote shell exited with status {exit_status}");
                }
                Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
                _ => {}
            },
            input = in_rx.recv() => match input {
                Some(Input::Data(bytes)) => {
                    if channel.data_bytes(bytes).await.is_err() {
                        reason = "failed to send data".into();
                        break;
                    }
                }
                Some(Input::Resize(rows, cols)) => {
                    let _ = channel.window_change(cols as u32, rows as u32, 0, 0).await;
                }
                None => {
                    reason = "session closed locally".into();
                    break;
                }
            },
        }
    }

    let _ = handle
        .disconnect(Disconnect::ByApplication, "", "en")
        .await;
    drop(jump_handle);
    let _ = status_tx.send(SshStatus::Closed(reason));
}
