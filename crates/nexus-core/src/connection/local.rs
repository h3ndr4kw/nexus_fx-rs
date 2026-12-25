//! A local shell on a Windows pseudo console (ConPTY), as in the Dart
//! `LocalPty` / `_connectLocalPty`; on other systems on a Unix pty.

use std::path::{Path, PathBuf};
use std::io::{Read, Write};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, PtySystem, native_pty_system};
use regex::Regex;

use super::end::SessionEnd;
use super::{ConnCommand, ConnectionHandle, ConnectionIo, ConnectionStatus};

/// The local shell when the setting is empty (Dart `windowsDefaultShell`).
#[cfg(windows)]
const DEFAULT_SHELL: &str = r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe";
/// The local shell when the setting is empty: the user's login shell.
#[cfg(not(windows))]
const DEFAULT_SHELL: &str = "$SHELL";
/// Time for the console to hand over its last output after the shell exits.
const EXIT_FLUSH: Duration = Duration::from_millis(150);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
}

/// Replaces `%NAME%` with the environment variable, ignoring case as
/// Windows does. Unknown names are left as typed.
fn expand_environment(path: &str, env: &dyn Fn(&str) -> Option<String>) -> String {
    static VAR: OnceLock<Regex> = OnceLock::new();
    let var = VAR.get_or_init(|| Regex::new(r"%([^%\\/]+)%").expect("valid regex"));
    var.replace_all(path, |c: &regex::Captures| {
        let name = &c[1];
        env(name)
            .or_else(|| env(&name.to_uppercase()))
            .unwrap_or_else(|| c[0].to_string())
    })
    .into_owned()
}

/// What an empty "Local shell" setting means, as Settings shows it (Dart
/// `platformDefaultShell`).
pub fn default_local_shell() -> &'static str {
    DEFAULT_SHELL
}

/// The line under the Local shell field in Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellNote {
    pub text: String,
    /// The setting is a path with nothing there: the line is an error.
    pub missing: bool,
}

/// Dart `_buildLocalShellRow`: what new local tabs will start. `exists` is
/// asked about a path after `%VAR%` was expanded; a bare name (`cmd.exe`,
/// `wsl.exe`) resolves through PATH and is never looked for.
pub fn local_shell_note(
    setting: &str,
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&str) -> bool,
) -> ShellNote {
    let typed = setting.trim();
    if typed.is_empty() {
        return ShellNote { text: format!("Using {DEFAULT_SHELL}  (default)"), missing: false };
    }
    let expanded = expand_environment(typed, env);
    let looks_like_path = expanded.contains(['\\', '/']);
    if looks_like_path && !exists(&expanded) {
        return ShellNote {
            text: format!("Not found: {expanded}. New local tabs fall back to the default."),
            missing: true,
        };
    }
    ShellNote { text: format!("New local tabs start {expanded}"), missing: false }
}

/// `-NoLogo` for PowerShell, nothing for other shells.
fn shell_arguments(program: &str) -> Vec<String> {
    let name = program.rsplit(['\\', '/']).next().unwrap_or(program).to_lowercase();
    if name == "powershell.exe" || name == "pwsh.exe" {
        vec!["-NoLogo".to_string()]
    } else {
        Vec::new()
    }
}

/// Shells to try: the Settings value first (one executable path, with
/// `%VAR%` expanded), then the defaults of the system (PowerShell; `$SHELL`,
/// bash and sh elsewhere), without duplicates.
pub fn local_shell_candidates(
    setting: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Vec<ShellCommand> {
    let custom = expand_environment(setting.trim(), env);
    let mut out: Vec<ShellCommand> = Vec::new();
    let mut push = |program: String| {
        if !out.iter().any(|c| c.program.eq_ignore_ascii_case(&program)) {
            let args = shell_arguments(&program);
            out.push(ShellCommand { program, args });
        }
    };
    if !custom.is_empty() {
        push(custom);
    }
    #[cfg(windows)]
    {
        push(expand_environment(DEFAULT_SHELL, env));
        push("powershell.exe".to_string());
    }
    #[cfg(not(windows))]
    {
        if let Some(shell) = env("SHELL").filter(|s| !s.trim().is_empty()) {
            push(shell);
        }
        push("/bin/bash".to_string());
        push("/bin/sh".to_string());
    }
    out
}

/// Enter is CR on a terminal; pasted LF and CRLF line breaks become CR.
fn to_console_input(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                out.push(b'\r');
                i += 2;
                continue;
            }
            b'\n' => out.push(b'\r'),
            b => out.push(b),
        }
        i += 1;
    }
    out
}

