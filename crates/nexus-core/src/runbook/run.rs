//! Running a script cell: one line at a time, each when the shell is back
//! (`_executeRunbookScript` and `sendCommandAndWaitForPrompt`).
//!
//! The run is a future: dropping it (aborting its task) cancels it, and no
//! further line is sent.

use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{Instant, sleep, timeout_at};

use super::prompt::is_shell_prompt;

/// The command line a script cell stores when nothing else was chosen.
pub const ACTIVE_TAB: &str = "Active Tab";

/// The cell's own target, else the notebook's, else the active tab. A stored
/// "Synced with Command Pane" runs on the active tab: there is no Command Pane.
/// The target that means "what the Command Pane sends to".
pub const SYNCED_TARGET: &str = "Synced with Command Pane";

pub fn resolve_target(cell: Option<&str>, notebook: Option<&str>) -> String {
    match cell.or(notebook) {
        Some(t) if t == "Synced" || t.starts_with(SYNCED_TARGET) => SYNCED_TARGET.to_string(),
        Some(t) => t.to_string(),
        None => ACTIVE_TAB.to_string(),
    }
}

/// A terminal session lines are sent to.
pub trait RunTarget: Send + Sync + 'static {
    fn label(&self) -> String;
    /// This computer's shell: no prompt is waited for.
    fn is_local(&self) -> bool;
    fn is_connected(&self) -> bool;
    fn is_connecting(&self) -> bool;
    fn send(&self, line: &str);
    /// The output from now on.
    fn output(&self) -> Option<UnboundedReceiver<String>>;
}

#[derive(Clone, Copy, Debug)]
pub struct RunOptions {
    /// How long a line is given to come back to a prompt.
    pub prompt_timeout: Duration,
    /// How long a target that is still connecting is waited for.
    pub connect_timeout: Duration,
    pub local_pause: Duration,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions { prompt_timeout: Duration::from_secs(15), connect_timeout: Duration::from_secs(15), local_pause: Duration::from_millis(60) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunEvent {
    /// Line `index` (from 1) of `total` is being sent.
    Line { index: usize, total: usize, command: String },
    Done,
    /// The run stopped: this target is not connected.
    Disconnected(String),
}

/// The lines that are sent: blank ones are not.
pub fn lines_to_send(lines: &[String]) -> Vec<String> {
    lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.trim_end().to_string()).collect()
}

const TAIL: usize = 4096;
/// How often the connection is looked at while waiting.
const LOOK: Duration = Duration::from_millis(100);

async fn send_and_wait(target: &dyn RunTarget, line: &str, options: RunOptions) {
    if !target.is_connected() {
        return;
    }
    if target.is_local() {
        target.send(line);
        sleep(options.local_pause).await;
        return;
    }
    // Listen before sending: a fast answer is not missed.
    let output = target.output();
    target.send(line);
    let Some(mut output) = output else { return };
    let deadline = Instant::now() + options.prompt_timeout;
    let mut tail = String::new();
    let mut echoed = false;
    while Instant::now() < deadline && target.is_connected() {
        let chunk = match timeout_at(deadline.min(Instant::now() + LOOK), output.recv()).await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => return,
            Err(_) => continue,
        };
        // The prompt the command was typed at does not count: wait for its echo.
        echoed |= chunk.contains(['\n', '\r']);
        tail.push_str(&chunk);
        if tail.len() > TAIL {
            let mut cut = tail.len() - TAIL;
            while !tail.is_char_boundary(cut) {
                cut += 1;
            }
            tail.drain(..cut);
        }
        if echoed && is_shell_prompt(&tail) {
            return;
        }
    }
}

fn lost(targets: &[Arc<dyn RunTarget>]) -> Option<String> {
    targets.iter().find(|t| !t.is_connected()).map(|t| t.label())
}

/// Sends `lines` to each target in turn, reporting on `events`.
pub async fn run(targets: Vec<Arc<dyn RunTarget>>, lines: Vec<String>, options: RunOptions, events: UnboundedSender<RunEvent>) {
    let lines = lines_to_send(&lines);
    let deadline = Instant::now() + options.connect_timeout;
    while targets.iter().any(|t| t.is_connecting()) && Instant::now() < deadline {
        sleep(LOOK).await;
    }
    let total = lines.len();
    for (i, line) in lines.into_iter().enumerate() {
        if let Some(label) = lost(&targets) {
            let _ = events.send(RunEvent::Disconnected(label));
            return;
        }
        let _ = events.send(RunEvent::Line { index: i + 1, total, command: line.clone() });
        send_to_all(&targets, &line, options).await;
        if let Some(label) = lost(&targets) {
            let _ = events.send(RunEvent::Disconnected(label));
            return;
        }
    }
    let _ = events.send(RunEvent::Done);
}

/// The Command Pane's send: each line goes to every target at once, and the
/// next one waits until all are back at a prompt. A target that is not
/// connected is skipped; the others go on.
pub async fn broadcast(targets: Vec<Arc<dyn RunTarget>>, lines: Vec<String>, options: RunOptions) {
    for line in lines_to_send(&lines) {
        send_to_all(&targets, &line, options).await;
    }
}

