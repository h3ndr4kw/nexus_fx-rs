//! One thread per terminal. The engine's handles must stay on one thread,
//! so the thread owns the engine and everyone else talks to it through a
//! cheap, cloneable `TerminalHandle`.
//!
//! Output from the connection is queued and its size counted. A feeder
//! waits while more than `HIGH_WATER_BYTES` are queued and resumes once the
//! thread has drained below `LOW_WATER_BYTES` (the Dart app's watermarks),
//! so a flooding remote cannot grow memory without bound. Control messages
//! (keys, resize, scroll, selection) are applied before queued output, so
//! typing stays responsive during a flood.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use tokio::sync::{Notify, oneshot};

use super::search::{Found, SearchQuery};
use super::engine::{Scroll, SelectionRequest, TerminalEngine, TextScope, new_engine};
use super::frame::{Frame, GridPoint};
use super::input::{Key, KeyInput, Mods, MouseInput, MouseKind};
use super::theme::TerminalColors;

pub const HIGH_WATER_BYTES: usize = 1024 * 1024;
pub const LOW_WATER_BYTES: usize = 256 * 1024;
/// Output processed between two looks at the control queue.
const BATCH_BYTES: usize = 256 * 1024;

pub struct TerminalConfig {
    pub cols: u16,
    pub rows: u16,
    pub scrollback_lines: u32,
    pub colors: TerminalColors,
}

type Wake = Arc<dyn Fn() + Send + Sync>;
type Tap = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// Identifies an output tap for `remove_output_tap`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TapId(u64);

/// What a terminal says besides its frames: read without showing it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// The title the program set last.
    pub title: String,
    /// The rows of the live screen, wherever the viewport is.
    pub screen: String,
}

/// What waits to be written to the terminal, in the order it arrived.
enum Chunk {
    /// Bytes for the engine; `true` when output taps see them.
    Bytes(Vec<u8>, bool),
    Notice(String),
}

impl Chunk {
    fn len(&self) -> usize {
        match self {
            Chunk::Bytes(bytes, _) => bytes.len(),
            Chunk::Notice(text) => text.len(),
        }
    }
}

enum Msg {
    Output(Chunk),
    Key(KeyInput),
    Paste(String),
    Mouse(MouseInput),
    Wheel { lines: i32, at: GridPoint, mods: Mods },
    Resize { cols: u16, rows: u16, cell_w: u32, cell_h: u32 },
    Scroll(Scroll),
    Select(SelectionRequest),
    Highlight(Option<SearchQuery>),
    Search(SearchQuery, oneshot::Sender<Found>),
    Clear,
    Colors(TerminalColors),
    /// Visibility changed; the flag itself lives in `Shared`.
    VisibilityChanged,
    SelectionText(oneshot::Sender<Option<String>>),
    Text(TextScope, oneshot::Sender<String>),
    Probe(oneshot::Sender<Probe>),
    Shutdown,
}

struct Shared {
    pending: AtomicUsize,
    /// Counts the batches of output written to the engine.
    activity: AtomicU64,
    closed: AtomicBool,
    visible: AtomicBool,
    /// Set when a frame is published, cleared when the UI reads it.
    unread: AtomicBool,
    frame: Mutex<Arc<Frame>>,
    wake: Mutex<Option<Wake>>,
    taps: Mutex<Vec<(u64, Tap)>>,
    next_tap: AtomicU64,
    /// `cols << 16 | rows`.
    size: AtomicU32,
    drained: Notify,
    drained_blocking: (Mutex<()>, Condvar),
}

impl Shared {
    fn notify_drained(&self) {
        self.drained.notify_waiters();
        let _guard = self.drained_blocking.0.lock().unwrap_or_else(|e| e.into_inner());
        self.drained_blocking.1.notify_all();
    }

    fn must_wait(&self) -> bool {
        !self.closed.load(Ordering::Acquire) && self.pending.load(Ordering::Acquire) > HIGH_WATER_BYTES
    }

    fn can_resume(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.pending.load(Ordering::Acquire) < LOW_WATER_BYTES
    }
}

/// A cheap handle to one terminal thread. All methods are safe to call after
/// the thread stopped: they then do nothing or return empty values.
#[derive(Clone)]
pub struct TerminalHandle {
    tx: Sender<Msg>,
    shared: Arc<Shared>,
}

