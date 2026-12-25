//! The headless action surface: opens sessions and ties settings, profiles,
//! known hosts, terminals, connections and session logs together. The UI
//! (and the tests) only talk to a `Workspace` and listen to its events.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Instant;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::agents::AgentInfo;
use crate::agents::watch::{self, Subject};
use crate::connection::local::spawn_local_in;
use crate::connection::ssh::{SshSpec, spawn_ssh};
use crate::connection::{ConnectionHandle, ConnectionIo, ConnectionStatus};
use crate::files::links::LinkCache;
use crate::files::transfer::manager::{Center, Nodes};
use crate::files::transfer::{ConflictChoice, LINGER, TransferEvent, TransferRequest, TransferSnapshot};
use crate::files::text::{self, Loaded, SaveError};
use crate::files::ops::{already_exists, local_create_dir, local_create_file, local_delete, local_rename, no_longer_exists};
use crate::files::{FileEntry, FilesError, NodeTarget, RemoteLink, remote_child, remote_parent, validate_new_name};
use crate::groups::{GroupOp, Groups, GroupsError, availability};
use crate::known_hosts::{HostKeyVerifier, KnownHosts, Prompter};
use crate::paths::{AppPaths, FirstRunImport};
use crate::session_log::{LogFailure, SessionLogger, marker_stamp, session_log_path};
use crate::sessions::SessionsError;
use crate::sessions::manager::{ResolvedRoute, SessionManager};
use crate::sessions::model::{MAX_SCROLLBACK_LINES, MIN_SCROLLBACK_LINES};
use crate::settings::{Settings, SettingsStore, TerminalThemeMode};
use crate::terminal::actor::{TapId, TerminalConfig, TerminalHandle, spawn_terminal};
use crate::terminal::{Scroll, TerminalColors, TextScope, builtin_colors};

/// What the screen gets when `status` arrives (`ssh_tab_view.dart`
/// `_showSessionEndOverlay`, `_onConnectFailure`): the tab covers an ended
/// session, or a failed connect, with its overlay, and the cursor is hidden
/// under it. A stop before any connection is the tab's own bar: nothing.
fn end_screen_text(status: &ConnectionStatus, ever_connected: bool) -> Option<&'static str> {
    match status {
        ConnectionStatus::Stopped { .. } if ever_connected => Some("\x1b[?25l"),
        ConnectionStatus::Failed { .. } => Some("\x1b[?25l"),
        _ => None,
    }
}

/// Who a session talks to, for the status bar (Dart `SshConnection`'s
/// `isLocalShell`, `targetUsername`, `currentHost`, `port`, `jumpClusterHost`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionTarget {
    pub is_local: bool,
    pub username: String,
    /// The host in use: the fallback one when the connection went there.
    pub host: String,
    pub port: u16,
    pub jump_host: Option<String>,
}

/// Dart's `currentHost`: the profile's host, or its fallback once a
/// connection was made through it.
fn host_in_use<'a>(host: &'a str, fallback: Option<&'a str>, used_fallback: bool) -> &'a str {
    match fallback.filter(|f| used_fallback && !f.trim().is_empty()) {
        Some(fallback) => fallback,
        None => host,
    }
}

/// A session's target, fixed when its connection is launched: Dart's
/// `SshConnection` keeps its host, port and user, whatever happens to the
/// profile afterwards.
struct TargetState {
    shown: SessionTarget,
    host: String,
    fallback_host: Option<String>,
}

impl TargetState {
    fn new(is_local: bool, route: &ResolvedRoute) -> Self {
        let target = &route.target;
        let shown = if is_local {
            SessionTarget { is_local: true, username: String::new(), host: String::new(), port: 0, jump_host: None }
        } else {
            SessionTarget {
                is_local: false,
                username: target.username.clone(),
                host: target.host.clone(),
                port: target.port,
                jump_host: route.jump_host.clone(),
            }
        };
        Self { shown, host: target.host.clone(), fallback_host: target.fallback_host.clone() }
    }
}