/// `line` to every target at once; returns when all are back at a prompt.
async fn send_to_all(targets: &[Arc<dyn RunTarget>], line: &str, options: RunOptions) {
    // Dropping the set, as when a run is aborted, stops the waits.
    let mut sends = JoinSet::new();
    for target in targets {
        let (target, line) = (target.clone(), line.to_string());
        sends.spawn(async move { send_and_wait(target.as_ref(), &line, options).await });
    }
    while sends.join_next().await.is_some() {}
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    #[derive(Default)]
    struct Fake {
        sent: Mutex<Vec<String>>,
        out: Mutex<Option<UnboundedSender<String>>>,
        down: AtomicBool,
        /// What the shell says after a line; `None` says nothing.
        reply: Option<&'static str>,
        drop_after_send: bool,
    }

    impl RunTarget for Fake {
        fn label(&self) -> String {
            "web01".into()
        }
        fn is_local(&self) -> bool {
            false
        }
        fn is_connected(&self) -> bool {
            !self.down.load(Ordering::SeqCst)
        }
        fn is_connecting(&self) -> bool {
            false
        }
        fn send(&self, line: &str) {
            self.sent.lock().unwrap().push(line.to_string());
            if let (Some(reply), Some(out)) = (self.reply, self.out.lock().unwrap().as_ref()) {
                let _ = out.send(reply.to_string());
            }
            if self.drop_after_send {
                self.down.store(true, Ordering::SeqCst);
            }
        }
        fn output(&self) -> Option<UnboundedReceiver<String>> {
            let (tx, rx) = unbounded_channel();
            *self.out.lock().unwrap() = Some(tx);
            Some(rx)
        }
    }

    const QUICK: RunOptions = RunOptions { prompt_timeout: Duration::from_millis(300), connect_timeout: Duration::from_millis(50), local_pause: Duration::from_millis(1) };

    async fn events_of(fake: Arc<Fake>, lines: &[&str]) -> (Vec<RunEvent>, Duration) {
        let (tx, mut rx) = unbounded_channel();
        let start = Instant::now();
        run(vec![fake], lines.iter().map(|l| l.to_string()).collect(), QUICK, tx).await;
        let mut events = Vec::new();
        while let Ok(e) = rx.try_recv() {
            events.push(e);
        }
        (events, start.elapsed())
    }

    fn line(index: usize, total: usize, command: &str) -> RunEvent {
        RunEvent::Line { index, total, command: command.into() }
    }

    #[tokio::test]
    async fn each_line_goes_when_the_prompt_is_back_and_blank_lines_do_not() {
        let fake = Arc::new(Fake { reply: Some("ls\r\nfile\r\nuser@h:~$ "), ..Default::default() });
        let (events, took) = events_of(fake.clone(), &["ls  ", "", "pwd"]).await;
        assert_eq!(*fake.sent.lock().unwrap(), ["ls", "pwd"]);
        assert_eq!(events, [line(1, 2, "ls"), line(2, 2, "pwd"), RunEvent::Done]);
        assert!(took < QUICK.prompt_timeout, "not the time limit: {took:?}");
    }

    #[tokio::test]
    async fn a_prompt_without_the_echo_does_not_count_and_the_limit_moves_on() {
        let fake = Arc::new(Fake { reply: Some("user@h:~$ "), ..Default::default() });
        let (events, took) = events_of(fake.clone(), &["sleep 9"]).await;
        assert_eq!(events.last(), Some(&RunEvent::Done));
        assert!(took >= QUICK.prompt_timeout, "{took:?}");
    }

    #[tokio::test]
    async fn a_target_that_drops_stops_the_run() {
        let fake = Arc::new(Fake { drop_after_send: true, ..Default::default() });
        let (events, _) = events_of(fake.clone(), &["a", "b"]).await;
        assert_eq!(events, [line(1, 2, "a"), RunEvent::Disconnected("web01".into())]);
        assert_eq!(*fake.sent.lock().unwrap(), ["a"]);
    }

    #[tokio::test]
    async fn an_aborted_run_sends_nothing_more() {
        let fake = Arc::new(Fake::default());
        let (tx, _rx) = unbounded_channel();
        let task = tokio::spawn(run(vec![fake.clone()], vec!["a".into(), "b".into()], QUICK, tx));
        sleep(Duration::from_millis(50)).await;
        task.abort();
        sleep(QUICK.prompt_timeout * 2).await;
        assert_eq!(*fake.sent.lock().unwrap(), ["a"]);
    }

    #[tokio::test]
    async fn broadcast_sends_a_line_to_all_at_once_and_waits_before_the_next() {
        let (a, b) = (Arc::new(Fake::default()), Arc::new(Fake::default()));
        let task = tokio::spawn(broadcast(vec![a.clone(), b.clone()], vec!["x".into(), " ".into(), "y".into()], QUICK));
        sleep(Duration::from_millis(50)).await;
        assert_eq!((a.sent.lock().unwrap().clone(), b.sent.lock().unwrap().clone()), (vec!["x".to_string()], vec!["x".to_string()]));
        task.await.unwrap();
        assert_eq!(*a.sent.lock().unwrap(), ["x", "y"]);
        assert_eq!(*b.sent.lock().unwrap(), ["x", "y"]);
    }

    #[tokio::test]
    async fn broadcast_goes_on_without_a_target_that_dropped() {
        let dropping = Arc::new(Fake { drop_after_send: true, ..Default::default() });
        let steady = Arc::new(Fake { reply: Some("x\r\nuser@h:~$ "), ..Default::default() });
        broadcast(vec![dropping.clone(), steady.clone()], vec!["a".into(), "b".into()], QUICK).await;
        assert_eq!(*dropping.sent.lock().unwrap(), ["a"]);
        assert_eq!(*steady.sent.lock().unwrap(), ["a", "b"]);
    }

    #[test]
    fn a_target_is_the_cells_then_the_notebooks_then_the_active_tab() {
        assert_eq!(resolve_target(Some("a"), Some("b")), "a");
        assert_eq!(resolve_target(None, Some("b")), "b");
        assert_eq!(resolve_target(None, None), ACTIVE_TAB);
        assert_eq!(resolve_target(Some("Synced with Command Pane (x)"), Some("b")), SYNCED_TARGET);
        assert_eq!(resolve_target(None, Some("Synced")), SYNCED_TARGET);
    }
}