/// Starts a terminal thread. The receiver yields bytes for the connection:
/// encoded keys, pastes, mouse reports and terminal replies.
pub fn spawn_terminal(
    config: TerminalConfig,
) -> (TerminalHandle, tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) {
    let (tx, rx) = mpsc::channel();
    let (out_tx, out_rx) = tokio::sync::mpsc::unbounded_channel();
    let cols = config.cols.max(1);
    let rows = config.rows.max(1);
    let shared = Arc::new(Shared {
        pending: AtomicUsize::new(0),
        activity: AtomicU64::new(0),
        closed: AtomicBool::new(false),
        visible: AtomicBool::new(true),
        unread: AtomicBool::new(false),
        frame: Mutex::new(Arc::new(Frame::default())),
        wake: Mutex::new(None),
        taps: Mutex::new(Vec::new()),
        next_tap: AtomicU64::new(1),
        size: AtomicU32::new(pack(cols, rows)),
        drained: Notify::new(),
        drained_blocking: (Mutex::new(()), Condvar::new()),
    });
    let thread_shared = shared.clone();
    thread::Builder::new()
        .name("nexus-terminal".into())
        .spawn(move || {
            let engine = new_engine(cols, rows, config.scrollback_lines, &config.colors);
            Worker { engine, rx, out: out_tx, shared: thread_shared.clone(), dirty: true }.run();
            thread_shared.closed.store(true, Ordering::Release);
            // Taps may hold handles to this terminal; drop them with the thread.
            thread_shared.taps.lock().unwrap_or_else(|e| e.into_inner()).clear();
            thread_shared.notify_drained();
        })
        .expect("could not start a terminal thread");
    (TerminalHandle { tx, shared }, out_rx)
}

fn pack(cols: u16, rows: u16) -> u32 {
    (u32::from(cols) << 16) | u32::from(rows)
}

impl TerminalHandle {
    fn send(&self, msg: Msg) -> bool {
        !self.shared.closed.load(Ordering::Acquire) && self.tx.send(msg).is_ok()
    }

    fn enqueue_output(&self, bytes: Vec<u8>, tapped: bool) {
        self.enqueue(Chunk::Bytes(bytes, tapped));
    }

    fn enqueue(&self, chunk: Chunk) {
        let len = chunk.len();
        self.shared.pending.fetch_add(len, Ordering::AcqRel);
        if !self.send(Msg::Output(chunk)) {
            self.shared.pending.fetch_sub(len, Ordering::AcqRel);
        }
    }

    /// Shows a one-line notice above the prompt (`TerminalEngine::write_notice`),
    /// in order with output that is still queued. It is a local write: not
    /// sent to the connection and not seen by output taps.
    pub fn notice(&self, notice: String) {
        self.enqueue(Chunk::Notice(notice));
    }

    /// Queues output from the connection, waiting first while more than
    /// `HIGH_WATER_BYTES` are pending until fewer than `LOW_WATER_BYTES` are.
    pub async fn feed(&self, bytes: Vec<u8>) {
        if self.shared.must_wait() {
            loop {
                let drained = self.shared.drained.notified();
                if self.shared.can_resume() {
                    break;
                }
                drained.await;
            }
        }
        self.enqueue_output(bytes, true);
    }

