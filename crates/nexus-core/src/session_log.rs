//! Terminal output of one session appended to a log file, ported from the
//! Dart `SshSessionLogger` / `SshLogService`.
//!
//! Writes never touch the disk directly: they land in a buffer that a
//! background task writes every `FLUSH_INTERVAL`. When the disk cannot keep
//! up, the buffer stops at `MAX_BUFFERED_CHARS`; the overflow is dropped and
//! a marker in front of the next accepted write says how much. The first I/O
//! error stops the logger for good and is reported once; the session itself
//! is never affected.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use regex::Regex;
use tokio::sync::{Notify, oneshot};

pub const FLUSH_INTERVAL: Duration = Duration::from_millis(200);
pub const MAX_BUFFERED_CHARS: usize = 4 * 1024 * 1024;

/// Why a session log stopped recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogFailure {
    pub message: String,
    /// The I/O error's own text (Dart's `failure.error`).
    pub error: String,
    /// The log file, or `None` when it could not even be opened.
    pub path: Option<PathBuf>,
    pub disk_full: bool,
}

impl LogFailure {
    pub fn from_io(error: &std::io::Error, path: Option<PathBuf>) -> LogFailure {
        let disk_full = looks_like_disk_full(error);
        let message = if disk_full {
            "Disk full - session logging stopped, the SSH session keeps running".to_string()
        } else {
            format!("Session logging stopped: {error}")
        };
        LogFailure { message, error: error.to_string(), path, disk_full }
    }
}

/// Windows ERROR_DISK_FULL (112) and ERROR_HANDLE_DISK_FULL (39), or a
/// message that says so.
fn looks_like_disk_full(error: &std::io::Error) -> bool {
    if matches!(error.raw_os_error(), Some(112) | Some(39)) {
        return true;
    }
    let msg = error.to_string().to_lowercase();
    msg.contains("no space left") || msg.contains("disk full") || msg.contains("not enough space")
}

fn date(now: chrono::NaiveDateTime) -> String {
    now.format("%Y-%m-%d").to_string()
}

fn date_time(now: chrono::NaiveDateTime) -> String {
    now.format("%Y-%m-%d_%H-%M-%S").to_string()
}

/// The time in a `[LOG]` line (Dart `formatDateTime`).
pub fn marker_stamp(now: chrono::NaiveDateTime) -> String {
    date_time(now)
}

/// Replaces the characters Windows forbids in file names, as Dart does.
fn safe_file_name(name: &str) -> String {
    name.chars()
        .map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect()
}

/// `<logs>\nexus\<yyyy-mm-dd>`, the folder for one day's session logs.
fn day_dir(logs_dir: &Path, now: chrono::NaiveDateTime) -> PathBuf {
    logs_dir.join("nexus").join(date(now))
}

/// `<logs>\nexus\<date>\session_<name>_<date>_<time>.log`; an empty name
/// becomes `terminal`, as in Dart.
pub fn session_log_path(logs_dir: &Path, session_name: &str, now: chrono::NaiveDateTime) -> PathBuf {
    let name = session_name.trim();
    let name = if name.is_empty() { "terminal" } else { name };
    day_dir(logs_dir, now).join(safe_file_name(&format!("session_{name}_{}.log", date_time(now))))
}

