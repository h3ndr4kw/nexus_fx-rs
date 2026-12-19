//! The queue of copies and moves (`TransferManager`). Tabs only put jobs
//! in; a job belongs to the app, and goes on when its tab is closed.
//!
//! Jobs that touch one node run one after another, in the order they
//! came; otherwise up to `MAX_RUNNING` run at once.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use crate::files::entry::FileEntry;
use crate::files::local::FilesError;
use crate::files::remote::{NodeTarget, RemoteLink};
use crate::files::transfer::control::{CANCELLED, Control};
use crate::files::transfer::engine::{Carried, End, Plan, carry, leaf, windows_name};

pub const MAX_RUNNING: usize = 3;
/// How long a job that ended well stays in the list.
pub const LINGER: Duration = Duration::from_secs(5);
/// The least time between two reports of one job's progress.
const REPORT_EVERY: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    Queued,
    Running,
    Completed,
    Cancelled,
    Failed,
}

/// What to do with a name that is taken where the item is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    /// The file gives way; a folder is removed first.
    Replace,
    Skip,
    /// Under a free name beside it: `a (1).txt`.
    KeepBoth,
}

/// A name that is taken, waiting for the user's word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferConflict {
    pub item_name: String,
    pub dest_path: String,
    pub existing_is_dir: bool,
    /// The items after this one: "apply to all" is offered when any.
    pub remaining_items: usize,
}

/// What to carry, from where, to where.
#[derive(Clone, Debug)]
pub struct TransferRequest {
    pub items: Vec<FileEntry>,
    pub src: NodeTarget,
    pub src_dir: String,
    pub dst: NodeTarget,
    pub dst_dir: String,
    pub is_move: bool,
    /// Who asked: a tab tells its own jobs by it.
    pub owner: Option<u64>,
}

/// A job as it is now.
#[derive(Clone, Debug)]
pub struct TransferSnapshot {
    pub id: u64,
    pub request: TransferRequest,
    pub status: TransferStatus,
    /// 0 to 1, over all items.
    pub progress: f64,
    pub completed_items: usize,
    pub current_file: String,
    pub current_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub conflict: Option<TransferConflict>,
    pub transferred: Vec<String>,
    pub skipped: Vec<String>,
    pub error: Option<String>,
    pub cancel_requested: bool,
    /// A pause was asked for.
    pub paused: bool,
    /// The job stands still at it.
    pub halted: bool,
    pub eta: Option<Duration>,
    /// Links to folders that were not followed.
    pub links: usize,
    /// Names this computer cannot give a file.
    pub unnamed: usize,
    /// Moved items whose source was kept, as not all of it arrived.
    pub kept: usize,
    /// Time spent transferring, pauses left out; for a job that ended, until it ended.
    pub active_elapsed: Duration,
}

impl TransferSnapshot {
    pub fn total_items(&self) -> usize {
        self.request.items.len()
    }

    pub fn is_active(&self) -> bool {
        matches!(self.status, TransferStatus::Queued | TransferStatus::Running)
    }

    pub fn needs_attention(&self) -> bool {
        self.is_active() && self.conflict.is_some()
    }

    pub fn is_paused(&self) -> bool {
        self.is_active() && self.paused
    }

    pub fn can_pause(&self) -> bool {
        self.status == TransferStatus::Running && !self.cancel_requested && !self.paused && !self.needs_attention()
    }

    /// `Copying a.txt` / `Moving 3 items`.
    pub fn title(&self) -> String {
        let verb = if self.request.is_move { "Moving" } else { "Copying" };
        match self.request.items.as_slice() {
            [one] => format!("{verb} {}", leaf(&one.path, self.request.src.is_local())),
            items => format!("{verb} {} items", items.len()),
        }
    }

    pub fn dest_label(&self) -> String {
        let (dst, dir) = (&self.request.dst, &self.request.dst_dir);
        if dst.is_local() { dir.clone() } else { format!("{}:{dir}", dst.label()) }
    }