    /// `feed` for blocking reader threads.
    pub fn feed_blocking(&self, bytes: Vec<u8>) {
        if self.shared.must_wait() {
            let (lock, cvar) = &self.shared.drained_blocking;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !self.shared.can_resume() {
                guard = cvar
                    .wait_timeout(guard, Duration::from_millis(50))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        }
        self.enqueue_output(bytes, true);
    }

    /// Writes text of the app's own to the screen (Dart `writeLocal`). It
    /// bypasses all output taps, so it is not logged, and does not wait for
    /// the feeder's back-pressure.
    pub fn feed_local(&self, bytes: Vec<u8>) {
        self.enqueue_output(bytes, false);
    }

    /// Output bytes queued but not yet in the published frame.
    pub fn pending_bytes(&self) -> usize {
        self.shared.pending.load(Ordering::Acquire)
    }

    /// Sends the key to the program and scrolls to the bottom.
    pub fn key(&self, key: KeyInput) {
        self.send(Msg::Key(key));
    }

    /// Sends the text as a paste and scrolls to the bottom.
    pub fn paste(&self, text: String) {
        self.send(Msg::Paste(text));
    }

    pub fn mouse(&self, event: MouseInput) {
        self.send(Msg::Mouse(event));
    }

    /// Negative `lines` scrolls up. Sent as wheel reports when the program
    /// tracks the mouse, as arrow keys on the alternate screen, and otherwise
    /// scrolls the viewport.
    pub fn wheel(&self, lines: i32, at: GridPoint, mods: Mods) {
        self.send(Msg::Wheel { lines, at, mods });
    }

    pub fn resize(&self, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        self.shared.size.store(pack(cols, rows), Ordering::Release);
        self.send(Msg::Resize { cols, rows, cell_w: cell_width_px, cell_h: cell_height_px });
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.send(Msg::Scroll(scroll));
    }

    pub fn select(&self, request: SelectionRequest) {
        self.send(Msg::Select(request));
    }

    pub fn clear(&self) {
        self.send(Msg::Clear);
    }

    /// What the frames highlight from now on.
    pub fn highlight(&self, query: Option<SearchQuery>) {
        self.send(Msg::Highlight(query));
    }

    /// The matches of `query`, after the output queued ahead of the call.
    pub async fn search(&self, query: SearchQuery) -> Found {
        let (tx, rx) = oneshot::channel();
        if !self.send(Msg::Search(query, tx)) {
            return Found::default();
        }
        rx.await.unwrap_or_default()
    }

    pub fn set_colors(&self, colors: TerminalColors) {
        self.send(Msg::Colors(colors));
    }

    /// A hidden terminal keeps processing output but publishes no frames
    /// and never calls the wake callback.
    pub fn set_visible(&self, visible: bool) {
        self.shared.visible.store(visible, Ordering::Release);
        self.send(Msg::VisibilityChanged);
    }

    /// Called after a frame is published, at most once until `frame()` is read.
    pub fn on_frame(&self, wake: impl Fn() + Send + Sync + 'static) {
        *self.shared.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(wake));
    }

