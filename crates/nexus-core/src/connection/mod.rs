//! Connections that feed a terminal: a local shell now, SSH in later tasks.
//! Every kind is driven the same way, through a `ConnectionHandle`.

pub mod algorithms;
pub mod keys;
pub mod local;
pub mod ssh;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::terminal::actor::TerminalHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connecting,
    Connected { used_fallback: bool, via: Option<String> },
    /// Never connected.
    Failed { message: String },
    /// Was connected, then ended.
    Stopped { message: String },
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
}

impl ConnectionHandle {
    pub(crate) fn channel() -> (ConnectionHandle, UnboundedReceiver<ConnCommand>) {
        let (tx, rx) = unbounded_channel();
        (ConnectionHandle { tx }, rx)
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
        let _ = self.tx.send(ConnCommand::Close);
    }
}