/// Starts the local shell from the Settings value and the real environment.
pub fn spawn_local(setting: &str, size: (u16, u16), io: ConnectionIo) -> ConnectionHandle {
    spawn_local_in(setting, None, size, io)
}

/// [`spawn_local`] with the shell started in `dir`.
pub fn spawn_local_in(setting: &str, dir: Option<PathBuf>, size: (u16, u16), io: ConnectionIo) -> ConnectionHandle {
    let candidates = local_shell_candidates(setting, &|name| std::env::var(name).ok());
    spawn_local_in_with(candidates, dir, size, io)
}

/// Starts the first candidate that runs, reporting `Connecting`, then
/// `Connected` or `Failed`, and `Stopped` when the shell exits.
pub fn spawn_local_with(
    candidates: Vec<ShellCommand>,
    size: (u16, u16),
    io: ConnectionIo,
) -> ConnectionHandle {
    spawn_local_in_with(candidates, None, size, io)
}

pub fn spawn_local_in_with(
    candidates: Vec<ShellCommand>,
    dir: Option<PathBuf>,
    size: (u16, u16),
    io: ConnectionIo,
) -> ConnectionHandle {
    let (handle, commands) = ConnectionHandle::channel();
    let exit_tx = handle.sender();
    let shell_pid = handle.shell_cell();
    let _ = io.status.send(ConnectionStatus::Connecting);
    thread::Builder::new()
        .name("nexus-local-shell".into())
        .spawn(move || run(candidates, dir, size, io, commands, exit_tx, &shell_pid))
        .expect("could not start the local shell thread");
    handle
}

type Started = (Box<dyn MasterPty + Send>, Box<dyn Child + Send + Sync>);

fn start_one(pty: &dyn PtySystem, shell: &ShellCommand, dir: Option<&Path>, cols: u16, rows: u16) -> anyhow::Result<Started> {
    let pair = pty.openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })?;
    let mut cmd = CommandBuilder::new(&shell.program);
    cmd.args(&shell.args);
    // An app started from the desktop has no TERM to hand on.
    #[cfg(not(windows))]
    cmd.env("TERM", "xterm-256color");
    if let Some(dir) = dir {
        cmd.cwd(dir);
    }
    let child = pair.slave.spawn_command(cmd)?;
    drop(pair.slave);
    Ok((pair.master, child))
}