    /// Removes the wake callback; no frame callback runs after this returns
    /// except one already in flight.
    pub fn clear_on_frame(&self) {
        *self.shared.wake.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Adds a callback run on the terminal thread with each chunk of output
    /// right after it was written to the engine (output from `feed`, not
    /// replies or local writes). Keep it cheap and never block.
    pub fn add_output_tap(&self, tap: impl Fn(&[u8]) + Send + Sync + 'static) -> TapId {
        let id = self.shared.next_tap.fetch_add(1, Ordering::AcqRel);
        self.shared.taps.lock().unwrap_or_else(|e| e.into_inner()).push((id, Arc::new(tap)));
        TapId(id)
    }

    #[doc(hidden)]
    pub fn output_tap_count(&self) -> usize {
        self.shared.taps.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Removes a tap; a chunk already being delivered may still reach it.
    pub fn remove_output_tap(&self, id: TapId) {
        self.shared.taps.lock().unwrap_or_else(|e| e.into_inner()).retain(|(t, _)| *t != id.0);
    }

    /// The latest published frame.
    pub fn frame(&self) -> Arc<Frame> {
        self.shared.unread.store(false, Ordering::Release);
        self.shared.frame.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn size(&self) -> (u16, u16) {
        let v = self.shared.size.load(Ordering::Acquire);
        ((v >> 16) as u16, v as u16)
    }

    pub async fn selection_text(&self) -> Option<String> {
        let (tx, rx) = oneshot::channel();
        if !self.send(Msg::SelectionText(tx)) {
            return None;
        }
        rx.await.ok().flatten()
    }

    pub async fn text(&self, scope: TextScope) -> String {
        let (tx, rx) = oneshot::channel();
        if !self.send(Msg::Text(scope, tx)) {
            return String::new();
        }
        rx.await.unwrap_or_default()
    }

    /// The title and the live screen, after the output queued ahead of the
    /// call; also of a hidden terminal. `None` once the thread stopped.
    pub async fn probe(&self) -> Option<Probe> {
        let (tx, rx) = oneshot::channel();
        if !self.send(Msg::Probe(tx)) {
            return None;
        }
        rx.await.ok()
    }

    /// Grows with each batch of output or local text that was written. Read
    /// it before [`probe`](Self::probe): the same number later means that the
    /// answer still holds.
    pub fn activity(&self) -> u64 {
        self.shared.activity.load(Ordering::Acquire)
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(Msg::Shutdown);
    }
}

struct Worker {
    engine: Box<dyn TerminalEngine>,
    rx: Receiver<Msg>,
    out: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    shared: Arc<Shared>,
    /// The engine changed since the last published frame.
    dirty: bool,
}

enum Query {
    SelectionText(oneshot::Sender<Option<String>>),
    Text(TextScope, oneshot::Sender<String>),
    Search(SearchQuery, oneshot::Sender<Found>),
    Probe(oneshot::Sender<Probe>),
}

impl Worker {
    fn run(mut self) {
        let mut output: VecDeque<Chunk> = VecDeque::new();
        // Bytes in `output` not yet written to the engine.
        let mut queued: usize = 0;
        // Each query waits for the output that was queued ahead of it.
        let mut queries: Vec<(Query, usize)> = Vec::new();
        loop {
            // Block only when there is nothing left to do.
            let first = if output.is_empty() {
                match self.rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => return,
                }
            } else {
                None
            };
            let mut controls: Vec<Msg> = Vec::new();
            for msg in first.into_iter().chain(std::iter::from_fn(|| self.rx.try_recv().ok())) {
                match msg {
                    Msg::Output(chunk) => {
                        queued += chunk.len();
                        output.push_back(chunk);
                    }
                    Msg::SelectionText(tx) => queries.push((Query::SelectionText(tx), queued)),
                    Msg::Text(scope, tx) => queries.push((Query::Text(scope, tx), queued)),
                    Msg::Search(query, tx) => queries.push((Query::Search(query, tx), queued)),
                    Msg::Probe(tx) => queries.push((Query::Probe(tx), queued)),
                    Msg::Shutdown => return,
                    other => controls.push(other),
                }
            }

            for msg in controls {
                self.apply(msg);
            }

            let taps: Vec<Tap> = self
                .shared
                .taps
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .map(|(_, t)| t.clone())
                .collect();
            let mut processed = 0usize;
            while processed < BATCH_BYTES {
                let Some(chunk) = output.pop_front() else { break };
                processed += chunk.len();
                match chunk {
                    Chunk::Bytes(bytes, tapped) => {
                        self.engine.write(&bytes);
                        if tapped {
                            for tap in &taps {
                                tap(&bytes);
                            }
                        }
                    }
                    Chunk::Notice(text) => {
                        // A notice is local: what it makes the terminal
                        // answer is not for the program. Replies to the
                        // output before it still are.
                        self.forward_replies();
                        self.engine.write_notice(&text);
                        let _ = self.engine.take_replies();
                    }
                }
                self.dirty = true;
            }
            queued -= processed;
            if processed > 0 {
                self.shared.activity.fetch_add(1, Ordering::AcqRel);
            }
            self.forward_replies();
            self.publish();
            if processed > 0 {
                let before = self.shared.pending.fetch_sub(processed, Ordering::AcqRel);
                if before.saturating_sub(processed) < LOW_WATER_BYTES {
                    self.shared.notify_drained();
                }
            }

            // A query is answered once the output queued ahead of it is
            // written, so a sustained flood cannot starve it.
            let mut waiting = Vec::with_capacity(queries.len());
            for (query, ahead) in queries.drain(..) {
                let ahead = ahead.saturating_sub(processed);
                if ahead > 0 {
                    waiting.push((query, ahead));
                    continue;
                }
                match query {
                    Query::SelectionText(tx) => {
                        let _ = tx.send(self.engine.selection_text());
                    }
                    Query::Text(scope, tx) => {
                        let _ = tx.send(self.engine.text(scope));
                    }
                    Query::Search(query, tx) => {
                        let _ = tx.send(self.engine.search(&query));
                    }
                    Query::Probe(tx) => {
                        let _ = tx.send(Probe { title: self.engine.title(), screen: self.engine.screen_text() });
                    }
                }
            }
            queries = waiting;
        }
    }

    fn send_out(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.out.send(bytes);
        }
    }

    fn forward_replies(&mut self) {
        let replies = self.engine.take_replies();
        self.send_out(replies);
    }

    fn apply(&mut self, msg: Msg) {
        match msg {
            Msg::Key(key) => {
                let bytes = self.engine.encode_key(&key);
                self.send_out(bytes);
                self.scroll_to_bottom_for_input();
                return;
            }
            Msg::Paste(text) => {
                let bytes = self.engine.encode_paste(&text);
                self.send_out(bytes);
                self.scroll_to_bottom_for_input();
                return;
            }
            Msg::Mouse(event) => {
                let bytes = self.engine.encode_mouse(&event);
                self.send_out(bytes);
                return;
            }
            Msg::Wheel { lines, at, mods } => {
                if lines == 0 {
                    return;
                }
                if self.engine.mouse_reporting() {
                    let kind = if lines < 0 { MouseKind::WheelUp } else { MouseKind::WheelDown };
                    for _ in 0..lines.unsigned_abs() {
                        let bytes = self.engine.encode_mouse(&MouseInput { kind, at, mods });
                        self.send_out(bytes);
                    }
                    return;
                }
                if self.engine.alt_screen() {
                    let key = if lines < 0 { Key::Up } else { Key::Down };
                    let mut bytes = Vec::new();
                    for _ in 0..lines.unsigned_abs() {
                        bytes.extend(self.engine.encode_key(&KeyInput {
                            key,
                            mods: Mods::default(),
                            text: None,
                        }));
                    }
                    self.send_out(bytes);
                    return;
                }
                self.engine.scroll(Scroll::Lines(lines));
            }
            Msg::Resize { cols, rows, cell_w, cell_h } => {
                self.engine.resize(cols, rows, cell_w, cell_h);
            }
            Msg::Scroll(scroll) => self.engine.scroll(scroll),
            Msg::Select(request) => self.engine.select(request),
            Msg::Clear => self.engine.clear(),
            Msg::Highlight(query) => self.engine.set_highlight(query),
            Msg::Colors(colors) => self.engine.set_colors(&colors),
            Msg::VisibilityChanged => {}
            Msg::Output(..) | Msg::SelectionText(_) | Msg::Text(..) | Msg::Search(..) | Msg::Probe(_) | Msg::Shutdown => {
                unreachable!("sorted out before apply")
            }
        }
        self.dirty = true;
    }

    /// Typing jumps back to the bottom. Only a viewport that was elsewhere
    /// changes the screen, so only then is a new frame due.
    fn scroll_to_bottom_for_input(&mut self) {
        if !self.engine.at_bottom() {
            self.engine.scroll(Scroll::Bottom);
            self.dirty = true;
        }
    }

    /// Publishes a new frame when something changed and the terminal is
    /// visible, and wakes the UI if it has read the previous frame.
    fn publish(&mut self) {
        if !self.dirty || !self.shared.visible.load(Ordering::Acquire) {
            return;
        }
        self.dirty = false;
        let frame = Arc::new(self.engine.frame());
        let (cols, rows) = (frame.cols, frame.rows);
        *self.shared.frame.lock().unwrap_or_else(|e| e.into_inner()) = frame;
        self.shared.size.store(pack(cols, rows), Ordering::Release);
        if !self.shared.unread.swap(true, Ordering::AcqRel) {
            let wake = self.shared.wake.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(wake) = wake {
                wake();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TerminalThemeMode;
    use crate::terminal::engine::{Scroll, TextScope};
    use crate::terminal::frame::GridPoint;
    use crate::terminal::input::{Key, KeyInput, Mods};
    use crate::terminal::theme::builtin_colors;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn cfg(cols: u16, rows: u16) -> TerminalConfig {
        TerminalConfig {
            cols,
            rows,
            scrollback_lines: 10_000,
            colors: builtin_colors(TerminalThemeMode::AntigravityDark).unwrap(),
        }
    }

    /// Waits until all fed output is in the published frame, then makes a
    /// round trip through the thread so earlier control messages are applied.
    async fn settle(h: &TerminalHandle) {
        while h.pending_bytes() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let _ = h.text(TextScope::Screen).await;
    }

    async fn recv_within(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>) -> Vec<u8> {
        tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("timed out waiting for bytes")
            .expect("channel closed")
    }

    fn key(k: Key, text: Option<&str>) -> KeyInput {
        KeyInput { key: k, mods: Mods::default(), text: text.map(str::to_string) }
    }

    #[tokio::test]
    async fn fed_bytes_show_up_in_the_published_frame() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        h.feed(b"hello".to_vec()).await;
        settle(&h).await;
        assert!(h.text(TextScope::Screen).await.contains("hello"));
        assert_eq!(h.frame().lines[0].runs[0].text.trim_end(), "hello");
    }

    #[tokio::test]
    async fn output_still_queued_is_written_before_the_notice() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        h.feed_local(b"queued line\r\n$ ".to_vec());
        h.notice("note".to_string());
        h.feed_local(b"typed".to_vec());
        settle(&h).await;
        assert_eq!(h.text(TextScope::Screen).await.trim_end(), "queued line\nnote\n$ typed");
    }

    #[tokio::test]
    async fn a_notice_is_not_logged_and_not_sent() {
        let (h, mut rx) = spawn_terminal(cfg(80, 24));
        let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
        let sink = seen.clone();
        h.add_output_tap(move |bytes| sink.lock().unwrap().extend_from_slice(bytes));
        h.feed(b"$ ".to_vec()).await;
        h.notice("\x1b[32mnote\x1b[0m".to_string());
        settle(&h).await;
        assert!(h.text(TextScope::Screen).await.contains("note"));
        assert_eq!(seen.lock().unwrap().as_slice(), b"$ ");
        assert!(rx.try_recv().is_err(), "nothing goes to the connection");
        assert_eq!(h.pending_bytes(), 0);
    }

    #[tokio::test]
    async fn the_output_tap_sees_fed_bytes_but_not_replies() {
        let (h, mut rx) = spawn_terminal(cfg(80, 24));
        let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
        let sink = seen.clone();
        h.add_output_tap(move |bytes| sink.lock().unwrap().extend_from_slice(bytes));
        h.feed(b"ab[6n".to_vec()).await;
        h.feed(b"cd".to_vec()).await;
        settle(&h).await;
        assert_eq!(recv_within(&mut rx).await, b"[1;3R");
        assert_eq!(seen.lock().unwrap().as_slice(), b"ab[6ncd");
    }

    #[tokio::test]
    async fn local_writes_reach_the_screen_but_not_the_output_tap() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
        let sink = seen.clone();
        h.add_output_tap(move |bytes| sink.lock().unwrap().extend_from_slice(bytes));
        h.feed(b"ab".to_vec()).await;
        h.feed_local(b"LOCAL".to_vec());
        h.feed(b"cd".to_vec()).await;
        settle(&h).await;
        assert_eq!(seen.lock().unwrap().as_slice(), b"abcd");
        assert!(h.text(TextScope::Screen).await.contains("abLOCALcd"));
    }

    #[tokio::test]
    async fn every_tap_sees_fed_bytes_none_see_local_writes_and_removed_taps_stop() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        let (a, b) = (Arc::new(Mutex::new(Vec::<u8>::new())), Arc::new(Mutex::new(Vec::<u8>::new())));
        let (sa, sb) = (a.clone(), b.clone());
        let ida = h.add_output_tap(move |x| sa.lock().unwrap().extend_from_slice(x));
        h.add_output_tap(move |x| sb.lock().unwrap().extend_from_slice(x));
        h.feed(b"one".to_vec()).await;
        h.feed_local(b"LOCAL".to_vec());
        settle(&h).await;
        h.remove_output_tap(ida);
        h.feed(b"two".to_vec()).await;
        settle(&h).await;
        assert_eq!(a.lock().unwrap().as_slice(), b"one");
        assert_eq!(b.lock().unwrap().as_slice(), b"onetwo");
    }

