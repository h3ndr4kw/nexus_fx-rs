use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

use crate::models::session_models::SessionProtocol;
use crate::services::session_manager::ResolvedSshRoute;
use crate::services::ssh_client::{
    SshConnectParams, SshHopParams, SshStatus, spawn_ssh_shell,
};
use crate::services::ssh_log_service::{SshSessionLogger, strip_ansi};
use crate::services::ssh_tunnel_manager::TunnelLease;
use crate::theme::terminal_theme::TerminalPalette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalConnectionState {
    Connecting,
    Connected {
        host: String,
        via_jump: Option<String>,
        used_fallback: bool,
    },
    Disconnected {
        reason: String,
    },
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCellSpan {
    pub text: String,
    pub fg_rgb: u32,
    pub bg_rgb: u32,
    pub bold: bool,
    pub is_cursor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLineSnapshot {
    pub row_index: u16,
    pub spans: Vec<TerminalCellSpan>,
}

/// Detects whether the latest non-empty terminal output line ends with a standard shell/CLI prompt (`#`, `$`, `>`, `%`).
pub fn is_shell_prompt(raw_output: &str) -> bool {
    let cleaned = strip_ansi(raw_output);
    let Some(last_line) = cleaned
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
    else {
        return false;
    };

    if last_line.ends_with("...") || last_line.ends_with("</") {
        return false;
    }

    last_line.ends_with('#')
        || last_line.ends_with('$')
        || last_line.ends_with('>')
        || last_line.ends_with('%')
}

/// Returns ordered list of candidate hosts to try: `[primary]` or `[primary, fallback]`.
pub fn select_connect_hosts(primary: &str, fallback: Option<&str>) -> Vec<String> {
    let mut hosts = Vec::new();
    let p = primary.trim();
    if !p.is_empty() {
        hosts.push(p.to_string());
    }
    if let Some(fb) = fallback.map(str::trim)
        && !fb.is_empty()
        && fb != p
    {
        hosts.push(fb.to_string());
    }
    hosts
}

/// Attempts `connector(primary)` first; if it fails and `fallback` is configured, automatically retries `connector(fallback)`.
pub fn connect_with_fallback<T, E, F>(
    primary: &str,
    fallback: Option<&str>,
    mut connector: F,
) -> Result<(T, String, bool), E>
where
    F: FnMut(&str) -> Result<T, E>,
{
    let candidates = select_connect_hosts(primary, fallback);
    let mut last_err: Option<E> = None;
    for (idx, host) in candidates.iter().enumerate() {
        match connector(host) {
            Ok(conn) => return Ok((conn, host.clone(), idx > 0)),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.expect("at least one host candidate"))
}

pub struct TerminalBuffer {
    parser: vt100::Parser,
    rows: u16,
    cols: u16,
    login_script: Option<String>,
    login_script_executed: bool,
    pending_outbound_writes: Vec<String>,
    sent_inputs: Vec<String>,
    connection_state: TerminalConnectionState,
    logger: Option<SshSessionLogger>,
    tunnel_lease: Option<TunnelLease>,
    pty_writer: Option<Sender<Vec<u8>>>,
    pty_output_rx: Option<Receiver<Vec<u8>>>,
    ssh_status_rx: Option<Receiver<SshStatus>>,
    ssh_resize_tx: Option<Sender<(u16, u16)>>,
}

impl TerminalBuffer {
    pub fn new(
        rows: u16,
        cols: u16,
        scrollback_len: usize,
        login_script: Option<String>,
    ) -> Self {
        let normalized_script = login_script
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let safe_rows = rows.max(2);
        let safe_cols = cols.max(10);
        let nz_rows = NonZeroU16::new(safe_rows).expect("rows >= 2");
        let nz_cols = NonZeroU16::new(safe_cols).expect("cols >= 10");
        Self {
            parser: vt100::Parser::new(nz_rows, nz_cols, scrollback_len),
            rows: safe_rows,
            cols: safe_cols,
            login_script: normalized_script,
            login_script_executed: false,
            pending_outbound_writes: Vec::new(),
            sent_inputs: Vec::new(),
            connection_state: TerminalConnectionState::Connecting,
            logger: None,
            tunnel_lease: None,
            pty_writer: None,
            pty_output_rx: None,
            ssh_status_rx: None,
            ssh_resize_tx: None,
        }
    }

    /// Builds a buffer backed by a *real* connection: a local PTY for `Local` sessions, or a live
    /// `russh` password-authenticated shell (with optional jump host) for SSH sessions.
    pub fn connect_live(
        route: &ResolvedSshRoute,
        rows: u16,
        cols: u16,
        logger: Option<SshSessionLogger>,
        tunnel_lease: Option<TunnelLease>,
    ) -> Self {
        let s = &route.target_session;
        let scrollback = s.scrollback_lines.max(100) as usize;
        let mut buf = Self::new(rows, cols, scrollback, Some(s.login_script.clone()));
        buf.logger = logger;
        buf.tunnel_lease = tunnel_lease;

        if s.protocol == SessionProtocol::Local {
            match buf.spawn_local_pty() {
                Ok(()) => {
                    buf.connection_state = TerminalConnectionState::Connected {
                        host: "localhost".to_string(),
                        via_jump: None,
                        used_fallback: false,
                    };
                }
                Err(e) => buf.fail(format!("Failed to start local shell: {e}")),
            }
            return buf;
        }

        if s.host.trim().is_empty() {
            buf.fail("Host is required for SSH sessions".to_string());
            return buf;
        }

        let jump = route
            .jump_host
            .as_ref()
            .filter(|h| !h.trim().is_empty())
            .map(|jh| SshHopParams {
                hosts: select_connect_hosts(jh, route.jump_fallback_host.as_deref()),
                port: route.jump_port,
                username: route
                    .jump_username
                    .clone()
                    .filter(|u| !u.is_empty())
                    .unwrap_or_else(|| s.username.clone()),
                password: route
                    .jump_password
                    .clone()
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| s.password.clone()),
            });

        let params = SshConnectParams {
            target: SshHopParams {
                hosts: select_connect_hosts(&s.host, s.fallback_host.as_deref()),
                port: s.port,
                username: s.username.clone(),
                password: s.password.clone(),
            },
            jump,
            rows: buf.rows,
            cols: buf.cols,
        };

        let msg = format!(
            "\x1b[1;36m[NexusFX]\x1b[0m Connecting to {}@{}:{} ...\r\n",
            s.username, s.host, s.port
        );
        buf.parser.process(msg.as_bytes());

        let channels = spawn_ssh_shell(params);
        buf.pty_writer = Some(channels.writer);
        buf.pty_output_rx = Some(channels.output_rx);
        buf.ssh_status_rx = Some(channels.status_rx);
        buf.ssh_resize_tx = Some(channels.resize);
        buf
    }

    fn fail(&mut self, message: String) {
        let text = format!("\x1b[1;31m[NexusFX] {message}\x1b[0m\r\n");
        self.parser.process(text.as_bytes());
        self.connection_state = TerminalConnectionState::Error(message);
    }

    fn poll_ssh_status(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.ssh_status_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                SshStatus::Connected {
                    host,
                    via_jump,
                    used_fallback,
                } => {
                    self.connection_state = TerminalConnectionState::Connected {
                        host,
                        via_jump,
                        used_fallback,
                    };
                }
                SshStatus::Failed(msg) => {
                    self.pty_writer = None;
                    self.fail(msg);
                }
                SshStatus::Closed(reason) => {
                    self.pty_writer = None;
                    let text = format!("\r\n\x1b[1;33m[NexusFX] Disconnected: {reason}\x1b[0m\r\n");
                    self.parser.process(text.as_bytes());
                    self.connection_state = TerminalConnectionState::Disconnected { reason };
                }
            }
        }
    }

    pub fn from_route(
        route: &ResolvedSshRoute,
        rows: u16,
        cols: u16,
        logger: Option<SshSessionLogger>,
        tunnel_lease: Option<TunnelLease>,
    ) -> Self {
        let s = &route.target_session;
        let scrollback = s.scrollback_lines.max(100) as usize;
        let mut buf = Self::new(rows, cols, scrollback, Some(s.login_script.clone()));
        buf.logger = logger;
        buf.tunnel_lease = tunnel_lease;

        if s.protocol == SessionProtocol::Local {
            buf.connection_state = TerminalConnectionState::Connected {
                host: "localhost".to_string(),
                via_jump: None,
                used_fallback: false,
            };
            buf.feed_bytes(
                format!(
                    "\x1b[1;36m[NexusFX Local Terminal]\x1b[0m Session '{}' ready.\r\nPS C:\\Users\\nexus> ",
                    s.name
                )
                .as_bytes(),
            );
        } else {
            let via_jump = route.jump_host.clone().filter(|j| !j.trim().is_empty());
            buf.connection_state = TerminalConnectionState::Connected {
                host: format!("{}:{}", s.host, s.port),
                via_jump: via_jump.clone(),
                used_fallback: false,
            };
            let route_banner = if let Some(jh) = via_jump {
                format!(
                    "\x1b[1;32m[NexusFX SSH]\x1b[0m Connected to {}@{}:{} via Jump Host {}:{} ({:?})\r\n{}@{}:~# ",
                    s.username, s.host, s.port, jh, route.jump_port, s.tunnel_mode, s.username, s.name
                )
            } else {
                format!(
                    "\x1b[1;32m[NexusFX SSH]\x1b[0m Connected to {}@{}:{}\r\n{}@{}:~# ",
                    s.username, s.host, s.port, s.username, s.name
                )
            };
            buf.feed_bytes(route_banner.as_bytes());
        }

        buf
    }

    /// Spawns a real OS local shell (`powershell.exe` on Windows, `$SHELL` or `/bin/sh` on Unix) via `portable-pty`.
    pub fn spawn_local_pty(&mut self) -> anyhow::Result<()> {
        let pty_system = native_pty_system();
        let pair = pty_system.openpty(PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;

        let shell = if cfg!(windows) {
            "powershell.exe".to_string()
        } else {
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
        };
        let cmd = CommandBuilder::new(shell);
        let _child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;

        let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>();

        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if out_tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });

        thread::spawn(move || {
            while let Ok(bytes) = in_rx.recv() {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
        });

        self.pty_writer = Some(in_tx);
        self.pty_output_rx = Some(out_rx);
        Ok(())
    }

    /// Polls any newly arrived bytes from an active local PTY or SSH channel.
    pub fn poll_async_output(&mut self) -> usize {
        // Drain output first so data sent right before a close is not lost.
        let mut chunks = Vec::new();
        if let Some(rx) = &self.pty_output_rx {
            while let Ok(chunk) = rx.try_recv() {
                chunks.push(chunk);
            }
        }
        let count = chunks.len();
        for chunk in chunks {
            self.feed_bytes(&chunk);
        }
        self.poll_ssh_status();
        count
    }

    /// Feeds raw bytes into the `vt100` parser, logs stripped text if logging is enabled,
    /// and executes the one-shot `login_script` if the first shell prompt is detected.
    pub fn feed_bytes(&mut self, bytes: &[u8]) -> Option<String> {
        self.parser.process(bytes);

        if let Some(logger) = &mut self.logger {
            let text = String::from_utf8_lossy(bytes);
            let _ = logger.write_raw_output(&text);
        }

        if !self.login_script_executed
            && let Some(script) = self.login_script.clone()
            && is_shell_prompt(&self.contents())
        {
            self.login_script_executed = true;
            let cmd = format!("{}\n", script.trim_end_matches(['\r', '\n']));
            self.send_input(&cmd);
            return Some(cmd);
        }

        None
    }

    pub fn send_input(&mut self, data: &str) {
        self.sent_inputs.push(data.to_string());
        self.pending_outbound_writes.push(data.to_string());
        if let Some(tx) = &self.pty_writer {
            let _ = tx.send(data.as_bytes().to_vec());
        }
    }

    pub fn send_line(&mut self, command: &str) {
        let formatted = format!("{}\n", command.trim_end_matches(['\r', '\n']));
        self.send_input(&formatted);
        // Echo to the local buffer when running in simulated/session-preview mode (no live PTY attached)
        if self.pty_writer.is_none() {
            let echo = format!("{}\r\n", command.trim_end_matches(['\r', '\n']));
            self.parser.process(echo.as_bytes());
        }
    }

    pub fn take_pending_outbound_writes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_outbound_writes)
    }

    pub fn sent_inputs(&self) -> &[String] {
        &self.sent_inputs
    }

    pub fn login_script_executed(&self) -> bool {
        self.login_script_executed
    }

    pub fn connection_state(&self) -> &TerminalConnectionState {
        &self.connection_state
    }

    pub fn set_connection_state(&mut self, state: TerminalConnectionState) {
        self.connection_state = state;
    }

    pub fn tunnel_lease(&self) -> Option<&TunnelLease> {
        self.tunnel_lease.as_ref()
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        self.rows = rows.max(2);
        self.cols = cols.max(10);
        let nz_rows = NonZeroU16::new(self.rows).expect("rows >= 2");
        let nz_cols = NonZeroU16::new(self.cols).expect("cols >= 10");
        self.parser.screen_mut().set_size(nz_rows, nz_cols);
        if let Some(tx) = &self.ssh_resize_tx {
            let _ = tx.send((self.rows, self.cols));
        }
    }

    pub fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn cursor_position(&self) -> (u16, u16) {
        self.parser.screen().cursor_position()
    }

    pub fn scrollback(&self) -> usize {
        self.parser.screen().scrollback()
    }

    pub fn set_scrollback(&mut self, offset: usize) {
        self.parser.screen_mut().set_scrollback(offset);
    }

    pub fn contents(&self) -> String {
        self.parser.screen().contents()
    }

    pub fn visible_lines(&self) -> Vec<String> {
        let screen = self.parser.screen();
        let (nz_rows, nz_cols) = screen.size();
        let rows = nz_rows.get();
        let cols = nz_cols.get();
        let mut lines = Vec::with_capacity(rows as usize);
        for r in 0..rows {
            let mut row_str = String::new();
            for c in 0..cols {
                if let Some(cell) = screen.cell(r, c) {
                    let s = cell.contents();
                    if s.is_empty() {
                        row_str.push(' ');
                    } else {
                        row_str.push_str(s);
                    }
                } else {
                    row_str.push(' ');
                }
            }
            lines.push(row_str.trim_end().to_string());
        }
        lines
    }

    pub fn snapshot_lines(&self, palette: TerminalPalette) -> Vec<TerminalLineSnapshot> {
        let screen = self.parser.screen();
        let (nz_rows, nz_cols) = screen.size();
        let rows = nz_rows.get();
        let cols = nz_cols.get();
        let (cur_r, cur_c) = screen.cursor_position();
        let show_cursor = screen.scrollback() == 0 && !screen.hide_cursor();

        let mut snapshots = Vec::with_capacity(rows as usize);
        for r in 0..rows {
            let mut spans: Vec<TerminalCellSpan> = Vec::new();
            for c in 0..cols {
                let is_cursor = show_cursor && r == cur_r && c == cur_c;
                let (ch, fg, bg, bold) = if let Some(cell) = screen.cell(r, c) {
                    let raw = cell.contents();
                    let text = if raw.is_empty() {
                        " ".to_string()
                    } else {
                        raw.to_string()
                    };
                    let mut fg_rgb = palette.resolve_vt_color(cell.fgcolor(), true);
                    let mut bg_rgb = palette.resolve_vt_color(cell.bgcolor(), false);
                    if cell.inverse() {
                        std::mem::swap(&mut fg_rgb, &mut bg_rgb);
                    }
                    if is_cursor {
                        bg_rgb = palette.cursor;
                        fg_rgb = palette.background;
                    }
                    (text, fg_rgb, bg_rgb, cell.bold())
                } else {
                    (
                        " ".to_string(),
                        palette.foreground,
                        palette.background,
                        false,
                    )
                };

                if let Some(last) = spans.last_mut()
                    && last.fg_rgb == fg
                    && last.bg_rgb == bg
                    && last.bold == bold
                    && !last.is_cursor
                    && !is_cursor
                {
                    last.text.push_str(&ch);
                } else {
                    spans.push(TerminalCellSpan {
                        text: ch,
                        fg_rgb: fg,
                        bg_rgb: bg,
                        bold,
                        is_cursor,
                    });
                }
            }
            snapshots.push(TerminalLineSnapshot {
                row_index: r,
                spans,
            });
        }
        snapshots
    }
}

