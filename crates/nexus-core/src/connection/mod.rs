//! Connections that feed a terminal: a local shell now, SSH in later tasks.
//! Every kind is driven the same way, through a `ConnectionHandle`.

pub mod algorithms;
pub mod end;
pub mod keys;
pub mod local;
pub mod ssh;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;

use crate::terminal::actor::TerminalHandle;

use end::SessionEnd;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connecting,
    Connected { used_fallback: bool, via: Option<String> },
    /// Never connected. `message` is what Dart's `connectFailure` holds: the
    /// red lines of the attempt, one per line, or `Could not connect to <host>.`
    Failed { message: String },
    /// Was connected, then ended; `end` says how.
    Stopped { end: SessionEnd },
}

/// What a connection writes to: the terminal it feeds and a status channel.
pub struct ConnectionIo {
    pub terminal: TerminalHandle,
    pub status: UnboundedSender<ConnectionStatus>,
}

pub(crate) enum ConnCommand {
    Send(Vec<u8>),
    Resize(u16, u16),
    Close,
    /// The local shell process exited with this code.
    Exited(u32),
}

/// Controls one connection. Safe to use after the connection ended: calls
/// then do nothing.
#[derive(Clone)]
pub struct ConnectionHandle {
    tx: UnboundedSender<ConnCommand>,
    /// Turns `true` on `close`; a pending host-key question watches it. When
    /// every handle is dropped the sender goes too, which also cancels.
    cancel: Arc<watch::Sender<bool>>,
    /// The PID of the local shell while it runs, else 0.
    shell: Arc<AtomicU32>,
}

impl ConnectionHandle {
    pub(crate) fn channel() -> (ConnectionHandle, UnboundedReceiver<ConnCommand>) {
        let (tx, rx) = unbounded_channel();
        let (cancel, _) = watch::channel(false);
        (ConnectionHandle { tx, cancel: Arc::new(cancel), shell: Arc::default() }, rx)
    }

    /// Where a local connection keeps its shell's PID (0: none).
    pub(crate) fn shell_cell(&self) -> Arc<AtomicU32> {
        self.shell.clone()
    }

    /// The PID of the local shell while it runs; always `None` over SSH.
    pub fn shell_pid(&self) -> Option<u32> {
        Some(self.shell.load(Ordering::Acquire)).filter(|&pid| pid != 0)
    }

    /// The signal `close` sets, for host-key questions of this connection.
    pub(crate) fn cancel_signal(&self) -> watch::Receiver<bool> {
        self.cancel.subscribe()
    }

    pub(crate) fn sender(&self) -> UnboundedSender<ConnCommand> {
        self.tx.clone()
    }

    /// Bytes typed or pasted by the user, or produced by the terminal.
    pub fn send(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.tx.send(ConnCommand::Send(bytes));
        }
    }

    /// New terminal size in cells. Zero sizes are ignored, as in the Dart app.
    pub fn resize(&self, cols: u16, rows: u16) {
        if cols > 0 && rows > 0 {
            let _ = self.tx.send(ConnCommand::Resize(cols, rows));
        }
    }

    pub fn close(&self) {
        self.cancel.send_replace(true);
        let _ = self.tx.send(ConnCommand::Close);
    }
}