    #[tokio::test]
    async fn keys_and_replies_come_out_of_the_receiver() {
        let (h, mut rx) = spawn_terminal(cfg(80, 24));
        h.key(key(Key::Enter, None));
        assert_eq!(recv_within(&mut rx).await, b"\r");
        h.feed(b"\x1b[6n".to_vec()).await;
        assert_eq!(recv_within(&mut rx).await, b"\x1b[1;1R");
    }

    async fn fill_scrollback(h: &TerminalHandle) {
        let mut out = Vec::new();
        for i in 0..50 {
            out.extend_from_slice(format!("row{i}\r\n").as_bytes());
        }
        h.feed(out).await;
        settle(h).await;
    }

    #[tokio::test]
    async fn typing_returns_to_the_bottom() {
        let (h, _rx) = spawn_terminal(cfg(20, 5));
        fill_scrollback(&h).await;
        h.scroll(Scroll::Lines(-10));
        settle(&h).await;
        assert!(!h.frame().at_bottom);
        h.key(key(Key::Char('a'), Some("a")));
        settle(&h).await;
        assert!(h.frame().at_bottom);
    }

    #[tokio::test]
    async fn wheel_scrolls_scrollback_on_the_main_screen_and_sends_arrows_on_the_alt_screen() {
        let (h, mut rx) = spawn_terminal(cfg(20, 5));
        let at = GridPoint { col: 1, row: 1 };
        fill_scrollback(&h).await;

        h.wheel(-3, at, Mods::default());
        settle(&h).await;
        assert!(!h.frame().at_bottom);
        assert!(rx.try_recv().is_err(), "main screen wheel must not send bytes");

        h.feed(b"\x1b[?1049h".to_vec()).await;
        settle(&h).await;
        h.wheel(-3, at, Mods::default());
        let mut got = Vec::new();
        while got.len() < 9 {
            got.extend(recv_within(&mut rx).await);
        }
        assert_eq!(got, b"\x1b[A\x1b[A\x1b[A");

        h.feed(b"\x1b[?1000h\x1b[?1006h".to_vec()).await;
        settle(&h).await;
        h.wheel(-1, at, Mods::default());
        let report = recv_within(&mut rx).await;
        assert!(report.starts_with(b"\x1b[<64;"), "got {:?}", String::from_utf8_lossy(&report));
    }