/// `_restartSession`: the cursor shows again, then the `[SYS]` line.
fn restart_line(host: &str) -> String {
    format!("\r\n\x1b[?25h\x1b[33m[SYS] Restarting session to {host}...\x1b[0m\r\n")
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SessionId(pub u64);

pub struct WorkspaceConfig {
    pub paths: AppPaths,
    pub prompter: Arc<dyn Prompter>,
    /// `None`: the workspace creates and owns a multi-thread runtime (the UI
    /// app). `Some`: it uses that runtime (tests).
    pub runtime: Option<tokio::runtime::Handle>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceEvent {
    StateChanged { id: SessionId, status: ConnectionStatus },
    FrameReady { id: SessionId },
    /// `message` is the core's text; `error` and `disk_full` let the UI
    /// word it as Dart's `_onLogFailure` does.
    LogFailed { id: SessionId, message: String, error: String, disk_full: bool },
    Closed { id: SessionId },
    /// `Workspace::agent` gives something else than before.
    AgentChanged { id: SessionId },
}

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceError {
    #[error("unknown session profile: {0}")]
    UnknownProfile(String),
    #[error("unknown session: {0:?}")]
    UnknownSession(SessionId),
    #[error("session {0:?} is not stopped")]
    NotStopped(SessionId),
    #[error("{0}")]
    Route(#[from] SessionsError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Debug)]
pub struct SessionInfo {
    pub id: SessionId,
    pub profile_id: String,
    pub label: String,
    pub is_local: bool,
    pub status: ConnectionStatus,
}

/// The Dart bounds for a tab's scrollback.
pub fn clamp_scrollback(lines: u32) -> u32 {
    lines.clamp(MIN_SCROLLBACK_LINES, MAX_SCROLLBACK_LINES)
}

const FINISH_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// The groups of `sessions`' folder; off (unread) while the sessions are in
/// the old single file.
fn groups_for(sessions: &SessionManager) -> Groups {
    if sessions.uses_folder() { Groups::load(sessions.storage_folder()) } else { Groups::off(sessions.storage_folder()) }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts `agent` in its session's place and says whether that changed
/// anything. The time goes on while the same agent stays in its state.
fn set_agent(current: &mut Option<(AgentInfo, Instant)>, agent: Option<AgentInfo>) -> bool {
    if current.as_ref().map(|(info, _)| info) == agent.as_ref() {
        return false;
    }
    *current = agent.map(|agent| {
        let since = match current {
            Some((before, since)) if (before.kind, before.state) == (agent.kind, agent.state) => *since,
            _ => Instant::now(),
        };
        (agent, since)
    });
    true
}

/// What makes a session one of the File Explorer's terminals: the folder it
/// opens in and, for a node, how to reach it. Such a session is not a tab of
/// the Nexus page and is not listed with the open sessions.
struct ExplorerShell {
    dir: String,
    spec: Option<SshSpec>,
}

struct Session {
    id: SessionId,
    profile_id: String,
    explorer: Option<ExplorerShell>,
    label: String,
    is_local: bool,
    /// The route the session was last started with. A restart falls back
    /// to it when the profile is gone (deleted, or another sessions folder
    /// was opened): Dart's tab connects again with what its connection
    /// was made with.
    started_with: Mutex<ResolvedRoute>,
    /// Where the current connection goes (`session_target`).
    target: Mutex<TargetState>,
    terminal: TerminalHandle,
    /// The current connection. The terminal's reply pump reads it per
    /// message, so a restart only swaps the handle.
    connection: Arc<Mutex<Option<ConnectionHandle>>>,
    status: Mutex<ConnectionStatus>,
    /// Shared with the terminal's output tap, which writes to whatever is
    /// current.
    log: Arc<Mutex<LogSlot>>,
    /// Counts connections; status from an older one is ignored.
    generation: AtomicU64,
    /// `_wasEverConnected`: the stopped block (and auto-close) only follow
    /// a session that was connected at some point.
    ever_connected: AtomicBool,
    /// The coding agent that runs in it, while it is connected, and since
    /// when it is in its state.
    agent: Mutex<Option<(AgentInfo, Instant)>>,
    /// `Workspace::pin_agent` set the agent: it stays.
    agent_pinned: AtomicBool,
}

/// The log a session writes to now.
#[derive(Default)]
struct LogSlot {
    current: Option<Arc<SessionLogger>>,
    /// The session is gone: no new log may be put here.
    closed: bool,
}

/// Whether two paths name the same file, as far as the text can tell.
fn same_file(a: &Path, b: &Path) -> bool {
    let text = |p: &Path| {
        let full = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let full = full.to_string_lossy().into_owned();
        if cfg!(windows) { full.to_lowercase() } else { full }
    };
    text(a) == text(b)
}

type TransferSubscribers = Arc<Mutex<Vec<UnboundedSender<TransferEvent>>>>;

/// The File Explorer's connections, for the transfers.
struct LinkSource {
    links: Arc<LinkCache>,
    verifier: Arc<HostKeyVerifier>,
}

impl Nodes for LinkSource {
    fn link<'a>(
        &'a self,
        target: &'a NodeTarget,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Arc<RemoteLink>, FilesError>> + Send + 'a>> {
        Box::pin(self.links.get(target, &self.verifier))
    }
}

/// A compress or extract under way; counted until it is dropped, whichever
/// way the job ends (also when the caller stops waiting for it).
struct ArchiveJob(Arc<Inner>);

impl ArchiveJob {
    fn begin(inner: &Arc<Inner>) -> ArchiveJob {
        inner.archive_jobs.fetch_add(1, Ordering::SeqCst);
        ArchiveJob(inner.clone())
    }
}

impl Drop for ArchiveJob {
    fn drop(&mut self) {
        self.0.archive_jobs.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) struct Inner {
    paths: AppPaths,
    settings: Arc<Mutex<SettingsStore>>,
    sessions: Arc<Mutex<SessionManager>>,
    /// The groups of the sessions folder in use (`groups()` follows it).
    groups: Arc<Mutex<Groups>>,
    known_hosts: Arc<Mutex<KnownHosts>>,
    import: Mutex<FirstRunImport>,
    /// Held while the session storage is opened again and swapped in
    /// (`reopen_sessions`, `retry_first_run_import`), so that the manager
    /// that stays is the one opened from the settings read last.
    storage_gate: Mutex<()>,
    verifier: Arc<HostKeyVerifier>,
    runtime: tokio::runtime::Handle,
    owned_runtime: Mutex<Option<tokio::runtime::Runtime>>,
    subscribers: Mutex<Vec<UnboundedSender<WorkspaceEvent>>>,
    open: Mutex<BTreeMap<SessionId, Arc<Session>>>,
    next_id: AtomicU64,
    /// The File Explorer's connections.
    links: Arc<LinkCache>,
    transfers: Arc<Center>,
    transfer_subscribers: TransferSubscribers,
    /// Compress and extract jobs under way.
    archive_jobs: AtomicUsize,
}

impl Inner {
    fn emit(&self, event: WorkspaceEvent) {
        lock(&self.subscribers).retain(|tx| tx.send(event.clone()).is_ok());
    }

    /// Emits an event for a session only while it is open. The check and the
    /// emit share the `open` lock, so nothing for `id` follows its `Closed`.
    fn emit_for(&self, id: SessionId, event: WorkspaceEvent) {
        let open = lock(&self.open);
        if open.contains_key(&id) {
            self.emit(event);
        }
    }

    fn session(&self, id: SessionId) -> Option<Arc<Session>> {
        lock(&self.open).get(&id).cloned()
    }

    /// The sessions that can have an agent now: the connected ones, without
    /// the File Explorer's terminals.
    pub(crate) fn agent_subjects(&self) -> Vec<Subject> {
        lock(&self.open)
            .values()
            .filter(|s| s.explorer.is_none() && matches!(*lock(&s.status), ConnectionStatus::Connected { .. }))
            .map(|s| Subject {
                id: s.id,
                generation: s.generation.load(Ordering::Acquire),
                is_local: s.is_local,
                shell: lock(&s.connection).as_ref().and_then(|c| c.shell_pid()),
                terminal: s.terminal.clone(),
            })
            .collect()
    }

    /// Takes what was found on connection `generation` of a session, unless
    /// that connection is no longer the one in use. `on_status` stores the
    /// status before it takes the agent away, so nothing stays behind.
    pub(crate) fn store_agent(&self, id: SessionId, generation: u64, agent: Option<AgentInfo>) {
        let Some(session) = self.session(id) else { return };
        if session.agent_pinned.load(Ordering::Acquire) {
            return;
        }
        {
            let mut current = lock(&session.agent);
            let connected = matches!(*lock(&session.status), ConnectionStatus::Connected { .. });
            if !connected || session.generation.load(Ordering::Acquire) != generation || !set_agent(&mut current, agent) {
                return;
            }
        }
        self.emit_for(id, WorkspaceEvent::AgentChanged { id });
    }

    fn logs_dir(&self) -> PathBuf {
        let folder = lock(&self.settings).get().logs_folder.clone();
        if folder.trim().is_empty() { self.paths.default_logs_dir() } else { PathBuf::from(folder) }
    }

    /// The entries of `dir` on `target`.
    async fn list_dir(&self, target: &NodeTarget, dir: &str) -> Result<Vec<FileEntry>, FilesError> {
        if target.is_local() {
            let dir = dir.to_string();
            return tokio::task::spawn_blocking(move || crate::files::list_local(&dir))
                .await
                .unwrap_or_else(|_| Err(FilesError::new("The listing was stopped")));
        }
        let link = self.links.get(target, &self.verifier).await?;
        match link.list(dir).await {
            // The connection had gone and nobody knew: once more, on a
            // new one.
            Err(_) if link.is_closed() => {
                drop(link);
                self.links.get(target, &self.verifier).await?.list(dir).await
            }
            listed => listed,
        }
    }

    async fn change(&self, target: &NodeTarget, change: Change) -> Result<(), FilesError> {
        if target.is_local() {
            return tokio::task::spawn_blocking(move || change.local())
                .await
                .unwrap_or_else(|_| Err(FilesError::new("The operation was stopped")));
        }
        // The login has its own limit, and a host key question waits for
        // its answer: neither is counted against the change.
        let link = self.links.get(target, &self.verifier).await?;
        let limit = change.limit();
        let done = async {
            let (link, there) = match link.exists(&change.looked_at()).await {
                // The connection had gone and nobody knew. Nothing is
                // changed yet: once more, on a new one.
                Err(_) if link.is_closed() => {
                    drop(link);
                    let link = self.links.get(target, &self.verifier).await?;
                    let there = link.exists(&change.looked_at()).await?;
                    (link, there)
                }
                there => (link, there?),
            };
            change.remote(&link, there).await
        };
        match tokio::time::timeout(limit, done).await {
            Ok(result) => result,
            Err(_) => Err(FilesError(format!("The node did not answer within {} s", limit.as_secs()))),
        }
    }

    /// The text of the file `path`, if it is UTF-8 text the viewer holds.
    async fn read_file_text(&self, target: &NodeTarget, path: &str, name: &str) -> Result<Loaded, FilesError> {
        if target.is_local() {
            let (path, name) = (path.to_string(), name.to_string());
            return tokio::task::spawn_blocking(move || text::local_read(&path, &name))
                .await
                .unwrap_or_else(|_| Err(FilesError::new("The read was stopped")));
        }
        async fn read(link: &RemoteLink, path: &str, name: &str) -> Result<Loaded, FilesError> {
            let seen = link.seen(path).await?;
            if seen.dir {
                return Err(FilesError(format!("'{name}' is a folder.")));
            }
            text::check_size(name, seen.size)?;
            text::decode(name, link.read_all(path, seen.size).await?)
        }
        let link = self.links.get(target, &self.verifier).await?;
        match read(&link, path, name).await {
            // The connection had gone and nobody knew: nothing is changed by
            // a read, so once more, on a new one.
            Err(_) if link.is_closed() => {
                drop(link);
                let link = self.links.get(target, &self.verifier).await?;
                read(&link, path, name).await
            }
            read => read,
        }
    }

    /// The bytes of the file `path`, at most `COMPARE_LIMIT` of them: the size
    /// is measured again now, and what is read is counted.
    async fn read_bytes(&self, target: &NodeTarget, path: &str, name: &str) -> Result<Vec<u8>, FilesError> {
        if target.is_local() {
            let (path, name) = (path.to_string(), name.to_string());
            return tokio::task::spawn_blocking(move || text::local_read_bytes(&path, &name))
                .await
                .unwrap_or_else(|_| Err(FilesError::new("The read was stopped")));
        }
        async fn read(link: &RemoteLink, path: &str, name: &str) -> Result<Vec<u8>, FilesError> {
            let seen = link.seen(path).await?;
            if seen.dir {
                return Err(FilesError(format!("'{name}' is a folder.")));
            }
            if seen.size > text::COMPARE_LIMIT {
                return Err(text::too_large_to_compare(name, seen.size));
            }
            match link.read_limited(path, seen.size, text::COMPARE_LIMIT).await? {
                Some(bytes) => Ok(bytes),
                None => Err(text::too_large_to_compare(name, text::COMPARE_LIMIT + 1)),
            }
        }
        let link = self.links.get(target, &self.verifier).await?;
        match read(&link, path, name).await {
            Err(_) if link.is_closed() => {
                drop(link);
                let link = self.links.get(target, &self.verifier).await?;
                read(&link, path, name).await
            }
            read => read,
        }
    }

    /// `text` as the whole content of the file `path`. `was` is the fingerprint
    /// of what was read: a file that has changed since is `Changed`; `None`
    /// writes over it.
    async fn save_file_text(&self, target: &NodeTarget, path: &str, new: &str, was: Option<u64>) -> Result<(), SaveError> {
        if target.is_local() {
            let (path, new) = (path.to_string(), new.to_string());
            return tokio::task::spawn_blocking(move || text::local_save(&path, &new, was))
                .await
                .unwrap_or_else(|_| Err(SaveError::Failed(FilesError::new("The save was stopped"))));
        }
        let link = self.links.get(target, &self.verifier).await?;
        if let Some(was) = was {
            let seen = link.seen(path).await?;
            if seen.size > text::TEXT_LIMIT || text::fingerprint(&link.read_all(path, seen.size).await?) != was {
                return Err(SaveError::Changed);
            }
        }
        Ok(link.write_whole(path, new.as_bytes()).await?)
    }

    /// The files `paths` in `dir`, one after the other, as the new file `name`.
    async fn merge_files(&self, target: &NodeTarget, paths: &[String], dir: &str, name: &str) -> Result<(), FilesError> {
        if target.is_local() {
            let (paths, dir, name) = (paths.to_vec(), dir.to_string(), name.to_string());
            return tokio::task::spawn_blocking(move || text::local_merge(&paths, &dir, &name))
                .await
                .unwrap_or_else(|_| Err(FilesError::new("The merge was stopped")));
        }
        let link = self.links.get(target, &self.verifier).await?;
        let mut sources = Vec::new();
        for path in paths {
            let shown = crate::files::transfer::engine::leaf(path, false);
            let seen = link.seen(path).await.map_err(|_| no_longer_exists(shown))?;
            if seen.dir {
                return Err(FilesError(format!("'{shown}' is not a file.")));
            }
            sources.push((path.clone(), seen.size));
        }
        link.join_files(&sources, &remote_child(dir, name)).await
    }

    /// Archives `names` of `dir` as `archive_name` in `dir`.
    async fn compress(
        &self,
        target: &NodeTarget,
        dir: &str,
        names: &[String],
        archive_name: &str,
        format: crate::files::archive::ArchiveFormat,
        mut on_progress: impl FnMut(crate::files::archive::Progress) + Send + 'static,
    ) -> Result<(), FilesError> {
        if target.is_local() {
            let (dir, names, name) = (dir.to_string(), names.to_vec(), archive_name.to_string());
            return tokio::task::spawn_blocking(move || {
                crate::files::archive_local::compress_local(&dir, &names, &name, format, &mut on_progress)
            })
            .await
            .unwrap_or_else(|_| Err(FilesError::new("The compress was stopped")));
        }
        let link = self.links.get(target, &self.verifier).await?;
        link.compress(dir, names, archive_name, format, &mut on_progress).await
    }

    /// Unpacks `archive_path` into the new folder `dest_dir`.
    async fn extract(
        &self,
        target: &NodeTarget,
        archive_path: &str,
        dest_dir: &str,
        kind: crate::files::archive::ArchiveKind,
        mut on_progress: impl FnMut(crate::files::archive::Progress) + Send + 'static,
    ) -> Result<(), FilesError> {
        if target.is_local() {
            let (archive, dest) = (archive_path.to_string(), dest_dir.to_string());
            return tokio::task::spawn_blocking(move || {
                crate::files::archive_local::extract_local(&archive, &dest, kind, &mut on_progress)
            })
            .await
            .unwrap_or_else(|_| Err(FilesError::new("The extract was stopped")));
        }
        let link = self.links.get(target, &self.verifier).await?;
        link.extract(archive_path, dest_dir, kind, &mut on_progress).await
    }

    /// A copy of the file `path` of a node in a folder of this computer's
    /// temp folder, to hand to a program. The copy is whole or not there.
    async fn download_copy(&self, target: &NodeTarget, path: &str, name: &str) -> Result<PathBuf, FilesError> {
        use crate::files::transfer::control::Control;
        use tokio::io::AsyncWriteExt;
        if !crate::files::transfer::engine::windows_name(name) {
            return Err(FilesError(format!("'{name}' has a name Windows cannot give a file.")));
        }
        let link = self.links.get(target, &self.verifier).await?;
        let seen = link.seen(path).await?;
        if seen.dir {
            return Err(FilesError(format!("'{name}' is a folder.")));
        }
        let root = text::open_root();
        let dir = {
            let root = root.clone();
            tokio::task::spawn_blocking(move || {
                text::clean_old_copies(&root, std::time::Duration::from_secs(24 * 3600));
                text::new_copy_dir(&root)
            })
            .await
            .unwrap_or_else(|_| Err(FilesError::new("The download was stopped")))?
        };
        let file = dir.join(name);
        let part = dir.join(format!("{name}{}", crate::files::transfer::PART));
        let done = async {
            let mut out = tokio::fs::File::create(&part).await.map_err(|e| FilesError(format!("Cannot write {}: {e}", part.display())))?;
            let control = Control::new(|| {});
            let mut moved = |_: u64| {};
            let mut flow = crate::files::remote::Flow { control: &control, moved: &mut moved };
            let got = link.download(path, seen.size, &mut out, &mut flow).await?;
            out.flush().await.map_err(|e| FilesError(format!("Cannot write {}: {e}", part.display())))?;
            drop(out);
            if got != seen.size {
                return Err(FilesError(format!("Transfer incomplete: {name} gave {got} of {} bytes.", seen.size)));
            }
            tokio::fs::rename(&part, &file).await.map_err(|e| FilesError(format!("Cannot write {}: {e}", file.display())))
        }
        .await;
        match done {
            Ok(()) => Ok(file),
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&dir).await;
                Err(e)
            }
        }
    }

    /// Forgets the session, closes its connection and emits `Closed` once.
    /// The terminal and the log are finished by `finish`.
    fn detach(&self, id: SessionId) -> Option<Arc<Session>> {
        let session = lock(&self.open).remove(&id)?;
        session.generation.fetch_add(1, Ordering::AcqRel);
        session.terminal.clear_on_frame();
        if let Some(conn) = lock(&session.connection).take() {
            conn.close();
        }
        self.emit(WorkspaceEvent::Closed { id });
        Some(session)
    }
}

/// Lets the terminal drain its queued output to the log tap (bounded), shuts
/// it down and flushes and closes the log (bounded).
async fn finish(session: Arc<Session>) {
    drain_and_stop(&session, FINISH_WAIT).await;
    close_log(&session, FINISH_WAIT).await;
}

/// [`finish`] inside `limit` in all, for the exit: the terminal's queued
/// output waits for its share at most, and the log gets whatever is then
/// left. A terminal that is still busy can so never use up the time the log
/// needs to reach the disk, and an idle one leaves the log nearly all of it.
async fn finish_for_exit(session: Arc<Session>, limit: std::time::Duration) {
    let started = tokio::time::Instant::now();
    drain_and_stop(&session, exit_drain(limit)).await;
    close_log(&session, limit.saturating_sub(started.elapsed())).await;
}

/// The most the terminal's queued output may take of the exit `limit`.
fn exit_drain(limit: std::time::Duration) -> std::time::Duration {
    limit * 3 / 5
}

async fn drain_and_stop(session: &Session, wait: std::time::Duration) {
    let _ = tokio::time::timeout(wait, session.terminal.text(TextScope::Screen)).await;
    session.terminal.shutdown();
}

async fn close_log(session: &Session, wait: std::time::Duration) {
    let logger = {
        let mut log = lock(&session.log);
        log.closed = true;
        log.current.clone()
    };
    if let Some(logger) = logger {
        let _ = tokio::time::timeout(wait, logger.close()).await;
    }
}

/// Reports a failing log of session `id` to the subscribers.
fn log_failures(inner: &Arc<Inner>, id: SessionId) -> impl Fn(LogFailure) + Send + 'static {
    let weak = Arc::downgrade(inner);
    move |failure: LogFailure| {
        if let Some(inner) = weak.upgrade() {
            inner.emit(WorkspaceEvent::LogFailed {
                id,
                message: failure.message,
                error: failure.error,
                disk_full: failure.disk_full,
            });
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        let open: Vec<Arc<Session>> = std::mem::take(&mut *lock(&self.open)).into_values().collect();
        for session in &open {
            if let Some(conn) = lock(&session.connection).take() {
                conn.close();
            }
        }
        let owned = lock(&self.owned_runtime).take();
        let Some(runtime) = owned else {
            for session in open {
                self.runtime.spawn(finish(session));
            }
            return;
        };
        // The workspace owns its runtime: flush the logs on it, bounded,
        // from a helper thread (this one may be inside the runtime), then
        // stop it.
        let worker = std::thread::Builder::new().name("nexus-workspace-drop".into()).spawn(move || {
            runtime.block_on(async {
                let tasks: Vec<_> = open.into_iter().map(|s| tokio::spawn(finish(s))).collect();
                let _ = tokio::time::timeout(FINISH_WAIT * 2, async {
                    for task in tasks {
                        let _ = task.await;
                    }
                })
                .await;
            });
            runtime.shutdown_background();
        });
        if let Ok(worker) = worker {
            let _ = worker.join();
        }
    }
}

/// While a failed import waits for its retry, opening must not create the
/// data root (it would end the retry).
fn open_sessions(paths: &AppPaths, settings: &Settings, import: &FirstRunImport) -> SessionManager {
    let (folder, legacy) = (paths.sessions_folder(settings), paths.legacy_sessions_file());
    if matches!(import, FirstRunImport::Failed(_)) {
        SessionManager::open_storage_without_seed_write(folder, legacy)
    } else {
        SessionManager::open_storage(folder, legacy)
    }
}

/// What a File Explorer operation changes.
enum Change {
    NewFile { dir: String, name: String },
    NewDir { dir: String, name: String },
    Rename { path: String, name: String },
    Delete { path: String, is_dir: bool },
}

/// How long a node may take to remove a folder.
const DELETE_LIMIT: std::time::Duration = std::time::Duration::from_secs(600);
/// And to make or rename something.
const CHANGE_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

impl Change {
    fn local(&self) -> Result<(), FilesError> {
        match self {
            Change::NewFile { dir, name } => local_create_file(dir, name),
            Change::NewDir { dir, name } => local_create_dir(dir, name),
            Change::Rename { path, name } => local_rename(path, name),
            Change::Delete { path, .. } => local_delete(path),
        }
    }

    fn limit(&self) -> std::time::Duration {
        match self {
            Change::Delete { .. } => DELETE_LIMIT,
            _ => CHANGE_LIMIT,
        }
    }

    /// The path on a node that is asked for before anything is changed:
    /// the one that must be free, or the one that must be there.
    fn looked_at(&self) -> String {
        match self {
            Change::NewFile { dir, name } | Change::NewDir { dir, name } => remote_child(dir, name),
            Change::Rename { path, name } => remote_child(&remote_parent(path), name),
            Change::Delete { path, .. } => path.clone(),
        }
    }

    async fn remote(&self, link: &RemoteLink, there: bool) -> Result<(), FilesError> {
        let new = self.looked_at();
        match self {
            Change::NewFile { name, .. } if there => Err(already_exists(name)),
            Change::NewDir { name, .. } if there => Err(already_exists(name)),
            Change::NewFile { .. } => link.create_file(&new).await,
            Change::NewDir { .. } => link.create_dir(&new).await,
            Change::Rename { path, .. } if *path == new => Ok(()),
            Change::Rename { name, .. } if there => Err(already_exists(name)),
            Change::Rename { path, .. } => {
                if !link.exists(path).await? {
                    return Err(no_longer_exists(path.rsplit('/').next().unwrap_or(path)));
                }
                link.rename(path, &new).await
            }
            Change::Delete { path, .. } if !there => Err(no_longer_exists(path.rsplit('/').next().unwrap_or(path))),
            Change::Delete { path, is_dir } => link.delete(path, *is_dir).await,
        }
    }
}

#[derive(Clone)]
pub struct Workspace {
    inner: Arc<Inner>,
}

impl Workspace {
    /// Imports the Dart data on the first run, then loads settings, profiles
    /// and known hosts.
    pub fn start(config: WorkspaceConfig) -> Workspace {
        let paths = config.paths;
        let import = paths.import_from_dart_if_first_run();
        let (runtime, owned_runtime) = match config.runtime {
            Some(handle) => (handle, None),
            None => {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .thread_name("nexus-workspace")
                    .build()
                    .expect("could not start the tokio runtime");
                (rt.handle().clone(), Some(rt))
            }
        };
        let settings = Arc::new(Mutex::new(SettingsStore::load(paths.settings_file())));
        let sessions = Arc::new(Mutex::new(open_sessions(&paths, lock(&settings).get(), &import)));
        let groups = Arc::new(Mutex::new(groups_for(&lock(&sessions))));
        let known_hosts = Arc::new(Mutex::new(KnownHosts::load(paths.known_hosts_file())));
        let verifier = Arc::new(HostKeyVerifier::new(known_hosts.clone(), config.prompter));
        let links = Arc::new(LinkCache::default());
        let transfer_subscribers: TransferSubscribers = Arc::default();
        let told = transfer_subscribers.clone();
        let nodes = Arc::new(LinkSource { links: links.clone(), verifier: verifier.clone() });
        let transfers = Center::new(runtime.clone(), nodes, Some(LINGER), move |event| {
            lock(&told).retain(|tx| tx.send(event.clone()).is_ok());
        });
        let inner = Arc::new(Inner {
            paths,
            settings,
            sessions,
            groups,
            known_hosts,
            import: Mutex::new(import),
            storage_gate: Mutex::new(()),
            verifier,
            runtime,
            owned_runtime: Mutex::new(owned_runtime),
            subscribers: Mutex::new(Vec::new()),
            open: Mutex::new(BTreeMap::new()),
            next_id: AtomicU64::new(1),
            links,
            transfers,
            transfer_subscribers,
            archive_jobs: AtomicUsize::new(0),
        });
        inner.runtime.spawn(watch::watch(Arc::downgrade(&inner)));
        Workspace { inner }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.inner.paths
    }

    pub fn runtime(&self) -> tokio::runtime::Handle {
        self.inner.runtime.clone()
    }

    pub fn settings(&self) -> Arc<Mutex<SettingsStore>> {
        self.inner.settings.clone()
    }

    pub fn sessions(&self) -> Arc<Mutex<SessionManager>> {
        self.inner.sessions.clone()
    }

    /// The session groups of the sessions folder in use; read again from the
    /// new folder when the sessions storage moved since the last call.
    pub fn groups(&self) -> Arc<Mutex<Groups>> {
        let (folder, on) = {
            let sessions = lock(&self.inner.sessions);
            (sessions.storage_folder().to_path_buf(), sessions.uses_folder())
        };
        let mut groups = lock(&self.inner.groups);
        if groups.folder() != folder || groups.is_on() != on {
            *groups = if on { Groups::load(&folder) } else { Groups::off(&folder) };
        }
        drop(groups);
        self.inner.groups.clone()
    }

    /// Applies `ops` to the groups when the sessions allow it
    /// (`groups::availability`); returns the ids of the groups created.
    pub fn apply_group_ops(&self, ops: &[GroupOp]) -> Result<Vec<String>, GroupsError> {
        availability(&lock(&self.inner.sessions))?;
        let groups = self.groups();
        let mut groups = lock(&groups);
        groups.apply(ops)
    }

    pub fn known_hosts(&self) -> Arc<Mutex<KnownHosts>> {
        self.inner.known_hosts.clone()
    }

    pub fn first_run_import(&self) -> FirstRunImport {
        lock(&self.inner.import).clone()
    }

    /// Runs the first-run import again. When it no longer fails, settings,
    /// sessions and known hosts are reloaded from disk into the existing
    /// shared stores, so clones held elsewhere see the imported data.
    pub fn retry_first_run_import(&self) -> FirstRunImport {
        let inner = &self.inner;
        let _gate = lock(&inner.storage_gate);
        let outcome = inner.paths.import_from_dart_if_first_run();
        if matches!(outcome, FirstRunImport::AlreadyInitialised) {
            // Nothing changed on disk; keep the current state and outcome.
            return self.first_run_import();
        }
        if !matches!(outcome, FirstRunImport::Failed(_)) {
            *lock(&inner.settings) = SettingsStore::load(inner.paths.settings_file());
            let sessions = open_sessions(&inner.paths, lock(&inner.settings).get(), &outcome);
            *lock(&inner.sessions) = sessions;
            *lock(&inner.known_hosts) = KnownHosts::load(inner.paths.known_hosts_file());
        }
        *lock(&inner.import) = outcome.clone();
        outcome
    }

    /// Opens the session storage again where the settings now put it
    /// (Settings > Sessions folder; Dart `openStorage`), by the rules of the
    /// start, into the shared manager: clones held elsewhere see the
    /// sessions of that folder. It does what opening at the start does and
    /// no more: nothing is moved or deleted, and an empty folder gets the
    /// local profile, as in Dart. Open sessions stay connected.
    ///
    /// Blocks on the sessions lock: do not call it with a guard of
    /// `sessions()` held on the same thread.
    pub fn reopen_sessions(&self) {
        let inner = &self.inner;
        // One at a time, and not during a retry of the import: a manager
        // opened from older settings must not replace a newer one.
        let _gate = lock(&inner.storage_gate);
        // Read first, open without another lock held, then swap.
        let settings = lock(&inner.settings).get().clone();
        let import = lock(&inner.import).clone();
        let sessions = open_sessions(&inner.paths, &settings, &import);
        *lock(&inner.sessions) = sessions;
    }

    // ---- transfers ----

    /// Every change of the transfer list, and each job once when it ends.
    pub fn subscribe_transfers(&self) -> UnboundedReceiver<TransferEvent> {
        let (tx, rx) = unbounded_channel();
        lock(&self.inner.transfer_subscribers).push(tx);
        rx
    }

    /// Puts a copy or move in the queue and returns its number at once.
    pub fn enqueue_transfer(&self, request: TransferRequest) -> u64 {
        self.inner.transfers.enqueue(request)
    }

    pub fn transfers(&self) -> Vec<TransferSnapshot> {
        self.inner.transfers.snapshots()
    }

    pub fn has_active_transfers(&self) -> bool {
        self.inner.transfers.has_active()
    }

    /// The mean progress of the jobs under way, for the taskbar.
    pub fn transfer_progress(&self) -> Option<f64> {
        self.inner.transfers.aggregate_progress()
    }

    pub fn cancel_transfer(&self, id: u64) {
        self.inner.transfers.cancel(id);
    }

    pub fn pause_transfer(&self, id: u64) {
        self.inner.transfers.pause(id);
    }

    pub fn resume_transfer(&self, id: u64) {
        self.inner.transfers.resume(id);
    }

    pub fn pause_all_transfers(&self) {
        self.inner.transfers.pause_all();
    }

    pub fn resume_all_transfers(&self) {
        self.inner.transfers.resume_all();
    }

    pub fn cancel_all_transfers(&self) {
        self.inner.transfers.cancel_all();
    }

    pub fn dismiss_transfer(&self, id: u64) {
        self.inner.transfers.dismiss(id);
    }

    pub fn clear_finished_transfers(&self) {
        self.inner.transfers.clear_finished();
    }

    /// A new job for what a failed or cancelled one left undone.
    pub fn retry_transfer(&self, id: u64) -> Option<u64> {
        self.inner.transfers.retry(id)
    }

    /// Answers the name the job waits on, `dest_path`: another name, asked
    /// since, is not answered by it.
    pub fn resolve_transfer_conflict(&self, id: u64, choice: ConflictChoice, for_all: bool, dest_path: &str) {
        self.inner.transfers.resolve(id, choice, for_all, dest_path);
    }

    /// Every receiver gets every event emitted after it was created.
    pub fn subscribe(&self) -> UnboundedReceiver<WorkspaceEvent> {
        let (tx, rx) = unbounded_channel();
        lock(&self.inner.subscribers).push(tx);
        rx
    }

    pub fn open_session(&self, profile_id: &str, size: (u16, u16)) -> Result<SessionId, WorkspaceError> {
        let inner = &self.inner;
        let (profile, route) = {
            let sessions = lock(&inner.sessions);
            let profile = sessions
                .session(profile_id)
                .cloned()
                .ok_or_else(|| WorkspaceError::UnknownProfile(profile_id.to_string()))?;
            let route = sessions.resolve_route(&profile)?;
            (profile, route)
        };
        self.start_session(profile, route, size, None)
    }

    /// A terminal for the File Explorer: this computer's shell started in
    /// `dir`, or a shell on the node, which is sent `cd` into `dir` at every
    /// login. It is not among [`open_sessions`](Self::open_sessions).
    pub fn open_explorer_shell(&self, target: &NodeTarget, dir: &str, size: (u16, u16)) -> Result<SessionId, WorkspaceError> {
        let label = dir.split(['/', '\\']).rfind(|s| !s.is_empty()).unwrap_or(dir).to_string();
        let now = chrono::Local::now().naive_local();
        let mut profile = crate::sessions::model::SessionProfile::new(String::new(), label, now);
        let (spec, route) = match target {
            NodeTarget::Local => {
                profile.protocol = crate::sessions::model::SessionProtocol::Local;
                // Dart: no log for the local shell.
                profile.enable_session_logging = false;
                (None, ResolvedRoute::direct(profile.clone()))
            }
            NodeTarget::Ssh { session_id, spec, .. } => {
                profile.host = spec.target.host.clone();
                profile.port = spec.target.port;
                profile.fallback_host = spec.target.fallback_host.clone();
                profile.username = spec.target.username.clone();
                // A saved session logs as its profile says, a typed host as
                // the setting says (Dart `fromSessionProfile` / `nexusAutoSessionLogging`).
                profile.enable_session_logging = match session_id {
                    Some(id) => lock(&self.inner.sessions).session(id).is_none_or(|p| p.enable_session_logging),
                    None => true,
                };
                let mut route = ResolvedRoute::direct(profile.clone());
                route.jump_host = spec.jump.as_ref().map(|j| j.host.clone());
                (Some(spec.as_ref().clone()), route)
            }
        };
        self.start_session(profile, route, size, Some(ExplorerShell { dir: dir.to_string(), spec }))
    }

    fn start_session(
        &self,
        profile: crate::sessions::model::SessionProfile,
        route: ResolvedRoute,
        size: (u16, u16),
        explorer: Option<ExplorerShell>,
    ) -> Result<SessionId, WorkspaceError> {
        let inner = &self.inner;
        let (mode, auto_log, local_shell) = {
            let settings = lock(&inner.settings);
            let s = settings.get();
            (s.nexus_terminal_theme_mode, s.nexus_auto_session_logging, s.local_shell.clone())
        };
        let colors = colors_for(mode);
        let (cols, rows) = (size.0.max(1), size.1.max(1));
        let (terminal, replies) = spawn_terminal(TerminalConfig {
            cols,
            rows,
            scrollback_lines: clamp_scrollback(profile.scrollback_lines),
            colors,
        });
        let id = SessionId(inner.next_id.fetch_add(1, Ordering::AcqRel));

        let weak = Arc::downgrade(inner);
        terminal.on_frame({
            let weak = weak.clone();
            move || {
                if let Some(inner) = weak.upgrade() {
                    inner.emit_for(id, WorkspaceEvent::FrameReady { id });
                }
            }
        });

        // Every session is tapped, so a log can be started later.
        let log = Arc::new(Mutex::new(LogSlot::default()));
        if profile.enable_session_logging && auto_log {
            let path = session_log_path(&inner.logs_dir(), &profile.name, chrono::Local::now().naive_local());
            match SessionLogger::try_open(path, log_failures(inner, id), &inner.runtime) {
                Ok(logger) => lock(&log).current = Some(Arc::new(logger)),
                // No log, as in Dart: nothing to show or copy a path of.
                Err(e) => log_failures(inner, id)(LogFailure::from_io(&e, None)),
            }
        }
        let tap_log = log.clone();
        let carry: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        terminal.add_output_tap(move |bytes| {
            let text = decode_chunk(&mut lock(&carry), bytes);
            if let Some(logger) = &lock(&tap_log).current {
                logger.write_output(&text);
            }
        });

        let session = Arc::new(Session {
            id,
            profile_id: profile.id.clone(),
            explorer,
            label: profile.name.clone(),
            is_local: profile.is_local(),
            started_with: Mutex::new(route.clone()),
            target: Mutex::new(TargetState::new(profile.is_local(), &route)),
            terminal: terminal.clone(),
            connection: Arc::new(Mutex::new(None)),
            status: Mutex::new(ConnectionStatus::Connecting),
            log,
            generation: AtomicU64::new(0),
            ever_connected: AtomicBool::new(false),
            agent: Mutex::new(None),
            agent_pinned: AtomicBool::new(false),
        });

        // The terminal's replies (ConPTY waits for the cursor position
        // before it prints anything) and encoded input go to whichever
        // connection is current.
        let cell = session.connection.clone();
        inner.runtime.spawn(async move {
            let mut replies = replies;
            while let Some(bytes) = replies.recv().await {
                let conn = lock(&cell).clone();
                if let Some(conn) = conn {
                    conn.send(bytes);
                }
            }
        });

        // Registered before the connection starts, so its first status finds
        // the session. The cell stays locked while it starts so the reply
        // pump cannot see it empty for a reply the connection asked for.
        lock(&inner.open).insert(id, session.clone());
        {
            let mut current = lock(&session.connection);
            *current = Some(launch(inner, &session, &route, &local_shell, (cols, rows)));
        }
        Ok(id)
    }

    /// Ends the connection and keeps the session: its terminal stays, it
    /// reports `Stopped` (or `Failed` while still connecting), and
    /// [`restart_session`](Self::restart_session) connects it again.
    pub fn disconnect_session(&self, id: SessionId) -> Result<(), WorkspaceError> {
        let session = self.inner.session(id).ok_or(WorkspaceError::UnknownSession(id))?;
        if let Some(connection) = lock(&session.connection).as_ref() {
            connection.close();
        }
        Ok(())
    }

    /// Starts a new connection on the same terminal, keeping its buffer.
    pub fn restart_session(&self, id: SessionId) -> Result<(), WorkspaceError> {
        let inner = &self.inner;
        let session = inner.session(id).ok_or(WorkspaceError::UnknownSession(id))?;
        // The profile as it is now, while there is one and its route can
        // be made; else what the session was last started with.
        let fresh = {
            let sessions = lock(&inner.sessions);
            sessions.session(&session.profile_id).and_then(|profile| sessions.resolve_route(profile).ok())
        };
        let route = fresh.unwrap_or_else(|| lock(&session.started_with).clone());
        let host = route.target.host.clone();
        let local_shell = lock(&inner.settings).get().local_shell.clone();
        let size = session.terminal.size();
        // Check and set under one lock: of two racing restarts only one sees
        // Stopped/Failed; the other is refused until the new connection reports.
        {
            let mut status = lock(&session.status);
            if !matches!(*status, ConnectionStatus::Stopped { .. } | ConnectionStatus::Failed { .. }) {
                return Err(WorkspaceError::NotStopped(id));
            }
            *status = ConnectionStatus::Connecting;
        }
        *lock(&session.started_with) = route.clone();
        {
            let mut target = lock(&session.target);
            let mut next = TargetState::new(session.is_local, &route);
            // `_currentHost` stays on the fallback host until a connect succeeds.
            if next.fallback_host.as_deref() == Some(target.shown.host.as_str()) {
                next.shown.host = target.shown.host.clone();
            }
            *target = next;
        }
        // The tab's status dot and view follow events, so Connecting is one.
        inner.emit_for(id, WorkspaceEvent::StateChanged { id, status: ConnectionStatus::Connecting });
        // The title goes too: over SSH it tells which agent runs, and what
        // ran on the old connection does not run on the new one.
        self.write_local(id, "\x1b]0;\x07");
        self.write_local(id, &restart_line(&host));
        replace_connection(&session, |old| old.close(), || launch(inner, &session, &route, &local_shell, size));
        Ok(())
    }

    /// Writes text to the session's screen only: not to the connection and
    /// not to the log (Dart `writeLocal`). Unknown ids are skipped.
    pub fn write_local(&self, id: SessionId, text: &str) {
        if let Some(session) = self.inner.session(id) {
            session.terminal.feed_local(text.as_bytes().to_vec());
        }
    }

    /// Shows a one-line notice above the session's prompt
    /// (`TerminalEngine::write_notice`). Unknown ids are skipped.
    pub fn write_notice(&self, id: SessionId, notice: &str) {
        if let Some(session) = self.inner.session(id) {
            session.terminal.notice(notice.to_string());
        }
    }

    /// Closes every open session and waits (bounded, as
    /// `close_session_and_flush`) until all their logs are flushed.
    pub async fn close_all_and_flush(&self) {
        self.close_explorer_links().await;
        let ids: Vec<SessionId> = lock(&self.inner.open).keys().copied().collect();
        let tasks: Vec<_> = ids
            .into_iter()
            .filter_map(|id| self.inner.detach(id))
            .map(|session| self.inner.runtime.spawn(finish(session)))
            .collect();
        for task in tasks {
            let _ = task.await;
        }
    }

    /// Closes every open session and waits for their logs at most `limit` in
    /// all (Dart `_quitNow`): what is not flushed by then is left to the
    /// tasks still running, which the caller may cut short by exiting.
    pub async fn close_all_and_flush_within(&self, limit: std::time::Duration) {
        // The explorer's goodbyes take no part of the logs' time.
        let inner = self.inner.clone();
        self.inner.runtime.spawn(async move { inner.links.close_all().await });
        let ids: Vec<SessionId> = lock(&self.inner.open).keys().copied().collect();
        let tasks: Vec<_> = ids
            .into_iter()
            .filter_map(|id| self.inner.detach(id))
            .map(|session| self.inner.runtime.spawn(finish_for_exit(session, limit)))
            .collect();
        // The timer needs the workspace's runtime; the caller may be on any executor.
        let _ = self
            .inner
            .runtime
            .spawn(async move {
                let _ = tokio::time::timeout(limit, async {
                    for task in tasks {
                        let _ = task.await;
                    }
                })
                .await;
            })
            .await;
    }

    // ---- the File Explorer ----

    /// What a pane may point at: this computer, then every saved SSH
    /// session in the session manager's order.
    pub fn explorer_nodes(&self) -> Vec<NodeTarget> {
        let manager = lock(&self.inner.sessions);
        let mut nodes = vec![NodeTarget::Local];
        nodes.extend(manager.sessions().iter().filter(|s| !s.is_local()).map(|s| self.node_of(&manager, s)));
        nodes
    }

    /// The node of a saved session; none for one that is not there or is
    /// this computer's shell.
    pub fn node_for_session(&self, session_id: &str) -> Option<NodeTarget> {
        let manager = lock(&self.inner.sessions);
        let session = manager.session(session_id).filter(|s| !s.is_local())?;
        Some(self.node_of(&manager, session))
    }

    /// A session as a node. A jump chain that cannot be followed (a
    /// circle) is left out and the host reached directly, as Dart's
    /// picker does.
    fn node_of(&self, manager: &SessionManager, session: &crate::sessions::model::SessionProfile) -> NodeTarget {
        let route = manager.resolve_route(session).unwrap_or_else(|_| ResolvedRoute::direct(session.clone()));
        NodeTarget::session(&session.name, &session.id, SshSpec::from_route(&route, self.inner.paths.home()))
    }

    /// `Custom SSH...`: a host typed in.
    pub fn custom_node(&self, host: &str, port: Option<u16>, username: &str, password: &str) -> NodeTarget {
        NodeTarget::custom(host, port, username, password, self.inner.paths.home())
    }

    /// Where a local pane begins.
    pub fn default_local_dir(&self) -> String {
        self.inner.paths.home().to_string_lossy().into_owned()
    }

    /// What the folder `dir` of `target` holds. A remote node is
    /// connected to when it is not yet, with the host-key question a tab
    /// would ask; every pane on the node shares the connection.
    ///
    /// The work is done on the workspace's runtime. Dropping the future
    /// stops it, and withdraws a host-key question nobody else waits on.
    pub async fn list_dir(&self, target: &NodeTarget, dir: &str) -> Result<Vec<FileEntry>, FilesError> {
        struct StopOnDrop<T>(tokio::task::JoinHandle<T>);
        impl<T> Drop for StopOnDrop<T> {
            fn drop(&mut self) {
                self.0.abort();
            }
        }
        let (inner, target, dir) = (self.inner.clone(), target.clone(), dir.to_string());
        let mut task = StopOnDrop(self.inner.runtime.spawn(async move { inner.list_dir(&target, &dir).await }));
        (&mut task.0).await.unwrap_or_else(|_| Err(FilesError::new("The listing was stopped")))
    }

    /// A new, empty file `name` in `dir`. A name that is taken is refused.
    pub async fn create_file(&self, target: &NodeTarget, dir: &str, name: &str) -> Result<(), FilesError> {
        let name = validate_new_name(name).map_err(FilesError::new)?;
        self.change(target, Change::NewFile { dir: dir.to_string(), name }).await
    }

    /// A new folder `name` in `dir`.
    pub async fn create_dir(&self, target: &NodeTarget, dir: &str, name: &str) -> Result<(), FilesError> {
        let name = validate_new_name(name).map_err(FilesError::new)?;
        self.change(target, Change::NewDir { dir: dir.to_string(), name }).await
    }

    /// `path` under another name in its folder.
    pub async fn rename_entry(&self, target: &NodeTarget, path: &str, new_name: &str) -> Result<(), FilesError> {
        let name = validate_new_name(new_name).map_err(FilesError::new)?;
        self.change(target, Change::Rename { path: path.to_string(), name }).await
    }

    /// Removes `path`, a folder with what it holds. `is_dir` is what the
    /// listing showed: a link to a folder goes alone.
    pub async fn delete_entry(&self, target: &NodeTarget, path: &str, is_dir: bool) -> Result<(), FilesError> {
        self.change(target, Change::Delete { path: path.to_string(), is_dir }).await
    }

    /// Runs a change on the workspace's runtime. It is not stopped when
    /// the caller goes away: half a removal is worse than a whole one.
    async fn change(&self, target: &NodeTarget, change: Change) -> Result<(), FilesError> {
        let (inner, target) = (self.inner.clone(), target.clone());
        let task = self.inner.runtime.spawn(async move { inner.change(&target, change).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The operation was stopped")))
    }

    /// The text of the file `path` on `target`. A file that is a folder, is
    /// not UTF-8 text or is over 10 MiB is refused, with the reason.
    pub async fn read_file_text(&self, target: &NodeTarget, path: &str, name: &str) -> Result<Loaded, FilesError> {
        let (inner, target, path, name) = (self.inner.clone(), target.clone(), path.to_string(), name.to_string());
        let task = self.inner.runtime.spawn(async move { inner.read_file_text(&target, &path, &name).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The read was stopped")))
    }

    /// `new` as the whole content of the file `path`: written beside it and
    /// measured first. `was` is the fingerprint the text was read with; a
    /// file that is not what it was is `SaveError::Changed`. `None` writes
    /// over it. Not stopped when the caller goes away.
    pub async fn save_file_text(&self, target: &NodeTarget, path: &str, new: &str, was: Option<u64>) -> Result<(), SaveError> {
        let (inner, target, path, new) = (self.inner.clone(), target.clone(), path.to_string(), new.to_string());
        let task = self.inner.runtime.spawn(async move { inner.save_file_text(&target, &path, &new, was).await });
        task.await.unwrap_or_else(|_| Err(SaveError::Failed(FilesError::new("The save was stopped"))))
    }

    /// The bytes of the file `path` of a node, to compare (at most 20 MiB).
    pub async fn read_bytes(&self, target: &NodeTarget, path: &str, name: &str) -> Result<Vec<u8>, FilesError> {
        let (inner, target, path, name) = (self.inner.clone(), target.clone(), path.to_string(), name.to_string());
        let task = self.inner.runtime.spawn(async move { inner.read_bytes(&target, &path, &name).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The read was stopped")))
    }

    /// The files `paths` of `dir`, in this order with a line break between,
    /// as the new file `name`. A name that is taken is refused.
    pub async fn merge_files(&self, target: &NodeTarget, paths: &[String], dir: &str, name: &str) -> Result<(), FilesError> {
        let name = validate_new_name(name).map_err(FilesError::new)?;
        // On this computer a name must stay one name in the folder.
        let name = if target.is_local() { crate::files::ops::local_name(&name)? } else { name };
        let (inner, target, paths, dir) = (self.inner.clone(), target.clone(), paths.to_vec(), dir.to_string());
        let task = self.inner.runtime.spawn(async move { inner.merge_files(&target, &paths, &dir, &name).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The merge was stopped")))
    }

    /// Archives `names` of `dir` as the new archive `archive_name` in `dir`
    /// (a name that is taken is refused). `on_progress` is called from the
    /// thread that does the work.
    pub async fn compress(
        &self,
        target: &NodeTarget,
        dir: &str,
        names: &[String],
        archive_name: &str,
        format: crate::files::archive::ArchiveFormat,
        on_progress: impl FnMut(crate::files::archive::Progress) + Send + 'static,
    ) -> Result<(), FilesError> {
        let name = validate_new_name(archive_name).map_err(FilesError::new)?;
        let name = if target.is_local() { crate::files::ops::local_name(&name)? } else { name };
        let _job = ArchiveJob::begin(&self.inner);
        let (inner, target, dir, names) = (self.inner.clone(), target.clone(), dir.to_string(), names.to_vec());
        let task = self.inner.runtime.spawn(async move { inner.compress(&target, &dir, &names, &name, format, on_progress).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The compress was stopped")))
    }

    /// Unpacks `archive_path` into the new folder `folder` of `dest_dir`
    /// (a name that is taken is refused).
    pub async fn extract(
        &self,
        target: &NodeTarget,
        archive_path: &str,
        dest_dir: &str,
        folder: &str,
        kind: crate::files::archive::ArchiveKind,
        on_progress: impl FnMut(crate::files::archive::Progress) + Send + 'static,
    ) -> Result<(), FilesError> {
        let folder = validate_new_name(folder).map_err(FilesError::new)?;
        let folder = if target.is_local() { crate::files::ops::local_name(&folder)? } else { folder };
        let into = if target.is_local() {
            std::path::Path::new(dest_dir).join(&folder).to_string_lossy().into_owned()
        } else {
            remote_child(dest_dir, &folder)
        };
        let _job = ArchiveJob::begin(&self.inner);
        let (inner, target, archive) = (self.inner.clone(), target.clone(), archive_path.to_string());
        let task = self.inner.runtime.spawn(async move { inner.extract(&target, &archive, &into, kind, on_progress).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The extract was stopped")))
    }

    /// How many compress and extract jobs are under way.
    pub fn archive_jobs(&self) -> usize {
        self.inner.archive_jobs.load(Ordering::SeqCst)
    }

    /// A copy of the file `path` of a node, to open with a program on this
    /// computer. Folders of copies older than a day are removed on the way.
    pub async fn download_copy(&self, target: &NodeTarget, path: &str, name: &str) -> Result<PathBuf, FilesError> {
        let (inner, target, path, name) = (self.inner.clone(), target.clone(), path.to_string(), name.to_string());
        let task = self.inner.runtime.spawn(async move { inner.download_copy(&target, &path, &name).await });
        task.await.unwrap_or_else(|_| Err(FilesError::new("The download was stopped")))
    }

    /// Lets the node's connection go, so that the next listing connects
    /// anew (Retry, other credentials).
    pub fn forget_remote(&self, target: &NodeTarget) {
        self.inner.links.forget(target);
    }

    /// Says goodbye on the File Explorer's connections.
    pub async fn close_explorer_links(&self) {
        let inner = self.inner.clone();
        let _ = self.inner.runtime.spawn(async move { inner.links.close_all().await }).await;
    }

    /// Closes the session and returns at once; the log is flushed in the
    /// background (use `close_session_and_flush` to wait for it).
    pub fn close_session(&self, id: SessionId) {
        if let Some(session) = self.inner.detach(id) {
            self.inner.runtime.spawn(finish(session));
        }
    }

    /// Closes the session and waits (bounded) until its queued output is in
    /// the log and the log file is closed.
    pub async fn close_session_and_flush(&self, id: SessionId) {
        if let Some(session) = self.inner.detach(id) {
            // `finish` needs a tokio timer, so it runs on the workspace's runtime;
            // awaiting the JoinHandle works from any executor (gpui's included).
            let _ = self.inner.runtime.spawn(finish(session)).await;
        }
    }

    pub fn open_sessions(&self) -> Vec<SessionInfo> {
        self.sessions_where(false)
    }

    /// The File Explorer's terminals, which `open_sessions` leaves out.
    pub fn explorer_shells(&self) -> Vec<SessionInfo> {
        self.sessions_where(true)
    }

    fn sessions_where(&self, explorer: bool) -> Vec<SessionInfo> {
        lock(&self.inner.open)
            .values()
            .filter(|s| s.explorer.is_some() == explorer)
            .map(|s| SessionInfo {
                id: s.id,
                profile_id: s.profile_id.clone(),
                label: s.label.clone(),
                is_local: s.is_local,
                status: lock(&s.status).clone(),
            })
            .collect()
    }

    pub fn terminal(&self, id: SessionId) -> Option<TerminalHandle> {
        self.inner.session(id).map(|s| s.terminal.clone())
    }

    /// Whether the session was connected at some point (`_wasEverConnected`).
    pub fn ever_connected(&self, id: SessionId) -> bool {
        self.inner.session(id).is_some_and(|s| s.ever_connected.load(Ordering::Acquire))
    }

    pub fn status(&self, id: SessionId) -> Option<ConnectionStatus> {
        self.inner.session(id).map(|s| lock(&s.status).clone())
    }

    /// The coding agent that runs in the session.
    pub fn agent(&self, id: SessionId) -> Option<AgentInfo> {
        self.inner.session(id).and_then(|s| lock(&s.agent).as_ref().map(|(agent, _)| agent.clone()))
    }

    /// Since when that agent is in its state.
    pub fn agent_since(&self, id: SessionId) -> Option<Instant> {
        self.inner.session(id).and_then(|s| lock(&s.agent).as_ref().map(|(_, since)| *since))
    }

    /// For tests of the UI: gives the session this agent, whatever runs in
    /// it and however its connection does.
    #[doc(hidden)]
    pub fn pin_agent(&self, id: SessionId, agent: Option<AgentInfo>) {
        let Some(session) = self.inner.session(id) else { return };
        session.agent_pinned.store(true, Ordering::Release);
        set_agent(&mut lock(&session.agent), agent);
        self.inner.emit_for(id, WorkspaceEvent::AgentChanged { id });
    }

    /// Sends the bytes to each listed session's connection; unknown ids are
    /// skipped.
    pub fn send_bytes(&self, ids: &[SessionId], bytes: &[u8]) {
        for id in ids {
            if let Some(session) = self.inner.session(*id)
                && let Some(conn) = lock(&session.connection).clone()
            {
                conn.send(bytes.to_vec());
            }
        }
    }

    /// Sends `command` and Enter to each listed session and records it as a
    /// `[CMD]` line in each session's log. Unknown ids are skipped.
    pub fn send_command(&self, ids: &[SessionId], command: &str) {
        for id in ids {
            let Some(session) = self.inner.session(*id) else { continue };
            if let Some(conn) = lock(&session.connection).clone() {
                conn.send(command_bytes(command));
            }
            if let Some(logger) = &lock(&session.log).current {
                logger.write_command(command);
            }
            // Dart `requestRevealPrompt`: a scrolled-back terminal shows the
            // prompt the command runs at.
            session.terminal.scroll(Scroll::Bottom);
        }
    }

    /// The session's output as UTF-8 text (a character split across chunks is
    /// joined). The receiver sees output from the moment of the call; dropping
    /// it removes the tap on the next output, and closing the session ends it.
    pub fn subscribe_output(&self, id: SessionId) -> Option<UnboundedReceiver<String>> {
        let session = self.inner.session(id)?;
        let (tx, rx) = unbounded_channel();
        let terminal = session.terminal.clone();
        let carry: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        let tap_id: Arc<std::sync::OnceLock<TapId>> = Arc::new(std::sync::OnceLock::new());
        let id_cell = tap_id.clone();
        let remover = terminal.clone();
        let tap = terminal.add_output_tap(move |bytes| {
            let text = decode_chunk(&mut lock(&carry), bytes);
            if text.is_empty() {
                return;
            }
            if tx.send(text).is_err() {
                // Not registered yet: the next chunk retries.
                if let Some(t) = id_cell.get() {
                    remover.remove_output_tap(*t);
                }
            }
        });
        let _ = tap_id.set(tap);
        Some(rx)
    }

    pub async fn read_text(&self, id: SessionId, scope: TextScope) -> Option<String> {
        let terminal = self.terminal(id)?;
        Some(terminal.text(scope).await)
    }

    pub fn resize(&self, id: SessionId, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32) {
        let Some(session) = self.inner.session(id) else { return };
        session.terminal.resize(cols, rows, cell_width_px, cell_height_px);
        if let Some(conn) = lock(&session.connection).clone() {
            conn.resize(cols, rows);
        }
    }

    /// Who the session talks to: what its connection was started with, so
    /// editing or deleting the profile does not change it. `None` for an
    /// unknown session.
    pub fn session_target(&self, id: SessionId) -> Option<SessionTarget> {
        let session = self.inner.session(id)?;
        Some(lock(&session.target).shown.clone())
    }

    pub fn log_path(&self, id: SessionId) -> Option<PathBuf> {
        let session = self.inner.session(id)?;
        lock(&session.log).current.as_ref().map(|l| l.path().to_path_buf())
    }

    /// Sends the session's log to `path` from now on, appending to a file that
    /// is there; this also starts a log for a session that had none. The old
    /// file keeps what it recorded, plus a line pointing here. `Ok(false)`
    /// when `path` is the log already. A file that cannot be opened is an
    /// error and the old log goes on.
    pub async fn change_log_file(&self, id: SessionId, path: PathBuf) -> Result<bool, WorkspaceError> {
        let session = self.inner.session(id).ok_or(WorkspaceError::UnknownSession(id))?;
        let is_current = |log: &LogSlot| log.current.as_ref().is_some_and(|l| same_file(l.path(), &path));
        if is_current(&lock(&session.log)) {
            return Ok(false);
        }
        self.drain_output(&session).await;
        let on_failure = log_failures(&self.inner, id);
        let runtime = self.inner.runtime.clone();
        let target = path.clone();
        // The path may be on a slow share, and the caller on any executor.
        let next = self
            .inner
            .runtime
            .spawn_blocking(move || SessionLogger::try_open(target, on_failure, &runtime))
            .await
            .map_err(std::io::Error::other)??;
        let next = Arc::new(next);
        // Swapped and marked under the tap's lock, so no output lands between
        // a file and its marker line.
        let (replaced, outcome) = {
            let mut log = lock(&session.log);
            if log.closed {
                (Some(next), Err(WorkspaceError::UnknownSession(id)))
            } else if is_current(&log) {
                (Some(next), Ok(false))
            } else {
                let stamp = marker_stamp(chrono::Local::now().naive_local());
                let previous = log.current.replace(next.clone());
                match &previous {
                    Some(old) => {
                        next.write_output(&format!("[LOG] {stamp} log continued from {}\r\n", old.path().display()));
                        old.mute();
                        old.write_output(&format!("\r\n[LOG] {stamp} log continues in {}\r\n", path.display()));
                    }
                    None => next.write_output(&format!("[LOG] {stamp} logging started\r\n")),
                }
                (previous, Ok(true))
            }
        };
        if let Some(logger) = replaced {
            self.close_log(logger).await;
        }
        outcome
    }

    /// Stops the session's log: the file ends with a "logging stopped" line
    /// and is closed. Returns that file, or `None` when nothing was being
    /// logged. A restarted session stays unlogged.
    pub async fn stop_logging(&self, id: SessionId) -> Result<Option<PathBuf>, WorkspaceError> {
        let session = self.inner.session(id).ok_or(WorkspaceError::UnknownSession(id))?;
        self.drain_output(&session).await;
        let logger = {
            let mut log = lock(&session.log);
            let logger = log.current.take();
            if let Some(logger) = &logger {
                logger.mute();
                let stamp = marker_stamp(chrono::Local::now().naive_local());
                logger.write_output(&format!("\r\n[LOG] {stamp} logging stopped\r\n"));
            }
            logger
        };
        let Some(logger) = logger else { return Ok(None) };
        let path = logger.path().to_path_buf();
        self.close_log(logger).await;
        Ok(Some(path))
    }

    /// Waits (bounded) until the output received so far has reached the log.
    async fn drain_output(&self, session: &Arc<Session>) {
        let session = session.clone();
        let _ = self
            .inner
            .runtime
            .spawn(async move { tokio::time::timeout(FINISH_WAIT, session.terminal.text(TextScope::Screen)).await })
            .await;
    }

    /// Flushes and closes a log that is no longer current (bounded).
    async fn close_log(&self, logger: Arc<SessionLogger>) {
        let _ = self
            .inner
            .runtime
            .spawn(async move { tokio::time::timeout(FINISH_WAIT, logger.close()).await })
            .await;
    }

    /// The host of the profile the session was last started with: what
    /// its tab goes by when the profile is gone.
    pub fn started_host(&self, id: SessionId) -> Option<String> {
        self.inner.session(id).map(|s| lock(&s.started_with).target.host.clone())
    }

    /// The session's tab label (the profile's name when it was opened).
    pub fn session_label(&self, id: SessionId) -> Option<String> {
        self.inner.session(id).map(|s| s.label.clone())
    }

    /// Where a save dialog for terminal output or a log starts: today's log
    /// folder when it exists, else the logs folder.
    pub fn output_dialog_dir(&self) -> PathBuf {
        let logs = self.inner.logs_dir();
        let today = logs.join("nexus").join(chrono::Local::now().format("%Y-%m-%d").to_string());
        if today.is_dir() { today } else { logs }
    }

    /// Writes `text` to the file the user picked, replacing what is there
    /// and creating its folder. A name without an extension gets `.log`.
    /// Returns the path written.
    pub async fn save_text(&self, path: PathBuf, text: String) -> Result<PathBuf, WorkspaceError> {
        let path = with_log_extension(path);
        let target = path.clone();
        self.inner
            .runtime
            .spawn_blocking(move || -> std::io::Result<()> {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&target, text)
            })
            .await
            .map_err(std::io::Error::other)??;
        Ok(path)
    }

    /// The terminal palette sessions open with for the settings' theme mode.
    /// While the mode follows the app theme this is the Antigravity Dark
    /// palette, until the UI layer supplies an app palette.
    pub fn terminal_colors(&self) -> TerminalColors {
        colors_for(lock(&self.inner.settings).get().nexus_terminal_theme_mode)
    }
}

/// Dart `_askForLogPath`: a file name without a dot gets `.log`.
pub fn with_log_extension(path: PathBuf) -> PathBuf {
    let Some(name) = path.file_name() else { return path };
    if name.to_string_lossy().contains('.') {
        return path;
    }
    let mut name = name.to_os_string();
    name.push(".log");
    path.with_file_name(name)
}

/// The one palette rule shared by `open_session` and `terminal_colors`.
fn colors_for(mode: TerminalThemeMode) -> TerminalColors {
    builtin_colors(mode)
        .or_else(|| builtin_colors(TerminalThemeMode::AntigravityDark))
        .expect("the built-in dark theme exists")
}

/// Swaps the session's connection for the one `start` makes. The old
/// connection is outdated (generation bumped) before `close_old` runs, so its
/// final status is ignored; `start` runs after the close.
fn replace_connection(
    session: &Session,
    close_old: impl FnOnce(ConnectionHandle),
    start: impl FnOnce() -> ConnectionHandle,
) {
    session.generation.fetch_add(1, Ordering::AcqRel);
    let mut current = lock(&session.connection);
    if let Some(old) = current.take() {
        close_old(old);
    }
    *current = Some(start());
}

/// Starts a connection for `session` and a task that turns its status into
/// events. Bumps the session's generation so an older connection's status is
/// ignored.
fn launch(
    inner: &Arc<Inner>,
    session: &Arc<Session>,
    route: &ResolvedRoute,
    local_shell: &str,
    size: (u16, u16),
) -> ConnectionHandle {
    let generation = session.generation.fetch_add(1, Ordering::AcqRel) + 1;
    let (tx, mut rx) = unbounded_channel();
    let weak: Weak<Inner> = Arc::downgrade(inner);
    let id = session.id;
    inner.runtime.spawn(async move {
        while let Some(status) = rx.recv().await {
            let Some(inner) = weak.upgrade() else { break };
            if !on_status(&inner, id, generation, status).await {
                break;
            }
        }
    });
    let io = ConnectionIo { terminal: session.terminal.clone(), status: tx };
    if session.is_local {
        let dir = session.explorer.as_ref().map(|e| PathBuf::from(&e.dir));
        spawn_local_in(local_shell, dir, size, io)
    } else {
        let spec = match session.explorer.as_ref().and_then(|e| e.spec.clone()) {
            Some(spec) => spec,
            None => SshSpec::from_route(route, inner.paths.home()),
        };
        spawn_ssh(spec, size, io, inner.verifier.clone(), Some(id.0), &inner.runtime)
    }
}

/// Returns false when the session is gone or this connection is outdated.
async fn on_status(inner: &Arc<Inner>, id: SessionId, generation: u64, status: ConnectionStatus) -> bool {
    let Some(session) = inner.session(id) else { return false };
    if session.generation.load(Ordering::Acquire) != generation {
        return false;
    }
    if let ConnectionStatus::Connected { used_fallback, .. } = &status {
        session.ever_connected.store(true, Ordering::Release);
        let mut target = lock(&session.target);
        let host = host_in_use(&target.host, target.fallback_host.as_deref(), *used_fallback).to_owned();
        target.shown.host = host;
    }
    // As it is when the status comes: who hears of the end may change the
    // setting or restart the session before the check below.
    let auto_close = lock(&inner.settings).get().nexus_auto_close_tab_on_disconnect;
    *lock(&session.status) = status.clone();
    inner.emit_for(id, WorkspaceEvent::StateChanged { id, status: status.clone() });
    if !matches!(status, ConnectionStatus::Connected { .. })
        && !session.agent_pinned.load(Ordering::Acquire)
        && lock(&session.agent).take().is_some()
    {
        inner.emit_for(id, WorkspaceEvent::AgentChanged { id });
    }
    // A node's shell lands in the folder at every login, restarts included.
    if let (ConnectionStatus::Connected { .. }, Some(ExplorerShell { dir, spec: Some(_) })) = (&status, &session.explorer)
        && !dir.chars().any(char::is_control)
    {
        let connection = lock(&session.connection).clone();
        if let Some(connection) = connection {
            connection.send(format!("{}\r", cd_command(dir)).into_bytes());
        }
    }
    let ever_connected = session.ever_connected.load(Ordering::Acquire);
    if let Some(text) = end_screen_text(&status, ever_connected) {
        session.terminal.feed_local(text.as_bytes().to_vec());
    }
    // An end after a connection (`_wasEverConnected`); an earlier one is the
    // tab's banner and never closes it.
    // A File Explorer shell that ended by itself takes its tab with it; a lost
    // connection keeps it, so its error stays readable (unless the setting says).
    let closes = match (&status, &session.explorer) {
        (ConnectionStatus::Stopped { end }, Some(_)) => {
            !end.is_connection_lost() || auto_close
        }
        (ConnectionStatus::Stopped { .. }, None) => auto_close,
        _ => false,
    };
    if closes && ever_connected {
        if let Some(session) = inner.detach(id) {
            finish(session).await;
        }
        return false;
    }
    true
}

/// What to type after login to reach `dir` (Dart `cdCommand`).
fn cd_command(dir: &str) -> String {
    format!("cd -- {}", crate::files::shell::shell_quote(dir))
}

/// The bytes for a command: the text and Enter (a carriage return).
fn command_bytes(command: &str) -> Vec<u8> {
    format!("{command}\r").into_bytes()
}

/// Decodes `chunk` after the bytes left in `carry`, keeping an incomplete
/// trailing character for the next call. Invalid bytes become U+FFFD.
fn decode_chunk(carry: &mut Vec<u8>, chunk: &[u8]) -> String {
    carry.extend_from_slice(chunk);
    let mut out = String::new();
    let mut start = 0;
    loop {
        match std::str::from_utf8(&carry[start..]) {
            Ok(rest) => {
                out.push_str(rest);
                start = carry.len();
                break;
            }
            Err(e) => {
                let valid = start + e.valid_up_to();
                out.push_str(std::str::from_utf8(&carry[start..valid]).expect("validated"));
                match e.error_len() {
                    None => {
                        start = valid;
                        break;
                    }
                    Some(bad) => {
                        out.push('\u{FFFD}');
                        start = valid + bad;
                    }
                }
            }
        }
    }
    carry.drain(..start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_sent_with_a_carriage_return_not_a_line_feed() {
        assert_eq!(command_bytes("ls"), vec![b'l', b's', 13]);
    }

    /// At exit the terminal's queued output may wait for part of the limit
    /// only: the rest is always left for the log.
    #[test]
    fn the_exit_drain_leaves_part_of_the_limit_for_the_log() {
        let limit = std::time::Duration::from_secs(1);
        assert_eq!(exit_drain(limit), std::time::Duration::from_millis(600));
        assert!(exit_drain(limit) < limit);
        assert_eq!(exit_drain(std::time::Duration::ZERO), std::time::Duration::ZERO);
    }

    fn local_workspace() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::start(WorkspaceConfig {
            paths: AppPaths::with_roots(dir.path(), &dir.path().join("Documents")),
            prompter: Arc::new(crate::known_hosts::RejectAll),
            runtime: Some(tokio::runtime::Handle::current()),
        });
        (dir, ws)
    }

    fn stopped() -> ConnectionStatus {
        ConnectionStatus::Stopped { end: crate::connection::end::SessionEnd::exited(0) }
    }

    #[tokio::test]
    async fn the_generation_is_bumped_before_the_old_connection_is_closed() {
        let (_dir, ws) = local_workspace();
        let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let session = ws.inner.session(id).unwrap();
        let before = session.generation.load(Ordering::Acquire);
        let closed = std::cell::Cell::new(false);
        replace_connection(
            &session,
            |old| {
                assert_ne!(
                    session.generation.load(Ordering::Acquire),
                    before,
                    "the generation must change before the old connection is closed"
                );
                closed.set(true);
                old.close();
            },
            || {
                assert!(closed.get(), "the old connection was closed before the new one starts");
                assert_ne!(session.generation.load(Ordering::Acquire), before);
                ConnectionHandle::channel().0
            },
        );
        assert!(closed.get());
        ws.close_session(id);
    }

    #[tokio::test]
    async fn a_late_result_for_an_ended_connection_is_dropped() {
        use crate::agents::{AgentInfo, AgentKind, AgentState};
        let (_dir, ws) = local_workspace();
        let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let session = ws.inner.session(id).unwrap();
        // The test alone says how the connection is doing.
        let now = session.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let mut rx = ws.subscribe();
        let agent = || Some(AgentInfo { kind: AgentKind::Claude, state: AgentState::Idle, title: None });
        *lock(&session.status) = ConnectionStatus::Connected { used_fallback: false, via: None };
        ws.inner.store_agent(id, now - 1, agent());
        assert_eq!(ws.agent(id), None, "found on the connection before");
        *lock(&session.status) = stopped();
        ws.inner.store_agent(id, now, agent());
        assert_eq!(ws.agent(id), None, "the connection has ended");
        assert!(!std::iter::from_fn(|| rx.try_recv().ok()).any(|e| e == WorkspaceEvent::AgentChanged { id }));
        *lock(&session.status) = ConnectionStatus::Connected { used_fallback: false, via: None };
        ws.inner.store_agent(id, now, agent());
        assert_eq!(ws.agent(id), agent());

        // The time of a state goes on while only the title changes.
        let since = ws.agent_since(id).expect("since when it is idle");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let titled = |state| Some(AgentInfo { kind: AgentKind::Claude, state, title: Some("Fix login".into()) });
        ws.inner.store_agent(id, now, titled(AgentState::Idle));
        assert_eq!((ws.agent(id), ws.agent_since(id)), (titled(AgentState::Idle), Some(since)));
        ws.inner.store_agent(id, now, titled(AgentState::Working));
        let working = ws.agent_since(id).expect("since when it works");
        assert!(working > since);
        ws.pin_agent(id, agent());
        assert!(ws.agent_since(id).expect("a pinned agent has a time too") >= working);
        ws.pin_agent(id, None);
        assert_eq!(ws.agent_since(id), None);
        assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|e| e == WorkspaceEvent::AgentChanged { id }));
        ws.close_session(id);
    }

    #[tokio::test]
    async fn on_status_filters_by_generation() {
        let (_dir, ws) = local_workspace();
        let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let session = ws.inner.session(id).unwrap();
        let stale = session.generation.load(Ordering::Acquire);
        session.ever_connected.store(true, Ordering::Release);
        *lock(&session.status) = stopped();
        ws.restart_session(id).unwrap();
        let current = session.generation.load(Ordering::Acquire);
        assert_ne!(stale, current);

        // Auto-close on: a stale Stopped must not close.
        SettingsStore::update_blocking(&ws.inner.settings, |s| s.nexus_auto_close_tab_on_disconnect = true).unwrap();
        assert!(!on_status(&ws.inner, id, stale, stopped()).await);
        assert_eq!(ws.open_sessions().len(), 1, "the session stays open");
        assert!(!matches!(ws.status(id), Some(ConnectionStatus::Stopped { .. })));

        // Auto-close off: the current generation is taken.
        SettingsStore::update_blocking(&ws.inner.settings, |s| s.nexus_auto_close_tab_on_disconnect = false).unwrap();
        assert!(on_status(&ws.inner, id, current, stopped()).await);
        assert!(matches!(ws.status(id), Some(ConnectionStatus::Stopped { .. })));
        // The "Session stopped" block is gone: the tab draws an overlay.
        let text = ws.read_text(id, TextScope::ScreenAndScrollback).await.unwrap();
        assert!(!text.contains("Session stopped"), "{text}");
        ws.close_session(id);
    }

    #[test]
    fn an_end_hides_the_cursor_only_after_a_connection_or_a_failed_connect() {
        let failed = ConnectionStatus::Failed { message: "x".into() };
        let connected = ConnectionStatus::Connected { used_fallback: false, via: None };
        assert_eq!(end_screen_text(&stopped(), true), Some("\x1b[?25l"));
        assert_eq!(end_screen_text(&failed, false), Some("\x1b[?25l"));
        assert_eq!(end_screen_text(&failed, true), Some("\x1b[?25l"));
        assert_eq!(end_screen_text(&stopped(), false), None, "the tab shows its own bar");
        assert_eq!(end_screen_text(&connected, true), None);
        assert_eq!(end_screen_text(&ConnectionStatus::Connecting, true), None);
    }

    #[test]
    fn the_target_host_is_the_one_in_use() {
        assert_eq!(host_in_use("10.0.0.5", Some("10.0.0.6"), false), "10.0.0.5");
        assert_eq!(host_in_use("10.0.0.5", Some("10.0.0.6"), true), "10.0.0.6");
        assert_eq!(host_in_use("10.0.0.5", None, true), "10.0.0.5");
        assert_eq!(host_in_use("10.0.0.5", Some("  "), true), "10.0.0.5");
    }

    #[tokio::test]
    async fn a_local_session_has_a_local_target_and_an_unknown_one_none() {
        let (_dir, ws) = local_workspace();
        let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let target = ws.session_target(id).expect("a target");
        assert!(target.is_local && target.jump_host.is_none());
        ws.close_session(id);
        assert_eq!(ws.session_target(id), None);
    }

    #[test]
    fn the_restart_line_shows_the_cursor_again() {
        assert_eq!(restart_line("web01"), "\r\n\x1b[?25h\x1b[33m[SYS] Restarting session to web01...\x1b[0m\r\n");
    }

    #[tokio::test]
    async fn restart_emits_connecting_so_the_ui_sees_it() {
        let (_dir, ws) = local_workspace();
        let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let session = ws.inner.session(id).unwrap();
        *lock(&session.status) = stopped();
        let mut rx = ws.subscribe();
        ws.restart_session(id).unwrap();
        let mut saw = false;
        while let Ok(event) = rx.try_recv() {
            saw |= event == (WorkspaceEvent::StateChanged { id, status: ConnectionStatus::Connecting });
        }
        assert!(saw, "restart must emit StateChanged(Connecting)");
        ws.close_session(id);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_restarts_only_one_wins() {
        let (_dir, ws) = local_workspace();
        let ws = Arc::new(ws);
        let id = ws.open_session("sess_local_default", (80, 24)).unwrap();
        let session = ws.inner.session(id).unwrap();
        for round in 0..20 {
            *lock(&session.status) = stopped();
            let barrier = Arc::new(std::sync::Barrier::new(8));
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    let (ws, barrier) = (ws.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        barrier.wait();
                        ws.restart_session(id).is_ok()
                    })
                })
                .collect();
            let wins = handles.into_iter().map(|h| h.join().unwrap()).filter(|ok| *ok).count();
            assert!(wins <= 1, "round {round}: {wins} restarts won the same Stopped state");
        }
        ws.close_session(id);
    }

    #[test]
    fn a_character_split_across_chunks_is_decoded_whole() {
        let bytes = "a\u{e9}\u{4e2d}z".as_bytes();
        let mut carry = Vec::new();
        let mut out = String::new();
        for b in bytes {
            out.push_str(&decode_chunk(&mut carry, &[*b]));
        }
        assert_eq!(out, "a\u{e9}\u{4e2d}z");
        assert!(carry.is_empty());
    }

    #[test]
    fn invalid_bytes_become_a_replacement_character() {
        let mut carry = Vec::new();
        assert_eq!(decode_chunk(&mut carry, b"a\xffb"), "a\u{FFFD}b");
        assert!(carry.is_empty());
    }
}