#[derive(Clone)]
pub struct TerminalSessionHandle {
    inner: Arc<Mutex<TerminalBuffer>>,
}

impl std::fmt::Debug for TerminalSessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalSessionHandle").finish()
    }
}

impl PartialEq for TerminalSessionHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl TerminalSessionHandle {
    pub fn new(buffer: TerminalBuffer) -> Self {
        Self {
            inner: Arc::new(Mutex::new(buffer)),
        }
    }

    pub fn with_lock<R>(&self, f: impl FnOnce(&mut TerminalBuffer) -> R) -> R {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&mut guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::app_theme::AppThemeType;
    use crate::theme::terminal_theme::NexusTerminalThemeMode;

    #[test]
    fn vt100_buffer_parses_ansi_colors_cursor_and_snapshot_spans() {
        let mut buf = TerminalBuffer::new(24, 80, 1000, None);
        buf.feed_bytes(b"\x1b[1;32mONLINE\x1b[0m node-01\r\nroot@node-01:~# ");

        assert_eq!(buf.cursor_position(), (1, 16));
        let lines = buf.visible_lines();
        assert_eq!(lines[0], "ONLINE node-01");
        assert_eq!(lines[1], "root@node-01:~#");

        let app_pal = AppThemeType::Antigravity.palette();
        let term_pal = NexusTerminalThemeMode::MatchAppTheme.terminal_palette(app_pal);
        let snaps = buf.snapshot_lines(term_pal);
        assert_eq!(snaps.len(), 24);
        assert_eq!(snaps[0].spans[0].text, "ONLINE");
        assert!(snaps[0].spans[0].bold);
        assert_eq!(snaps[0].spans[0].fg_rgb, app_pal.success_color);
    }

    #[test]
    fn shell_prompt_detection_and_one_shot_login_script_execution() {
        assert!(is_shell_prompt("Welcome\r\nroot@core-1:~# "));
        assert!(is_shell_prompt("ubuntu@web:~$ "));
        assert!(is_shell_prompt("PS C:\\Dev\\projects> "));
        assert!(is_shell_prompt("switch-01% "));
        assert!(!is_shell_prompt("Connecting to 10.0.0.1..."));

        let mut buf = TerminalBuffer::new(
            24,
            80,
            500,
            Some("export TERM=xterm-256color && uptime".to_string()),
        );
        // Banner without prompt should not trigger login_script
        assert!(buf.feed_bytes(b"Authenticating with public key...\r\n").is_none());
        assert!(!buf.login_script_executed());

        // First prompt triggers login_script exactly once
        let triggered = buf.feed_bytes(b"Last login: Mon Oct 30\r\nadmin@core-router:~$ ");
        assert_eq!(
            triggered.as_deref(),
            Some("export TERM=xterm-256color && uptime\n")
        );
        assert!(buf.login_script_executed());
        assert_eq!(
            buf.sent_inputs(),
            &["export TERM=xterm-256color && uptime\n".to_string()]
        );

        // Subsequent prompts must NOT re-trigger login_script
        assert!(buf.feed_bytes(b"\r\nadmin@core-router:~$ ").is_none());
        assert_eq!(buf.sent_inputs().len(), 1);
    }

    #[test]
    fn connect_with_fallback_retries_secondary_host_on_primary_failure() {
        let hosts = select_connect_hosts("10.0.0.1", Some("10.0.0.2"));
        assert_eq!(hosts, vec!["10.0.0.1".to_string(), "10.0.0.2".to_string()]);

        let mut tried = Vec::new();
        let res = connect_with_fallback("10.0.0.1", Some("10.0.0.2"), |host| {
            tried.push(host.to_string());
            if host == "10.0.0.1" {
                Err("primary timed out")
            } else {
                Ok("session_established")
            }
        });

        let (conn, connected_host, used_fallback) = res.expect("fallback should succeed");
        assert_eq!(conn, "session_established");
        assert_eq!(connected_host, "10.0.0.2");
        assert!(used_fallback);
        assert_eq!(tried, vec!["10.0.0.1", "10.0.0.2"]);
    }
}