    #[tokio::test]
    async fn a_flood_is_bounded_and_input_still_gets_through() {
        let (h, mut rx) = spawn_terminal(cfg(120, 40));
        let feeder = {
            let h = h.clone();
            tokio::spawn(async move {
                let chunk = vec![b'x'; 64 * 1024];
                for _ in 0..512 {
                    h.feed(chunk.clone()).await;
                }
            })
        };
        let mut peak = 0;
        let mut key_seen = false;
        h.key(key(Key::Char('q'), Some("q")));
        while !feeder.is_finished() {
            peak = peak.max(h.pending_bytes());
            if let Ok(b) = rx.try_recv() {
                key_seen |= b == b"q";
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(peak <= HIGH_WATER_BYTES + 64 * 1024, "peak {peak}");
        assert!(key_seen || rx.try_recv().map(|b| b == b"q").unwrap_or(false));
    }

    #[tokio::test]
    async fn text_is_answered_during_a_sustained_flood() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        h.feed(b"marker-before-flood
".to_vec()).await;
        let feeder = {
            let h = h.clone();
            tokio::spawn(async move {
                let chunk = vec![b'z'; 64 * 1024];
                loop {
                    h.feed(chunk.clone()).await;
                }
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let answered = tokio::time::timeout(Duration::from_secs(5), h.text(TextScope::Screen)).await;
        feeder.abort();
        assert!(answered.is_ok(), "text() starved by the flood");
    }

    #[tokio::test]
    async fn wake_fires_once_until_the_frame_is_read_and_never_while_hidden() {
        let (h, _rx) = spawn_terminal(cfg(40, 5));
        let wakes = Arc::new(AtomicUsize::new(0));
        {
            let wakes = wakes.clone();
            h.on_frame(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            });
        }
        for chunk in [&b"one "[..], b"two ", b"three "] {
            h.feed(chunk.to_vec()).await;
            settle(&h).await;
        }
        assert_eq!(wakes.load(Ordering::SeqCst), 1);

        let _ = h.frame();
        h.feed(b"four ".to_vec()).await;
        settle(&h).await;
        assert_eq!(wakes.load(Ordering::SeqCst), 2);

        let _ = h.frame();
        h.set_visible(false);
        h.feed(b"hidden-output".to_vec()).await;
        settle(&h).await;
        assert_eq!(wakes.load(Ordering::SeqCst), 2);
        assert!(h.text(TextScope::Screen).await.contains("hidden-output"));

        h.set_visible(true);
        settle(&h).await;
        assert_eq!(wakes.load(Ordering::SeqCst), 3, "showing a changed terminal publishes it");
        assert!(h.frame().lines[0].runs.iter().any(|r| r.text.contains("hidden-output")));
    }

    #[tokio::test]
    async fn key_press_without_screen_change_publishes_no_frame() {
        let (h, _rx) = spawn_terminal(cfg(40, 5));
        let wakes = Arc::new(AtomicUsize::new(0));
        {
            let wakes = wakes.clone();
            h.on_frame(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            });
        }
        h.feed(b"prompt$ ".to_vec()).await;
        settle(&h).await;
        let _ = h.frame();
        let before = wakes.load(Ordering::SeqCst);
        h.key(key(Key::F(24), None));
        settle(&h).await;
        assert_eq!(wakes.load(Ordering::SeqCst), before, "an ignored key must not wake the UI");
    }

    #[tokio::test]
    async fn key_press_while_scrolled_back_still_publishes_the_jump_to_bottom() {
        let (h, _rx) = spawn_terminal(cfg(40, 3));
        let wakes = Arc::new(AtomicUsize::new(0));
        {
            let wakes = wakes.clone();
            h.on_frame(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            });
        }
        let mut text = String::new();
        for i in 0..30 {
            text.push_str(&format!("line {i}\r\n"));
        }
        h.feed(text.into_bytes()).await;
        h.scroll(Scroll::Top);
        settle(&h).await;
        assert!(!h.frame().at_bottom);
        let before = wakes.load(Ordering::SeqCst);
        h.key(key(Key::F(24), None));
        settle(&h).await;
        assert!(wakes.load(Ordering::SeqCst) > before);
        assert!(h.frame().at_bottom);
    }

    #[tokio::test]
    async fn resize_reaches_the_engine() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        h.resize(100, 30, 8, 16);
        settle(&h).await;
        assert_eq!(h.size(), (100, 30));
        assert_eq!(h.frame().cols, 100);
        h.resize(0, 0, 0, 0);
        settle(&h).await;
        assert_eq!(h.size(), (1, 1));
    }

    #[test]
    fn feed_blocking_works_from_a_plain_thread() {
        let (h, _rx) = spawn_terminal(cfg(80, 24));
        let h2 = h.clone();
        std::thread::spawn(move || {
            for _ in 0..40 {
                h2.feed_blocking(vec![b'y'; 64 * 1024]);
            }
            h2.feed_blocking(b"\r\nblocking-done".to_vec());
        })
        .join()
        .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async {
            settle(&h).await;
            assert!(h.text(TextScope::Screen).await.contains("blocking-done"));
        });
    }