    /// The items a retry would carry: neither arrived nor passed over.
    pub fn retryable(&self) -> Vec<FileEntry> {
        if !matches!(self.status, TransferStatus::Failed | TransferStatus::Cancelled) {
            return Vec::new();
        }
        let done: HashSet<&String> = self.transferred.iter().chain(&self.skipped).collect();
        self.request.items.iter().filter(|item| !done.contains(&item.path)).cloned().collect()
    }

    /// One line on how the job ended, or what it is doing.
    pub fn result_summary(&self) -> String {
        let (past, noun) = if self.request.is_move { ("Moved", "Move") } else { ("Copied", "Copy") };
        match self.status {
            TransferStatus::Completed => {
                let mut text = format!("{past} {} item(s)", self.transferred.len());
                if !self.skipped.is_empty() {
                    text.push_str(&format!(", skipped {}", self.skipped.len()));
                }
                text.push_str(&format!(" to {}", self.dest_label()));
                if self.unnamed > 0 {
                    text.push_str(&format!(", {} not valid on Windows", self.unnamed));
                }
                if self.links > 0 {
                    text.push_str(&format!(", {} link(s) not followed", self.links));
                }
                if self.kept > 0 {
                    text.push_str(&format!(", {} source(s) kept", self.kept));
                }
                text
            }
            TransferStatus::Cancelled => {
                format!("{noun} cancelled ({}/{} items transferred)", self.transferred.len(), self.total_items())
            }
            TransferStatus::Failed => format!("{noun} failed: {}", self.error.as_deref().unwrap_or("unknown error")),
            TransferStatus::Queued => format!("Queued: {}", self.title()),
            TransferStatus::Running => self.title(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum TransferEvent {
    /// The list or a job in it changed.
    Changed,
    /// A job ended; it is told once.
    Finished(Box<TransferSnapshot>),
}

/// Where the connections of nodes come from.
pub(crate) trait Nodes: Send + Sync + 'static {
    fn link<'a>(&'a self, target: &'a NodeTarget) -> Pin<Box<dyn Future<Output = Result<Arc<RemoteLink>, FilesError>> + Send + 'a>>;
}

struct Job {
    id: u64,
    request: TransferRequest,
    control: Control,
    status: TransferStatus,
    progress: f64,
    completed_items: usize,
    current_file: String,
    current_bytes: Option<u64>,
    total_bytes: Option<u64>,
    conflict: Option<(TransferConflict, oneshot::Sender<ConflictChoice>)>,
    /// The answer for every name still to clash.
    policy: Option<ConflictChoice>,
    transferred: Vec<String>,
    skipped: Vec<String>,
    error: Option<String>,
    started: Option<Instant>,
    finished: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
    last_report: Option<Instant>,
    links: usize,
    unnamed: usize,
    kept: usize,
}

impl Job {
    fn is_active(&self) -> bool {
        matches!(self.status, TransferStatus::Queued | TransferStatus::Running)
    }

    /// The nodes the job talks to. One that stays on this computer has none.
    fn lanes(&self) -> Vec<String> {
        [&self.request.src, &self.request.dst].into_iter().filter_map(NodeTarget::link_key).collect()
    }

    fn active_elapsed(&self) -> Duration {
        let Some(started) = self.started else { return Duration::ZERO };
        let end = self.finished.unwrap_or_else(Instant::now);
        let paused_now = self.paused_at.map(|at| end.saturating_duration_since(at)).unwrap_or_default();
        end.saturating_duration_since(started).saturating_sub(self.paused_total + paused_now)
    }

    fn snapshot(&self) -> TransferSnapshot {
        let paused = self.control.is_paused();
        let attention = self.is_active() && self.conflict.is_some();
        let eta = (self.status == TransferStatus::Running && !attention && !paused && self.started.is_some() && self.progress >= 0.02)
            .then(|| self.active_elapsed().mul_f64((1.0 - self.progress) / self.progress));
        TransferSnapshot {
            id: self.id,
            request: self.request.clone(),
            status: self.status,
            progress: self.progress,
            completed_items: self.completed_items,
            current_file: self.current_file.clone(),
            current_bytes: self.current_bytes,
            total_bytes: self.total_bytes,
            conflict: self.conflict.as_ref().map(|(conflict, _)| conflict.clone()),
            transferred: self.transferred.clone(),
            skipped: self.skipped.clone(),
            error: self.error.clone(),
            cancel_requested: self.control.is_cancelled(),
            paused,
            halted: self.control.is_halted(),
            eta,
            links: self.links,
            unnamed: self.unnamed,
            kept: self.kept,
            active_elapsed: self.active_elapsed(),
        }
    }
}

#[derive(Default)]
struct State {
    jobs: Vec<Job>,
    next_id: u64,
}

type Emit = Box<dyn Fn(TransferEvent) + Send + Sync>;

pub(crate) struct Center {
    me: Weak<Center>,
    state: Mutex<State>,
    emit: Emit,
    nodes: Arc<dyn Nodes>,
    runtime: tokio::runtime::Handle,
    linger: Option<Duration>,
}

/// The first free name like `report (1).pdf`. A folder keeps its dots.
pub fn unique_name(name: &str, is_dir: bool, taken: &HashSet<String>, key: impl Fn(&str) -> String) -> String {
    let dot = if is_dir { None } else { name.rfind('.') };
    let (stem, ext) = match dot {
        Some(dot) if dot > 0 && dot < name.len() - 1 => name.split_at(dot),
        _ => (name, ""),
    };
    (1..).map(|n| format!("{stem} ({n}){ext}")).find(|candidate| !taken.contains(&key(candidate))).expect("a number is always free")
}

fn name_key(local: bool, name: &str) -> String {
    if local && cfg!(windows) { name.to_lowercase() } else { name.to_string() }
}

/// Whether two paths of one place name one thing.
fn same_path(local: bool, a: &str, b: &str) -> bool {
    let norm = |path: &str| {
        let path = path.replace('\\', "/");
        let path = if path.len() > 1 { path.trim_end_matches('/').to_string() } else { path };
        if local && cfg!(windows) { path.to_lowercase() } else { path }
    };
    norm(a) == norm(b)
}

/// Whether `child` is `parent` or lies below it.
pub(crate) fn inside(local: bool, parent: &str, child: &str) -> bool {
    let norm = |path: &str| {
        let path = if local { path.replace('\\', "/") } else { path.to_string() };
        let path = if path.len() > 1 { path.trim_end_matches('/').to_string() } else { path };
        if local && cfg!(windows) { path.to_lowercase() } else { path }
    };
    let (parent, child) = (norm(parent), norm(child));
    child == parent || parent == "/" || child.starts_with(&format!("{parent}/"))
}

impl Center {
    pub(crate) fn new(
        runtime: tokio::runtime::Handle,
        nodes: Arc<dyn Nodes>,
        linger: Option<Duration>,
        emit: impl Fn(TransferEvent) + Send + Sync + 'static,
    ) -> Arc<Center> {
        Arc::new_cyclic(|me| Center { me: me.clone(), state: Mutex::default(), emit: Box::new(emit), nodes, runtime, linger })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        (self.emit)(TransferEvent::Changed);
    }

    pub(crate) fn snapshots(&self) -> Vec<TransferSnapshot> {
        self.state().jobs.iter().map(Job::snapshot).collect()
    }

    pub(crate) fn has_active(&self) -> bool {
        self.state().jobs.iter().any(Job::is_active)
    }

    /// Puts a job in the queue and returns at once.
    pub(crate) fn enqueue(&self, request: TransferRequest) -> u64 {
        let id = {
            let mut state = self.state();
            state.next_id += 1;
            let id = state.next_id;
            let me = self.me.clone();
            // A loop stopping at a pause, or leaving it, is news.
            let control = Control::new(move || {
                if let Some(center) = me.upgrade() {
                    center.changed();
                }
            });
            let current_file = request.items.first().map(|item| leaf(&item.path, request.src.is_local()).to_string());
            state.jobs.push(Job {
                id,
                current_file: current_file.unwrap_or_default(),
                request,
                control,
                status: TransferStatus::Queued,
                progress: 0.0,
                completed_items: 0,
                current_bytes: None,
                total_bytes: None,
                conflict: None,
                policy: None,
                transferred: Vec::new(),
                skipped: Vec::new(),
                error: None,
                started: None,
                finished: None,
                paused_at: None,
                paused_total: Duration::ZERO,
                last_report: None,
                links: 0,
                unnamed: 0,
                kept: 0,
            });
            id
        };
        self.start_what_can();
        self.changed();
        id
    }

    /// Starts every queued job that has a free slot and whose nodes no
    /// earlier job is still using or waiting for.
    fn start_what_can(&self) {
        let mut starting = Vec::new();
        {
            let mut state = self.state();
            let mut running = state.jobs.iter().filter(|job| job.status == TransferStatus::Running).count();
            let mut claimed: HashSet<String> = HashSet::new();
            for job in &mut state.jobs {
                if !job.is_active() {
                    continue;
                }
                let lanes = job.lanes();
                let free = !lanes.iter().any(|lane| claimed.contains(lane));
                claimed.extend(lanes);
                if job.status == TransferStatus::Queued && free && running < MAX_RUNNING {
                    job.status = TransferStatus::Running;
                    job.started = Some(Instant::now());
                    running += 1;
                    starting.push(job.id);
                }
            }
        }
        for id in starting {
            let Some(center) = self.me.upgrade() else { return };
            self.runtime.spawn(async move {
                let outcome = center.run(id).await;
                center.finish(id, outcome);
            });
        }
    }

    fn with_job<T>(&self, id: u64, f: impl FnOnce(&mut Job) -> T) -> Option<T> {
        self.state().jobs.iter_mut().find(|job| job.id == id).map(f)
    }

    /// Changes a running job and tells of it: always when `force`, else
    /// not more often than `REPORT_EVERY`.
    fn report(&self, id: u64, force: bool, f: impl FnOnce(&mut Job)) {
        let tell = self.with_job(id, |job| {
            if job.control.is_cancelled() {
                return false;
            }
            f(job);
            let now = Instant::now();
            let due = force || job.last_report.is_none_or(|last| now.duration_since(last) >= REPORT_EVERY);
            if due {
                job.last_report = Some(now);
            }
            due
        });
        if tell == Some(true) {
            self.changed();
        }
    }

    async fn end_for(&self, target: &NodeTarget, control: &Control) -> Result<End, FilesError> {
        if target.is_local() {
            return Ok(End::Local);
        }
        tokio::select! {
            biased;
            _ = control.cancelled() => Err(FilesError::new(CANCELLED)),
            link = self.nodes.link(target) => Ok(End::Node(link?)),
        }
    }

    /// Waits for the user's word on a name that is taken.
    async fn ask(&self, id: u64, control: &Control, conflict: TransferConflict) -> Result<ConflictChoice, FilesError> {
        let (answer, asked) = oneshot::channel();
        let policy = self.with_job(id, |job| {
            if job.policy.is_none() {
                job.conflict = Some((conflict, answer));
            }
            job.policy
        });
        if let Some(Some(policy)) = policy {
            return Ok(policy);
        }
        self.changed();
        let choice = tokio::select! {
            choice = asked => choice.ok(),
            _ = control.cancelled() => None,
        };
        self.with_job(id, |job| job.conflict = None);
        control.check()?;
        choice.ok_or_else(|| FilesError::new(CANCELLED))
    }

    async fn run(&self, id: u64) -> Result<(), FilesError> {
        let Some((request, control)) = self.with_job(id, |job| (job.request.clone(), job.control.clone())) else {
            return Ok(());
        };
        self.changed();
        let src = self.end_for(&request.src, &control).await?;
        let dst = self.end_for(&request.dst, &control).await?;
        let same = request.src.same_target(&request.dst);
        // One host, user and port, even through two sessions: the same files.
        let same_place = same || matches!((request.src.endpoint(), request.dst.endpoint()), (Some(a), Some(b)) if a == b);
        let (src_local, dst_local) = (src.is_local(), dst.is_local());
        let total = request.items.len();
        let ratio = |done: f64| if total == 0 { 1.0 } else { (done / total as f64).clamp(0.0, 1.0) };
        // What is where the items go: asked once, when first needed.
        let mut existing: Option<HashMap<String, bool>> = None;

        for (i, item) in request.items.iter().enumerate() {
            // Also where a copy the node makes itself takes a pause.
            control.checkpoint().await?;
            let name = leaf(&item.path, src_local).to_string();
            self.report(id, true, |job| {
                job.current_file = name.clone();
                job.completed_items = i;
                job.progress = ratio(i as f64);
                job.current_bytes = None;
                job.total_bytes = None;
            });
            let pass = |unnamed: usize, links: usize| {
                self.report(id, true, |job| {
                    job.skipped.push(item.path.clone());
                    job.unnamed += unnamed;
                    job.links += links;
                    job.completed_items = i + 1;
                    job.progress = ratio((i + 1) as f64);
                });
            };
            let straight = dst.child(&request.dst_dir, &name);
            // A copy onto itself would empty the file; a move is nothing.
            if same_place && same_path(dst_local, &straight, &item.path) {
                pass(0, 0);
                continue;
            }
            // Into itself: the copy would grow inside what it copies, and a
            // move would then remove both.
            if same_place && inside(dst_local, &item.path, &request.dst_dir) {
                let verb = if request.is_move { "move" } else { "copy" };
                return Err(FilesError(format!("Cannot {verb} '{name}' into itself or one of its subfolders.")));
            }
            if dst_local && !windows_name(&name) {
                pass(1, 0);
                continue;
            }
            if existing.is_none() {
                let names = tokio::select! {
                    biased;
                    _ = control.cancelled() => return Err(FilesError::new(CANCELLED)),
                    names = dst.names(&request.dst_dir) => names?,
                };
                existing = Some(names.into_iter().map(|(name, is_dir)| (name_key(dst_local, &name), is_dir)).collect());
            }
            let known = existing.as_mut().expect("listed above");
            let mut dest_name = name.clone();
            let mut replace = None;
            if let Some(&existing_is_dir) = known.get(&name_key(dst_local, &name)) {
                let conflict = TransferConflict {
                    item_name: name.clone(),
                    dest_path: straight.clone(),
                    existing_is_dir,
                    remaining_items: total - i - 1,
                };
                match self.ask(id, &control, conflict).await? {
                    ConflictChoice::Skip => {
                        pass(0, 0);
                        continue;
                    }
                    ConflictChoice::KeepBoth => {
                        // The names still to come stay free too.
                        let mut taken: HashSet<String> = known.keys().cloned().collect();
                        taken.extend(request.items[i + 1..].iter().map(|later| name_key(dst_local, leaf(&later.path, src_local))));
                        dest_name = unique_name(&name, item.is_dir, &taken, |n| name_key(dst_local, n));
                    }
                    ConflictChoice::Replace => {
                        // Replacing what holds the item would remove the item.
                        if same_place && inside(dst_local, &straight, &item.path) {
                            return Err(FilesError(format!("Cannot replace '{name}': it holds the item being carried.")));
                        }
                        replace = Some(existing_is_dir);
                    }
                }
                self.changed();
            }
            let to = dst.child(&request.dst_dir, &dest_name);
            let plan = Plan { src: &src, dst: &dst, same, from: &item.path, to: &to, is_move: request.is_move, replace };
            let mut bytes = |sent: u64, size: u64| {
                let part = if size > 0 { (sent as f64 / size as f64).clamp(0.0, 1.0) } else { 0.0 };
                self.report(id, sent >= size, |job| {
                    job.progress = ratio(i as f64 + part);
                    job.current_bytes = Some(sent);
                    job.total_bytes = Some(size);
                });
            };
            let Carried { link_itself, links, unnamed, kept } = carry(plan, &control, &mut bytes).await?;
            if link_itself {
                pass(0, 1);
                continue;
            }
            known.insert(name_key(dst_local, &dest_name), item.is_dir);
            self.report(id, true, |job| {
                job.transferred.push(item.path.clone());
                job.links += links;
                job.unnamed += unnamed;
                job.kept += usize::from(kept);
                job.completed_items = i + 1;
                job.progress = ratio((i + 1) as f64);
            });
        }
        Ok(())
    }

    fn finish(&self, id: u64, outcome: Result<(), FilesError>) {
        let snapshot = self.with_job(id, |job| {
            // Cancelled while it waited, and started in the same breath:
            // it has ended once already.
            if !job.is_active() {
                return None;
            }
            job.status = match outcome {
                Ok(()) => {
                    job.progress = 1.0;
                    job.completed_items = job.request.items.len();
                    TransferStatus::Completed
                }
                // What closing a channel under a transfer says is the cancel.
                Err(_) if job.control.is_cancelled() => TransferStatus::Cancelled,
                Err(error) => {
                    job.error = Some(error.to_string());
                    TransferStatus::Failed
                }
            };
            job.conflict = None;
            let now = Instant::now();
            job.finished = Some(now);
            if let Some(at) = job.paused_at.take() {
                job.paused_total += now.saturating_duration_since(at);
            }
            job.control.resume();
            Some(job.snapshot())
        });
        let Some(snapshot) = snapshot.flatten() else { return };
        if let Some(linger) = self.linger.filter(|_| snapshot.status != TransferStatus::Failed)
            && let Some(center) = self.me.upgrade()
        {
            self.runtime.spawn(async move {
                tokio::time::sleep(linger).await;
                center.dismiss(id);
            });
        }
        self.start_what_can();
        (self.emit)(TransferEvent::Finished(Box::new(snapshot)));
        self.changed();
    }

    /// A queued job ends at once; a running one at its next piece.
    pub(crate) fn cancel(&self, id: u64) {
        let queued = self.with_job(id, |job| {
            if !job.is_active() {
                return None;
            }
            job.control.cancel();
            Some(job.status == TransferStatus::Queued)
        });
        match queued.flatten() {
            Some(true) => self.finish(id, Err(FilesError::new(CANCELLED))),
            Some(false) => self.changed(),
            None => {}
        }
    }

    pub(crate) fn pause(&self, id: u64) {
        let paused = self.with_job(id, |job| {
            let can = job.snapshot().can_pause() && job.control.pause();
            if can {
                job.paused_at = Some(Instant::now());
            }
            can
        });
        if paused == Some(true) {
            self.changed();
        }
    }

    pub(crate) fn resume(&self, id: u64) {
        let resumed = self.with_job(id, |job| {
            let resumed = job.is_active() && job.control.resume();
            if resumed && let Some(at) = job.paused_at.take() {
                job.paused_total += at.elapsed();
            }
            resumed
        });
        if resumed == Some(true) {
            self.changed();
        }
    }

    fn active_ids(&self) -> Vec<u64> {
        self.state().jobs.iter().filter(|job| job.is_active()).map(|job| job.id).collect()
    }

    pub(crate) fn pause_all(&self) {
        self.active_ids().into_iter().for_each(|id| self.pause(id));
    }

    pub(crate) fn resume_all(&self) {
        self.active_ids().into_iter().for_each(|id| self.resume(id));
    }

    pub(crate) fn cancel_all(&self) {
        self.active_ids().into_iter().for_each(|id| self.cancel(id));
    }

    /// Takes a job that ended out of the list.
    pub(crate) fn dismiss(&self, id: u64) {
        let gone = {
            let mut state = self.state();
            let before = state.jobs.len();
            state.jobs.retain(|job| job.id != id || job.is_active());
            state.jobs.len() != before
        };
        if gone {
            self.changed();
        }
    }

    pub(crate) fn clear_finished(&self) {
        let gone = {
            let mut state = self.state();
            let before = state.jobs.len();
            state.jobs.retain(Job::is_active);
            state.jobs.len() != before
        };
        if gone {
            self.changed();
        }
    }

    /// A new job for what a failed or cancelled one left undone, in its
    /// place. An item that broke half-way is carried again in full.
    pub(crate) fn retry(&self, id: u64) -> Option<u64> {
        let (remaining, request) = self.with_job(id, |job| (job.snapshot().retryable(), job.request.clone()))?;
        if remaining.is_empty() {
            return None;
        }
        self.dismiss(id);
        Some(self.enqueue(TransferRequest { items: remaining, ..request }))
    }

    /// Answers the name a job waits on; with `for_all`, every later one
    /// of that job too.
    pub(crate) fn resolve(&self, id: u64, choice: ConflictChoice, for_all: bool, dest_path: &str) {
        let answered = self.with_job(id, |job| {
            // The word is for the name that was asked: a second click on a
            // button that has since been given the next name does not answer
            // that one unseen.
            if !job.conflict.as_ref().is_some_and(|(conflict, _)| conflict.dest_path == dest_path) {
                return false;
            }
            let Some((_, answer)) = job.conflict.take() else { return false };
            if for_all {
                job.policy = Some(choice);
            }
            answer.send(choice).is_ok()
        });
        if answered == Some(true) {
            self.changed();
        }
    }

    /// The mean progress of the jobs under way; `None` when there is none.
    pub(crate) fn aggregate_progress(&self) -> Option<f64> {
        let state = self.state();
        let active: Vec<f64> = state.jobs.iter().filter(|job| job.is_active()).map(|job| job.progress).collect();
        (!active.is_empty()).then(|| active.iter().sum::<f64>() / active.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_name_counts_up_before_the_extension() {
        let taken: HashSet<String> = ["a (1).txt", "d (1)"].map(String::from).into();
        let same = |n: &str| n.to_string();
        assert_eq!(unique_name("a.txt", false, &taken, same), "a (2).txt");
        assert_eq!(unique_name("b.tar.gz", false, &taken, same), "b.tar (1).gz");
        assert_eq!(unique_name(".bashrc", false, &taken, same), ".bashrc (1)");
        assert_eq!(unique_name("end.", false, &taken, same), "end. (1)");
        // A folder keeps its dots.
        assert_eq!(unique_name("v1.2", true, &taken, same), "v1.2 (1)");
        assert_eq!(unique_name("d", true, &taken, same), "d (2)");
        let folded: HashSet<String> = ["a (1).txt".to_string()].into();
        assert_eq!(unique_name("A.TXT", false, &folded, |n| n.to_lowercase()), "A (2).TXT");
    }

    #[test]
    fn a_path_is_inside_itself_and_what_it_holds_only() {
        assert!(inside(false, "/a/x", "/a/x"));
        assert!(inside(false, "/a/x", "/a/x/sub/deep"));
        assert!(inside(false, "/a/x/", "/a/x/sub"));
        assert!(inside(false, "/", "/anything"));
        assert!(!inside(false, "/a/x", "/a/xy"));
        assert!(!inside(false, "/a/x", "/a"));
        assert!(!inside(false, "/a/X", "/a/x/sub"));
        assert_eq!(inside(true, r"C:\Dev\x", r"c:/dev/x/sub"), cfg!(windows));
        assert!(!inside(true, r"C:\Dev\x", r"C:\Dev\xy"));
    }

    #[test]
    fn one_place_has_more_than_one_spelling() {
        assert!(same_path(false, "/a/b/", "/a/b"));
        assert!(!same_path(false, "/a/B", "/a/b"));
        assert_eq!(same_path(true, r"C:\Dev\x", "c:/dev/x/"), cfg!(windows));
    }
}