fn run(
    candidates: Vec<ShellCommand>,
    dir: Option<PathBuf>,
    size: (u16, u16),
    io: ConnectionIo,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<ConnCommand>,
    exit_tx: tokio::sync::mpsc::UnboundedSender<ConnCommand>,
    shell_pid: &AtomicU32,
) {
    let (cols, rows) = (size.0.max(1), size.1.max(1));
    let pty = native_pty_system();
    let mut last_error = String::from("no shell found");
    let mut failed_shell: Option<String> = None;
    let mut started: Option<(String, Started)> = None;
    for shell in &candidates {
        match start_one(pty.as_ref(), shell, dir.as_deref(), cols, rows) {
            Ok(s) => {
                started = Some((shell.program.clone(), s));
                break;
            }
            Err(e) => {
                last_error = e.to_string();
                failed_shell.get_or_insert_with(|| shell.program.clone());
            }
        }
    }

    let Some((program, (master, mut child))) = started else {
        io.terminal
            .feed_blocking(format!("\r\nFailed to start local shell: {last_error}\r\n").into_bytes());
        let _ = io.status.send(ConnectionStatus::Failed {
            message: format!("Failed to start local shell: {last_error}"),
        });
        return;
    };

    if let Some(failed) = &failed_shell {
        // Say why this isn't the shell picked in Settings.
        io.terminal.feed_blocking(
            format!(
                "[Could not start {failed} ({last_error}); started {program} instead. \
                 Check Settings > Local Terminal.]\r\n"
            )
            .into_bytes(),
        );
    }
    shell_pid.store(child.process_id().unwrap_or(0), Ordering::Release);
    let _ = io.status.send(ConnectionStatus::Connected {
        used_fallback: failed_shell.is_some(),
        via: None,
    });

    if let Ok(mut reader) = master.try_clone_reader() {
        let terminal = io.terminal.clone();
        let _ = thread::Builder::new().name("nexus-local-read".into()).spawn(move || {
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => terminal.feed_blocking(buf[..n].to_vec()),
                }
            }
        });
    }

    let mut killer = child.clone_killer();
    let _ = thread::Builder::new().name("nexus-local-wait".into()).spawn(move || {
        let code = child.wait().map(|s| s.exit_code()).unwrap_or(1);
        let _ = exit_tx.send(ConnCommand::Exited(code));
    });

    let mut writer = master.take_writer().ok();
    let mut last_size = (cols, rows);
    while let Some(command) = commands.blocking_recv() {
        match command {
            ConnCommand::Send(bytes) => {
                if let Some(w) = writer.as_mut() {
                    let _ = w.write_all(&to_console_input(&bytes)).and_then(|_| w.flush());
                }
            }
            ConnCommand::Resize(c, r) => {
                if (c, r) != last_size {
                    last_size = (c, r);
                    let _ = master.resize(PtySize { rows: r, cols: c, pixel_width: 0, pixel_height: 0 });
                }
            }
            ConnCommand::Close => {
                let _ = killer.kill();
            }
            ConnCommand::Exited(code) => {
                shell_pid.store(0, Ordering::Release);
                // Let the console hand over its last output. Dart prints no line
                // of its own here: the overlay says how the shell ended.
                thread::sleep(EXIT_FLUSH);
                let _ = io.status.send(ConnectionStatus::Stopped { end: SessionEnd::exited(code as i32) });
                break;
            }
        }
    }
    // Closing the console ends the reader thread.
    drop(writer);
    drop(master);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::ConnectionStatus;
    use crate::settings::TerminalThemeMode;
    use crate::terminal::actor::{TerminalConfig, TerminalHandle, spawn_terminal};
    use crate::terminal::engine::TextScope;
    use crate::terminal::theme::builtin_colors;
    use std::time::Duration;
    use tokio::sync::mpsc::UnboundedReceiver;

    fn env(name: &str) -> Option<String> {
        match name {
            "SystemRoot" | "SYSTEMROOT" => Some(r"C:\Windows".into()),
            "TOOLS" => Some(r"D:\tools".into()),
            _ => None,
        }
    }

    #[cfg(windows)]
    #[test]
    fn empty_setting_gives_the_two_powershell_candidates() {
        let c = local_shell_candidates("", &env);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].program, r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        assert_eq!(c[0].args, ["-NoLogo"]);
        assert_eq!(c[1].program, "powershell.exe");
        assert_eq!(c[1].args, ["-NoLogo"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_setting_comes_first_with_percent_variables_expanded() {
        let c = local_shell_candidates(r"%TOOLS%\pwsh.exe", &env);
        assert_eq!(c[0].program, r"D:\tools\pwsh.exe");
        assert_eq!(c[0].args, ["-NoLogo"]);
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn the_setting_is_one_path_even_with_spaces_and_other_shells_get_no_arguments() {
        let c = local_shell_candidates(r"C:\Program Files\Git\bin\bash.exe", &env);
        assert_eq!(c[0].program, r"C:\Program Files\Git\bin\bash.exe");
        assert!(c[0].args.is_empty());
        let c = local_shell_candidates("  cmd.exe  ", &env);
        assert_eq!(c[0].program, "cmd.exe");
        assert!(c[0].args.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn variables_ignore_case_unknown_ones_stay_and_duplicates_are_dropped() {
        let c = local_shell_candidates(
            r"%systemroot%\System32\WindowsPowerShell\v1.0\POWERSHELL.EXE",
            &env,
        );
        assert_eq!(c.len(), 2, "same shell as the first default, ignoring case");
        assert_eq!(c[0].program, r"C:\Windows\System32\WindowsPowerShell\v1.0\POWERSHELL.EXE");
        let c = local_shell_candidates(r"%NOPE%\x.exe", &env);
        assert_eq!(c[0].program, r"%NOPE%\x.exe");
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_the_login_shell_is_the_default_then_bash_and_sh() {
        let programs = |setting: &str, shell: Option<&str>| {
            let env = |name: &str| (name == "SHELL").then(|| shell.map(str::to_string)).flatten();
            local_shell_candidates(setting, &env).into_iter().map(|c| c.program).collect::<Vec<_>>()
        };
        assert_eq!(programs("", Some("/usr/bin/zsh")), ["/usr/bin/zsh", "/bin/bash", "/bin/sh"]);
        assert_eq!(programs("", Some("/bin/bash")), ["/bin/bash", "/bin/sh"]);
        assert_eq!(programs("", None), ["/bin/bash", "/bin/sh"]);
        assert_eq!(programs("fish", Some("/bin/bash")), ["fish", "/bin/bash", "/bin/sh"]);
        assert_eq!(local_shell_note("", &env, &|_| false).text, "Using $SHELL  (default)");
    }

    #[test]
    fn line_feeds_become_carriage_returns() {
        assert_eq!(to_console_input(b"echo a\r\necho b\n"), b"echo a\recho b\r");
        assert_eq!(to_console_input(b"\x1b[A"), b"\x1b[A");
    }

    struct Session {
        term: TerminalHandle,
        status: UnboundedReceiver<ConnectionStatus>,
        conn: ConnectionHandle,
    }

    /// Like the Workspace, forwards the terminal's replies (ConPTY asks for
    /// the cursor position before it prints anything) to the connection.
    fn start(candidates: Vec<ShellCommand>) -> Session {
        let (term, mut replies) = spawn_terminal(TerminalConfig {
            cols: 100,
            rows: 30,
            scrollback_lines: 2000,
            colors: builtin_colors(TerminalThemeMode::AntigravityDark).unwrap(),
        });
        let (tx, status) = tokio::sync::mpsc::unbounded_channel();
        let conn = spawn_local_with(
            candidates,
            (100, 30),
            ConnectionIo { terminal: term.clone(), status: tx },
        );
        let pump = conn.clone();
        tokio::spawn(async move {
            while let Some(bytes) = replies.recv().await {
                pump.send(bytes);
            }
        });
        Session { term, status, conn }
    }

    #[cfg(windows)]
    const TEST_SHELL: &str = "cmd.exe";
    #[cfg(not(windows))]
    const TEST_SHELL: &str = "/bin/sh";

    fn cmd() -> Vec<ShellCommand> {
        vec![ShellCommand { program: TEST_SHELL.into(), args: vec![] }]
    }

    async fn next_status(s: &mut Session) -> ConnectionStatus {
        tokio::time::timeout(Duration::from_secs(15), s.status.recv())
            .await
            .expect("no status within 15 s")
            .expect("status channel closed")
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

    #[tokio::test]
    async fn a_local_shell_runs_a_command_and_reports_its_exit() {
        let mut s = start(cmd());
        assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
        assert_eq!(
            next_status(&mut s).await,
            ConnectionStatus::Connected { used_fallback: false, via: None }
        );
        s.conn.send(b"echo nexus-local-ok\n".to_vec());
        wait_for_text(&s, "nexus-local-ok").await;
        s.conn.send(b"exit 3\n".to_vec());
        match next_status(&mut s).await {
            ConnectionStatus::Stopped { end } => assert_eq!(end.badge(), "Exit status (3)"),
            other => panic!("expected Stopped, got {other:?}"),
        }
        // Dart prints no line of its own; the overlay says it.
        let text = wait_for_text(&s, "nexus-local-ok").await;
        assert!(!text.contains("Process terminated"), "{text}");
    }

    #[tokio::test]
    async fn a_running_shell_tells_its_pid() {
        let mut s = start(cmd());
        assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
        assert!(matches!(next_status(&mut s).await, ConnectionStatus::Connected { .. }));
        let pid = s.conn.shell_pid().expect("the shell's PID");
        assert_ne!(pid, std::process::id());
        s.conn.send(b"exit\n".to_vec());
        assert!(matches!(next_status(&mut s).await, ConnectionStatus::Stopped { .. }));
        assert_eq!(s.conn.shell_pid(), None);
        // A handle with no shell behind it, as every SSH one.
        assert_eq!(ConnectionHandle::channel().0.shell_pid(), None);
    }

    #[tokio::test]
    async fn pasted_line_breaks_run_each_line() {
        let mut s = start(cmd());
        next_status(&mut s).await;
        next_status(&mut s).await;
        s.conn.send(b"echo first-line\r\necho second-line\n".to_vec());
        wait_for_text(&s, "second-line").await;
        let text = wait_for_text(&s, "first-line").await;
        assert!(text.matches("first-line").count() >= 2, "command echoed and its output:\n{text}");
        s.conn.close();
    }

    #[tokio::test]
    async fn resize_is_applied_and_zero_is_ignored() {
        let mut s = start(cmd());
        next_status(&mut s).await;
        next_status(&mut s).await;
        s.conn.resize(120, 30);
        s.conn.resize(0, 0);
        tokio::time::sleep(Duration::from_millis(300)).await;
        #[cfg(windows)]
        let (ask, answer) = (&b"mode con\n"[..], "Columns");
        #[cfg(not(windows))]
        let (ask, answer) = (&b"stty size\n"[..], "30 120");
        s.conn.send(ask.to_vec());
        let text = wait_for_text(&s, answer).await;
        assert!(text.contains("120"), "size after resize:\n{text}");
        s.conn.close();
    }

    #[tokio::test]
    async fn a_shell_that_cannot_start_reports_failed() {
        let mut s = start(vec![ShellCommand { program: r"C:\no\such\shell.exe".into(), args: vec![] }]);
        assert_eq!(next_status(&mut s).await, ConnectionStatus::Connecting);
        match next_status(&mut s).await {
            ConnectionStatus::Failed { .. } => {}
            other => panic!("expected Failed, got {other:?}"),
        }
        wait_for_text(&s, "Failed to start local shell:").await;
    }

    #[tokio::test]
    async fn a_broken_first_choice_falls_back_and_says_why() {
        let mut candidates = vec![ShellCommand { program: r"C:\no\such\shell.exe".into(), args: vec![] }];
        candidates.extend(cmd());
        let mut s = start(candidates);
        next_status(&mut s).await;
        assert_eq!(
            next_status(&mut s).await,
            ConnectionStatus::Connected { used_fallback: true, via: None }
        );
        let text = wait_for_text(&s, "Check Settings > Local Terminal.]").await;
        assert!(text.contains(r"[Could not start C:\no\such\shell.exe"), "{text}");
        assert!(text.contains(&format!("started {TEST_SHELL} instead")), "{text}");
        s.conn.close();
    }

    #[tokio::test]
    async fn close_ends_the_shell() {
        let mut s = start(cmd());
        next_status(&mut s).await;
        next_status(&mut s).await;
        s.conn.close();
        match next_status(&mut s).await {
            ConnectionStatus::Stopped { .. } => {}
            other => panic!("expected Stopped after close, got {other:?}"),
        }
        s.conn.send(b"echo after-close\n".to_vec());
        s.conn.resize(80, 24);
    }

    // Settings > Local Terminal (`_buildLocalShellRow`).
    #[cfg(windows)]
    #[test]
    fn the_shell_note_follows_the_setting() {
        let env = |name: &str| (name == "TOOLS").then(|| r"D:\t".to_string());
        let nowhere = |_: &str| false;
        let everywhere = |_: &str| true;
        assert_eq!(default_local_shell(), r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe");
        let default = ShellNote {
            text: r"Using %SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe  (default)".into(),
            missing: false,
        };
        assert_eq!(local_shell_note("", &env, &nowhere), default);
        assert_eq!(local_shell_note("   ", &env, &nowhere), default);
        // A bare name resolves through PATH: it is never looked for.
        assert_eq!(
            local_shell_note("cmd.exe", &env, &nowhere),
            ShellNote { text: "New local tabs start cmd.exe".into(), missing: false }
        );
        assert_eq!(
            local_shell_note(r"%TOOLS%\pwsh.exe", &env, &everywhere),
            ShellNote { text: r"New local tabs start D:\t\pwsh.exe".into(), missing: false }
        );
        assert_eq!(
            local_shell_note(r"  C:\bin\sh.exe  ", &env, &everywhere).text,
            r"New local tabs start C:\bin\sh.exe"
        );
        assert_eq!(
            local_shell_note(r"C:\nope\sh.exe", &env, &nowhere),
            ShellNote {
                text: r"Not found: C:\nope\sh.exe. New local tabs fall back to the default.".into(),
                missing: true
            }
        );
        // An unknown variable stays as typed, and such a path does not exist.
        assert_eq!(
            local_shell_note(r"%NOPE%\x.exe", &env, &nowhere),
            ShellNote {
                text: r"Not found: %NOPE%\x.exe. New local tabs fall back to the default.".into(),
                missing: true
            }
        );
        assert!(local_shell_note("tools/sh.exe", &env, &nowhere).missing);
        // The path that is looked for is the expanded one.
        let asked = std::cell::RefCell::new(Vec::new());
        let record = |path: &str| {
            asked.borrow_mut().push(path.to_string());
            true
        };
        local_shell_note(r"%tools%\pwsh.exe", &env, &record);
        assert_eq!(*asked.borrow(), vec![r"D:\t\pwsh.exe".to_string()]);
    }

}