    #[tokio::test]
    async fn the_probe_reads_the_live_screen_while_scrolled_back() {
        let (h, _rx) = spawn_terminal(cfg(20, 5));
        let lines: Vec<String> = (1..=50).map(|n| format!("line {n}")).collect();
        h.feed(lines.join("\r\n").into_bytes()).await;
        // Controls overtake output that is still queued.
        settle(&h).await;
        h.scroll(Scroll::Top);
        settle(&h).await;
        let shown = |h: &TerminalHandle| h.frame().lines[0].runs.iter().map(|r| r.text.clone()).collect::<String>();
        assert_eq!(shown(&h).trim_end(), "line 1");
        let probe = h.probe().await.expect("an answer");
        assert_eq!(probe.screen.trim_end(), "line 46\nline 47\nline 48\nline 49\nline 50");
        // Reading did not move what the person looks at.
        h.feed(b"\x1b[0m".to_vec()).await;
        settle(&h).await;
        assert_eq!(shown(&h).trim_end(), "line 1");
    }

    #[tokio::test]
    async fn the_probe_keeps_blank_rows_and_does_not_join_wrapped_ones() {
        let (h, _rx) = spawn_terminal(cfg(5, 6));
        h.feed(b"abcdefg\r\n\r\nx".to_vec()).await;
        assert_eq!(h.probe().await.unwrap().screen.trim_end(), "abcde\nfg\n\nx");
    }