/// The file name offered when a log is started from the terminal's menu:
/// `session_<name>_<date>_<time>.log`.
pub fn suggested_log_name(session_name: &str, now: chrono::NaiveDateTime) -> String {
    let path = session_log_path(Path::new(""), session_name, now);
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The file name offered when saving a terminal's output:
/// `terminal_<label>_<date>_<time>.log`.
pub fn suggested_output_name(label: &str, now: chrono::NaiveDateTime) -> String {
    format!("terminal_{}_{}.log", safe_file_name(label), date_time(now))
}

fn csi() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1B\[[0-?]*[ -/]*[@-~]").expect("valid regex"))
}

/// Index of a trailing, unterminated CSI sequence (or a lone ESC) in `text`.
fn incomplete_escape_start(text: &str) -> Option<usize> {
    static PARTIAL: OnceLock<Regex> = OnceLock::new();
    let partial = PARTIAL.get_or_init(|| Regex::new(r"^\x1B\[[0-?]*[ -/]*$").expect("valid regex"));
    let idx = text.rfind('\x1b')?;
    let tail = &text[idx..];
    if tail.len() > 64 {
        return None;
    }
    if tail.len() == 1 {
        return Some(idx);
    }
    if tail.as_bytes()[1] != b'[' {
        return None;
    }
    partial.is_match(tail).then_some(idx)
}

/// Removes CSI sequences only (colours, cursor moves), as the Dart log does.
/// An unfinished sequence at the end is kept in `carry` for the next chunk.
pub fn strip_csi(carry: &mut String, chunk: &str) -> String {
    let mut raw = std::mem::take(carry);
    raw.push_str(chunk);
    if let Some(cut) = incomplete_escape_start(&raw) {
        *carry = raw[cut..].to_string();
        raw.truncate(cut);
    }
    csi().replace_all(&raw, "").into_owned()
}

#[derive(Default)]
struct State {
    buffer: String,
    buffered_chars: usize,
    dropped_chars: usize,
    closed: bool,
    failed: bool,
    /// A log that was replaced or stopped no longer reports failures.
    muted: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Notify,
    closing: Notify,
}

fn open_append(path: &Path) -> std::io::Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

impl Shared {
    fn new() -> Arc<Shared> {
        Arc::new(Shared { state: Mutex::new(State::default()), wake: Notify::new(), closing: Notify::new() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct SessionLogger {
    path: PathBuf,
    shared: Arc<Shared>,
    done: Mutex<Option<oneshot::Receiver<()>>>,
}

impl SessionLogger {
    /// Opens (creating folders and the file, appending to an existing one)
    /// and starts the flush task on `runtime`. If the file cannot be opened,
    /// `on_failure` is called once and the logger stays inactive.
    pub fn open(
        path: PathBuf,
        on_failure: impl Fn(LogFailure) + Send + 'static,
        runtime: &tokio::runtime::Handle,
    ) -> SessionLogger {
        match open_append(&path) {
            Ok(file) => SessionLogger::start(path, file, Box::new(on_failure), runtime),
            Err(e) => {
                let shared = Shared::new();
                shared.lock().failed = true;
                on_failure(LogFailure::from_io(&e, None));
                SessionLogger { path, shared, done: Mutex::new(None) }
            }
        }
    }

    /// As `open`, but a file that cannot be opened is an error and gives no
    /// logger; `on_failure` is for what goes wrong afterwards.
    pub fn try_open(
        path: PathBuf,
        on_failure: impl Fn(LogFailure) + Send + 'static,
        runtime: &tokio::runtime::Handle,
    ) -> std::io::Result<SessionLogger> {
        let file = open_append(&path)?;
        Ok(SessionLogger::start(path, file, Box::new(on_failure), runtime))
    }

    fn start(
        path: PathBuf,
        file: File,
        on_failure: Box<dyn Fn(LogFailure) + Send>,
        runtime: &tokio::runtime::Handle,
    ) -> SessionLogger {
        let shared = Shared::new();
        let (done_tx, done_rx) = oneshot::channel();
        runtime.spawn(flush_task(shared.clone(), file, path.clone(), on_failure, done_tx));
        SessionLogger { path, shared, done: Mutex::new(Some(done_rx)) }
    }

    /// Stops failure reports, for a log that is being replaced or stopped.
    pub fn mute(&self) {
        self.shared.lock().muted = true;
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_active(&self) -> bool {
        let s = self.shared.lock();
        !s.closed && !s.failed
    }

    /// Terminal output, recorded with CSI sequences removed.
    pub fn write_output(&self, text: &str) {
        if !text.is_empty() {
            self.append(text);
        }
    }

    /// A command sent by the broadcast bar or a runbook, as a `[CMD]` line.
    pub fn write_command(&self, command: &str) {
        let clean = csi().replace_all(command, "");
        let clean = clean.trim();
        if !clean.is_empty() {
            self.append(&format!("\r\n[CMD] {clean}\r\n"));
        }
    }

    fn append(&self, text: &str) {
        {
            let mut s = self.shared.lock();
            if s.closed || s.failed {
                return;
            }
            let chars = text.chars().count();
            if s.buffered_chars + chars > MAX_BUFFERED_CHARS {
                s.dropped_chars += chars;
            } else {
                if s.dropped_chars > 0 {
                    let marker = format!(
                        "\r\n[LOG] {} characters dropped: disk write too slow\r\n",
                        s.dropped_chars
                    );
                    s.buffered_chars += marker.chars().count();
                    s.buffer.push_str(&marker);
                    s.dropped_chars = 0;
                }
                s.buffered_chars += chars;
                s.buffer.push_str(text);
            }
        }
        self.shared.wake.notify_one();
    }

    /// Writes what is buffered (including an unfinished escape) and closes
    /// the file. Later writes are ignored. Safe to call more than once.
    pub async fn close(&self) {
        self.shared.lock().closed = true;
        self.shared.closing.notify_one();
        self.shared.wake.notify_one();
        let done = self.done.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(done) = done {
            let _ = done.await;
        }
    }
}

async fn flush_task(
    shared: Arc<Shared>,
    file: File,
    path: PathBuf,
    on_failure: Box<dyn Fn(LogFailure) + Send>,
    done: oneshot::Sender<()>,
) {
    let mut file = Some(file);
    let mut carry = String::new();
    loop {
        shared.wake.notified().await;
        if !shared.lock().closed {
            // Batch everything written during the interval; close cuts it short.
            tokio::select! {
                _ = tokio::time::sleep(FLUSH_INTERVAL) => {}
                _ = shared.closing.notified() => {}
            }
        }
        let (raw, closing) = {
            let mut s = shared.lock();
            s.buffered_chars = 0;
            (std::mem::take(&mut s.buffer), s.closed)
        };
        let clean = if closing {
            // The final batch keeps an unfinished escape as text.
            let mut all = std::mem::take(&mut carry);
            all.push_str(&raw);
            csi().replace_all(&all, "").into_owned()
        } else {
            strip_csi(&mut carry, &raw)
        };
        if !clean.is_empty() {
            let Some(mut f) = file.take() else { break };
            let written = tokio::task::spawn_blocking(move || {
                let result = f.write_all(clean.as_bytes()).and_then(|_| f.flush());
                (f, result)
            })
            .await;
            match written {
                Ok((f, Ok(()))) => file = Some(f),
                Ok((_, Err(e))) => {
                    fail(&shared, on_failure.as_ref(), &path, &e);
                    break;
                }
                Err(join) => {
                    fail(&shared, on_failure.as_ref(), &path, &std::io::Error::other(join.to_string()));
                    break;
                }
            }
        }
        if closing {
            break;
        }
    }
    drop(file);
    let _ = done.send(());
}

/// Stops the logger for good, drops what is buffered and reports once.
fn fail(shared: &Shared, on_failure: &(dyn Fn(LogFailure) + Send), path: &Path, error: &std::io::Error) {
    let muted = {
        let mut s = shared.lock();
        s.failed = true;
        s.buffer.clear();
        s.muted
    };
    if !muted {
        on_failure(LogFailure::from_io(error, Some(path.to_path_buf())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn at(h: u32, m: u32, s: u32) -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap().and_hms_opt(h, m, s).unwrap()
    }

    /// A path written as on Windows, with the separators of this system.
    fn path(text: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) { text.to_string() } else { text.replace('\\', "/") })
    }

    #[test]
    fn paths_follow_the_dart_layout() {
        let now = at(9, 5, 7);
        assert_eq!(
            session_log_path(&path(r"D:\L"), "web-01", now),
            path(r"D:\L\nexus\2026-11-28\session_web-01_2026-11-28_09-05-07.log")
        );
        assert_eq!(suggested_output_name("web-01", now), "terminal_web-01_2026-11-28_09-05-07.log");
        assert_eq!(suggested_log_name("web-01", now), "session_web-01_2026-11-28_09-05-07.log");
    }

    #[test]
    fn names_with_path_characters_are_sanitised_like_dart() {
        let now = at(23, 59, 1);
        assert_eq!(
            session_log_path(&path(r"D:\L"), r#" a/b\c:d*e?f"g<h>i|j "#, now),
            path(r"D:\L\nexus\2026-11-28\session_a_b_c_d_e_f_g_h_i_j_2026-11-28_23-59-01.log")
        );
        assert_eq!(
            session_log_path(&path(r"D:\L"), "   ", now),
            path(r"D:\L\nexus\2026-11-28\session_terminal_2026-11-28_23-59-01.log")
        );
        assert_eq!(suggested_output_name("host:22", now), "terminal_host_22_2026-11-28_23-59-01.log");
        assert_eq!(suggested_log_name("host:22", now), "session_host_22_2026-11-28_23-59-01.log");
        assert_eq!(suggested_log_name("  ", now), "session_terminal_2026-11-28_23-59-01.log");
    }

    #[test]
    fn the_suggested_name_replaces_characters_windows_forbids() {
        assert_eq!(
            suggested_output_name(r#"a/b\c:d*e?f"g<h>i|j"#, at(9, 5, 7)),
            "terminal_a_b_c_d_e_f_g_h_i_j_2026-11-28_09-05-07.log"
        );
        assert_eq!(suggested_output_name("web-01", at(9, 5, 7)), "terminal_web-01_2026-11-28_09-05-07.log");
    }

    #[test]
    fn only_csi_sequences_are_stripped_even_across_chunks() {
        let mut carry = String::new();
        assert_eq!(strip_csi(&mut carry, "a\x1b[31mb\x1b["), "ab");
        assert_eq!(strip_csi(&mut carry, "0mc"), "c");
        // OSC (title) sequences are not CSI and stay, as in Dart.
        assert_eq!(strip_csi(&mut carry, "\x1b]0;t\x07x"), "\x1b]0;t\x07x");
    }

    #[test]
    fn incomplete_escape_start_finds_only_unterminated_csi_sequences() {
        assert_eq!(incomplete_escape_start("abc"), None);
        assert_eq!(incomplete_escape_start("abc\x1b"), Some(3));
        assert_eq!(incomplete_escape_start("abc\x1b[3"), Some(3));
        assert_eq!(incomplete_escape_start("abc\x1b[31m"), None);
        assert_eq!(incomplete_escape_start("abc\x1b]0;title"), None);
    }

    #[test]
    fn disk_full_is_recognised_from_the_windows_error_codes() {
        assert!(looks_like_disk_full(&std::io::Error::from_raw_os_error(112)));
        assert!(looks_like_disk_full(&std::io::Error::from_raw_os_error(39)));
        assert!(!looks_like_disk_full(&std::io::Error::from_raw_os_error(5)));
        let f = LogFailure::from_io(&std::io::Error::from_raw_os_error(112), None);
        assert!(f.disk_full);
        assert_eq!(f.message, "Disk full - session logging stopped, the SSH session keeps running");
        let f = LogFailure::from_io(&std::io::Error::from_raw_os_error(5), None);
        assert!(f.message.starts_with("Session logging stopped: "), "{}", f.message);
    }

    type Failures = Arc<Mutex<Vec<LogFailure>>>;

    fn open(path: PathBuf) -> (SessionLogger, Failures) {
        let failures: Failures = Arc::new(Mutex::new(Vec::new()));
        let sink = failures.clone();
        let log = SessionLogger::open(
            path,
            move |f| sink.lock().unwrap().push(f),
            &tokio::runtime::Handle::current(),
        );
        (log, failures)
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[tokio::test]
    async fn output_reaches_the_file_within_the_flush_interval() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nexus").join("2026-11-28").join("s.log");
        let (log, failures) = open(path.clone());
        assert!(log.is_active());
        assert_eq!(log.path(), path.as_path());
        log.write_output("\x1b[32mgreen\x1b[0m ");
        log.write_output("text\r\n");
        assert_eq!(read(&path), "", "writes are batched in memory first");
        tokio::time::sleep(FLUSH_INTERVAL * 2).await;
        assert_eq!(read(&path), "green text\r\n");
        assert!(log.is_active(), "the file stays open while the session runs");
        log.close().await;
        assert!(failures.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn commands_are_recorded_as_cmd_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.log");
        let (log, _) = open(path.clone());
        log.write_output("$ ");
        log.write_command("  \x1b[1mls -la\x1b[0m  ");
        log.write_command("   ");
        log.close().await;
        assert_eq!(read(&path), "$ \r\n[CMD] ls -la\r\n");
    }

    #[tokio::test]
    async fn an_escape_split_across_two_batches_is_still_stripped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("e.log");
        let (log, _) = open(path.clone());
        log.write_output("a\x1b[3");
        tokio::time::sleep(FLUSH_INTERVAL * 2).await;
        log.write_output("1mb\x1b[0m");
        log.close().await;
        assert_eq!(read(&path), "ab");
    }

    #[tokio::test]
    async fn overflow_is_dropped_and_marked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("o.log");
        let (log, _) = open(path.clone());
        log.write_output(&"A".repeat(MAX_BUFFERED_CHARS));
        log.write_output(&"C".repeat(1000)); // over the cap before the first flush: dropped
        tokio::time::sleep(FLUSH_INTERVAL * 3).await;
        // As in Dart, the marker goes in front of the next write that fits.
        log.write_output("D");
        log.close().await;
        let out = read(&path);
        assert!(out.starts_with(&"A".repeat(MAX_BUFFERED_CHARS)));
        assert!(out.ends_with("\r\n[LOG] 1000 characters dropped: disk write too slow\r\nD"), "tail: {:?}", &out[out.len().saturating_sub(80)..]);
        assert!(!out.contains('C'));
    }

    #[tokio::test]
    async fn the_first_write_error_stops_logging_and_is_reported_once() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("not-a-folder");
        std::fs::write(&blocker, b"x").unwrap();
        let path = blocker.join("s.log");
        let (log, failures) = open(path.clone());
        assert!(!log.is_active());
        log.write_output("ignored");
        log.write_command("ls");
        tokio::time::sleep(FLUSH_INTERVAL * 2).await;
        log.close().await;
        let failures = failures.lock().unwrap();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].path, None, "the file could not even be opened");
        assert!(failures[0].message.starts_with("Session logging stopped: "));
    }

    #[tokio::test]
    async fn close_flushes_what_is_buffered_and_later_writes_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.log");
        let (log, _) = open(path.clone());
        log.write_output("tail\x1b[");
        log.close().await;
        assert_eq!(read(&path), "tail\x1b[", "the final batch keeps an unfinished escape");
        assert!(!log.is_active());
        log.write_output("late");
        log.close().await;
        assert_eq!(read(&path), "tail\x1b[");
    }

    #[tokio::test]
    async fn an_existing_log_is_appended_to() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.log");
        std::fs::write(&path, "before\r\n").unwrap();
        let (log, _) = open(path.clone());
        log.write_output("after");
        log.close().await;
        assert_eq!(read(&path), "before\r\nafter");
    }

    #[tokio::test]
    async fn the_failure_callback_runs_once_even_when_called_from_many_writes() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("f");
        std::fs::write(&blocker, b"x").unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let log = SessionLogger::open(
            blocker.join("x.log"),
            move |_| {
                c.fetch_add(1, Ordering::SeqCst);
            },
            &tokio::runtime::Handle::current(),
        );
        for _ in 0..10 {
            log.write_output("x");
        }
        log.close().await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