    #[tokio::test]
    async fn a_hidden_terminal_answers_the_probe() {
        let (h, _rx) = spawn_terminal(cfg(20, 5));
        h.set_visible(false);
        h.feed("\x1b]0;✳ Fix login\x07hello".as_bytes().to_vec()).await;
        let probe = h.probe().await.expect("an answer");
        assert_eq!(probe.title, "✳ Fix login");
        assert!(probe.screen.contains("hello"), "{probe:?}");
        h.shutdown();
    }

    #[tokio::test]
    async fn activity_grows_with_output_only() {
        let (h, _rx) = spawn_terminal(cfg(20, 5));
        h.feed(b"one".to_vec()).await;
        settle(&h).await;
        let was = h.activity();
        assert!(was > 0);
        h.key(key(Key::Char('a'), Some("a")));
        h.resize(30, 6, 8, 16);
        h.scroll(Scroll::Top);
        settle(&h).await;
        assert_eq!(h.activity(), was, "no output came");
        h.feed(b"two".to_vec()).await;
        settle(&h).await;
        let fed = h.activity();
        assert!(fed > was);
        h.feed_local(b"three".to_vec());
        settle(&h).await;
        assert!(h.activity() > fed);
    }

    #[tokio::test]
    async fn shutdown_stops_the_thread_and_later_calls_do_not_panic() {
        let (h, mut rx) = spawn_terminal(cfg(80, 24));
        h.feed(b"before".to_vec()).await;
        settle(&h).await;
        h.shutdown();
        // The reply channel closes once the thread has exited.
        let closed = tokio::time::timeout(Duration::from_secs(5), async {
            while rx.recv().await.is_some() {}
        })
        .await;
        assert!(closed.is_ok(), "thread did not exit");
        h.feed(b"after".to_vec()).await;
        h.feed_blocking(b"after".to_vec());
        h.key(key(Key::Enter, None));
        h.resize(10, 10, 8, 16);
        assert_eq!(h.text(TextScope::Screen).await, "");
        assert_eq!(h.selection_text().await, None);
        assert_eq!(h.probe().await, None);
        assert!(h.frame().lines[0].runs[0].text.starts_with("before"));
        h.shutdown();
    }
}
