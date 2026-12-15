//! The session tree: folders and profiles kept in a folder of `.nxsh` files
//! or in the older single `sessions.json` (see `storage`), with the
//! clipboard, delete, move and jump-route rules of the Dart
//! `SessionManagerService`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::Local;
use regex::Regex;

use super::model::{
    new_folder_id, new_session_id, parse_sessions, render_sessions, AuthMethod, JumpHostMode,
    SessionFolder, SessionProfile, SessionProtocol,
};
use super::nxsh::file_name_problem;
use super::storage::{snapshot, Opened, Storage};
use super::SessionsError;
use crate::fsio::write_atomic;

const LOCAL_ID: &str = "sess_local_default";

#[derive(Debug, Clone, PartialEq)]
pub enum ItemRef {
    Session(String),
    Folder(String),
}

#[derive(Clone, PartialEq)]
pub struct PrivateKeyRef {
    pub path: String,
    pub passphrase: Option<String>,
}

#[derive(Clone, PartialEq)]
pub struct ResolvedRoute {
    pub target: SessionProfile,
    pub jump_host: Option<String>,
    pub jump_port: u16,
    pub jump_fallback_host: Option<String>,
    pub jump_username: Option<String>,
    pub jump_password: Option<String>,
    pub jump_private_key: Option<PrivateKeyRef>,
}

impl std::fmt::Debug for PrivateKeyRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrivateKeyRef")
            .field("path", &self.path)
            .field("passphrase", &crate::redact::SecretOpt(&self.passphrase))
            .finish()
    }
}

impl std::fmt::Debug for ResolvedRoute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedRoute")
            .field("target", &self.target)
            .field("jump_host", &self.jump_host)
            .field("jump_port", &self.jump_port)
            .field("jump_fallback_host", &self.jump_fallback_host)
            .field("jump_username", &self.jump_username)
            .field("jump_password", &crate::redact::SecretOpt(&self.jump_password))
            .field("jump_private_key", &self.jump_private_key)
            .finish()
    }
}

impl ResolvedRoute {
    pub(crate) fn direct(target: SessionProfile) -> ResolvedRoute {
        ResolvedRoute {
            target,
            jump_host: None,
            jump_port: 22,
            jump_fallback_host: None,
            jump_username: None,
            jump_password: None,
            jump_private_key: None,
        }
    }

    pub fn has_jump_host(&self) -> bool {
        self.jump_host.as_deref().is_some_and(|h| !h.is_empty())
    }
}

#[derive(Clone)]
struct Clipboard {
    cut: bool,
    item: ItemRef,
}

/// A new login for the SSH sessions of a folder (Dart `changeCredentials`).
/// No `Debug`: it holds a password.
#[derive(Clone, Copy)]
pub struct CredentialChange<'a> {
    pub folder_id: &'a str,
    pub include_subfolders: bool,
    /// Only sessions logging in as this user; `Some("")` is the sessions
    /// without one, `None` every session.
    pub only_username: Option<&'a str>,
    /// Trimmed; blank leaves usernames alone.
    pub new_username: &'a str,
    /// Taken as typed; empty leaves passwords alone.
    pub new_password: &'a str,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CredentialChangeSummary {
    pub sessions: usize,
    pub usernames: usize,
    pub passwords: usize,
}

impl CredentialChange<'_> {
    /// `s` with the new login, or `None` when it is filtered out or already
    /// holds it. A password is only given to sessions that log in with one.
    /// Jump host logins are not touched.
    fn apply_to(&self, s: &SessionProfile) -> Option<SessionProfile> {
        if self.only_username.is_some_and(|only| s.username != only) {
            return None;
        }
        let username = self.new_username.trim();
        let set_username = !username.is_empty() && username != s.username;
        let set_password = !self.new_password.is_empty()
            && s.auth_method == AuthMethod::Password
            && self.new_password != s.password;
        if !set_username && !set_password {
            return None;
        }
        let mut changed = s.clone();
        if set_username {
            changed.username = username.to_owned();
        }
        if set_password {
            changed.password = self.new_password.to_owned();
        }
        Some(changed)
    }
}

/// `Storage` means part of a change was not saved; the lists are then what is
/// really there, so the next step still runs and the error is returned last.
fn carry_on(result: Result<(), SessionsError>) -> Result<Option<SessionsError>, SessionsError> {
    match result {
        Ok(()) => Ok(None),
        Err(e @ SessionsError::Storage(_)) => Ok(Some(e)),
        Err(e) => Err(e),
    }
}

pub struct SessionManager {
    storage: Storage,
    folders: Vec<SessionFolder>,
    sessions: Vec<SessionProfile>,
    clipboard: Option<Clipboard>,
}

fn now_micros() -> i64 {
    Local::now().timestamp_micros()
}

pub(super) fn local_session() -> SessionProfile {
    let mut s = SessionProfile::new(LOCAL_ID.into(), "LOCAL".into(), Local::now().naive_local());
    s.protocol = SessionProtocol::Local;
    s.description = "Local system shell".into();
    s
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn by_name_key(name: &str) -> String {
    name.to_lowercase()
}

impl SessionManager {
    /// Reads `path`, a single `sessions.json`. A missing file is seeded with
    /// the LOCAL session and saved. A file that cannot be read or parsed is
    /// left untouched and the manager turns read-only (`load_error`).
    pub fn load(path: PathBuf) -> SessionManager {
        Self::opened(Storage::open_file(path, true))
    }

    /// Like `load`, but a missing or empty file is seeded with the local
    /// session in memory only; nothing is written (and so no data folder is
    /// created) until the first real change. Used while a failed first-run
    /// import is waiting to be retried.
    pub fn load_without_seed_write(path: PathBuf) -> SessionManager {
        Self::opened(Storage::open_file(path, false))
    }

    /// Dart `openStorage`: the sessions folder. Until an existing
    /// `legacy_file` has been moved there it stays in use, and
    /// `pending_migration` says how many sessions wait in it.
    pub fn open_storage(folder: PathBuf, legacy_file: PathBuf) -> SessionManager {
        Self::opened(Storage::open(folder, legacy_file, true))
    }

    /// Like `open_storage`, but a seeded LOCAL session stays in memory until
    /// the first real change (see `load_without_seed_write`).
    pub fn open_storage_without_seed_write(folder: PathBuf, legacy_file: PathBuf) -> SessionManager {
        Self::opened(Storage::open(folder, legacy_file, false))
    }

    fn opened(opened: Opened) -> SessionManager {
        let Opened { storage, folders, sessions } = opened;
        SessionManager { storage, folders, sessions, clipboard: None }
    }

    /// Why the sessions file or folder could not be read. The manager is
    /// read-only while this is set.
    pub fn load_error(&self) -> Option<&str> {
        self.storage.load_error()
    }

    fn writable(&self) -> Result<(), SessionsError> {
        if self.load_error().is_some() {
            Err(SessionsError::ReadOnly)
        } else {
            Ok(())
        }
    }

    /// Writes the tree. With the single file a failure puts memory back to
    /// what is on disk, so a failed change leaves no trace. In the folder a
    /// file changed outside the app is never overwritten: the folder is read
    /// again and the problem is in `storage_warning` and in the error
    /// (`SessionsError::Storage`).
    fn save(&mut self) -> Result<(), SessionsError> {
        self.storage.save(&mut self.folders, &mut self.sessions)
    }

    pub fn uses_folder(&self) -> bool {
        self.storage.uses_folder()
    }

    /// The sessions folder, also while the old file is still in use.
    pub fn storage_folder(&self) -> &Path {
        self.storage.folder()
    }

    /// How many sessions wait in the old file, when the user should be asked
    /// to move them.
    pub fn pending_migration(&self) -> Option<usize> {
        self.storage.pending_migration()
    }

    /// Dart `migrateToFolder`. `Err` says why not; the old file is then
    /// still in use.
    pub fn migrate_to_folder(&mut self) -> Result<(), String> {
        self.storage.migrate(&mut self.folders, &mut self.sessions)
    }

    /// What the user should know about the sessions storage, one problem per
    /// line.
    pub fn storage_warning(&self) -> Option<String> {
        self.storage.warning()
    }

    /// Called when `storage_warning` is on screen; a later `reload` may then
    /// drop the save problems.
    pub fn mark_warning_seen(&mut self) {
        self.storage.mark_warning_seen();
    }

    /// Reads the folder again, picking up changes made outside the app.
    /// Does nothing while the single file is in use.
    pub fn reload(&mut self) {
        self.storage.reload(&mut self.folders, &mut self.sessions);
    }

    /// Dart `nameProblem`: why `name` cannot be used for a session or folder
    /// in `parent_id`, or `None`. Names only have to be file names once
    /// sessions are kept as files.
    pub fn name_problem(
        &self,
        name: &str,
        parent_id: Option<&str>,
        is_folder: bool,
        except_id: Option<&str>,
    ) -> Option<String> {
        if !self.uses_folder() {
            return None;
        }
        if let Some(problem) = file_name_problem(name) {
            return Some(problem);
        }
        let lower = name.to_lowercase();
        let taken = if is_folder {
            self.child_folders(parent_id)
                .iter()
                .any(|f| Some(f.id.as_str()) != except_id && f.name.to_lowercase() == lower)
        } else {
            self.child_sessions(parent_id)
                .iter()
                .any(|s| Some(s.id.as_str()) != except_id && s.name.to_lowercase() == lower)
        };
        taken.then(|| format!("\"{name}\" already exists in this folder."))
    }

    pub fn folders(&self) -> &[SessionFolder] {
        &self.folders
    }

    pub fn sessions(&self) -> &[SessionProfile] {
        &self.sessions
    }

    pub fn session(&self, id: &str) -> Option<&SessionProfile> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn child_folders(&self, parent: Option<&str>) -> Vec<&SessionFolder> {
        let mut v: Vec<_> = self
            .folders
            .iter()
            .filter(|f| f.parent_id.as_deref() == parent)
            .collect();
        v.sort_by_key(|f| by_name_key(&f.name));
        v
    }

    pub fn child_sessions(&self, parent: Option<&str>) -> Vec<&SessionProfile> {
        let mut v: Vec<_> = self
            .sessions
            .iter()
            .filter(|s| s.parent_id.as_deref() == parent)
            .collect();
        v.sort_by_key(|s| by_name_key(&s.name));
        v
    }

    pub fn breadcrumb(&self, folder: Option<&str>) -> Vec<&SessionFolder> {
        let mut path = Vec::new();
        let mut visited = std::collections::HashSet::new();
        let mut current = folder;
        while let Some(id) = current {
            if !visited.insert(id) {
                break;
            }
            let Some(f) = self.folders.iter().find(|f| f.id == id) else {
                break;
            };
            path.insert(0, f);
            current = f.parent_id.as_deref();
        }
        path
    }

    pub fn full_path_label(&self, session: &SessionProfile) -> String {
        let crumbs = self.breadcrumb(session.parent_id.as_deref());
        if crumbs.is_empty() {
            return session.name.clone();
        }
        let names: Vec<&str> = crumbs.iter().map(|c| c.name.as_str()).collect();
        format!("{} / {}", names.join(" / "), session.name)
    }

    /// The sessions screen search: folders by name; sessions by name, host,
    /// username or description; every folder level, case-insensitive, in
    /// stored order (the Dart screen does not sort search results). An empty
    /// query matches nothing (the screen shows the normal listing instead).
    pub fn search(&self, query: &str) -> (Vec<&SessionFolder>, Vec<&SessionProfile>) {
        let q = query.to_lowercase();
        if q.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let folders = self
            .folders
            .iter()
            .filter(|f| f.name.to_lowercase().contains(&q))
            .collect();
        let sessions = self
            .sessions
            .iter()
            .filter(|s| {
                s.name.to_lowercase().contains(&q)
                    || s.host.to_lowercase().contains(&q)
                    || s.username.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
            })
            .collect();
        (folders, sessions)
    }

    fn free_session_id(&self) -> String {
        let mut micros = now_micros();
        while self.sessions.iter().any(|s| s.id == new_session_id(micros)) {
            micros += 1;
        }
        new_session_id(micros)
    }

    fn free_folder_id(&self) -> String {
        let mut micros = now_micros();
        while self.folders.iter().any(|f| f.id == new_folder_id(micros)) {
            micros += 1;
        }
        new_folder_id(micros)
    }

    pub fn create_folder(
        &mut self,
        parent: Option<&str>,
        name: &str,
        description: &str,
    ) -> Result<SessionFolder, SessionsError> {
        self.writable()?;
        let folder = SessionFolder {
            id: self.free_folder_id(),
            parent_id: parent.map(str::to_string),
            name: name.to_string(),
            description: description.to_string(),
            modified_at: Local::now().naive_local(),
        };
        self.folders.push(folder.clone());
        self.save()?;
        Ok(folder)
    }

    pub fn create_session(&mut self, profile: SessionProfile) -> Result<SessionProfile, SessionsError> {
        self.writable()?;
        self.sessions.push(profile.clone());
        self.save()?;
        Ok(profile)
    }

    /// Replaces the session with the same id and stamps `modified_at`; an
    /// unknown id is ignored, as in Dart.
    pub fn update_session(&mut self, mut profile: SessionProfile) -> Result<(), SessionsError> {
        self.writable()?;
        if let Some(slot) = self.sessions.iter_mut().find(|s| s.id == profile.id) {
            profile.modified_at = Local::now().naive_local();
            *slot = profile;
            self.save()?;
        }
        Ok(())
    }

    pub fn update_folder(&mut self, mut folder: SessionFolder) -> Result<(), SessionsError> {
        self.writable()?;
        if let Some(slot) = self.folders.iter_mut().find(|f| f.id == folder.id) {
            folder.modified_at = Local::now().naive_local();
            *slot = folder;
            self.save()?;
        }
        Ok(())
    }

    pub fn dependent_sessions(&self, jump_session_id: &str) -> Vec<&SessionProfile> {
        self.sessions
            .iter()
            .filter(|s| {
                s.jump_host_mode == JumpHostMode::ExistingSession
                    && s.jump_session_id.as_deref() == Some(jump_session_id)
            })
            .collect()
    }

    pub fn delete_session(&mut self, id: &str) -> Result<(), SessionsError> {
        self.delete_sessions(&[id.to_owned()])
    }

    /// Dart `deleteSessions`. Sessions that used a deleted one as jump host go
    /// back to a direct connection; one that could not be deleted keeps its
    /// dependants.
    pub fn delete_sessions(&mut self, ids: &[String]) -> Result<(), SessionsError> {
        self.writable()?;
        let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if !self.sessions.iter().any(|s| ids.contains(s.id.as_str())) {
            return Ok(());
        }
        self.sessions.retain(|s| !ids.contains(s.id.as_str()));
        let held = carry_on(self.save())?;
        // The folder itself is gone: what was deleted is not known.
        if self.load_error().is_some() {
            return held.map_or(Ok(()), Err);
        }
        let gone: HashSet<&str> = ids.iter().copied().filter(|id| self.session(id).is_none()).collect();
        let stamp = Local::now().naive_local();
        let mut reset = false;
        for s in &mut self.sessions {
            if s.jump_host_mode == JumpHostMode::ExistingSession
                && s.jump_session_id.as_deref().is_some_and(|jump| gone.contains(jump))
            {
                s.jump_host_mode = JumpHostMode::Direct;
                s.jump_session_id = None;
                s.modified_at = stamp;
                reset = true;
            }
        }
        let then = if reset { self.save() } else { Ok(()) };
        held.map_or(then, Err)
    }

    /// `id` and every folder below it.
    fn folder_subtree(&self, id: &str) -> HashSet<String> {
        // The set doubles as the visited guard against a parent cycle.
        let mut found = HashSet::from([id.to_owned()]);
        let mut pending = vec![id.to_owned()];
        while let Some(current) = pending.pop() {
            for f in &self.folders {
                if f.parent_id.as_deref() == Some(current.as_str()) && found.insert(f.id.clone()) {
                    pending.push(f.id.clone());
                }
            }
        }
        found
    }

    /// Dart `deleteFolder`: the folder, everything below it and their
    /// sessions. A session that could not be deleted keeps its folder and
    /// those above.
    pub fn delete_folder(&mut self, id: &str) -> Result<(), SessionsError> {
        self.writable()?;
        let mut doomed = self.folder_subtree(id);
        let victims: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| s.parent_id.as_ref().is_some_and(|p| doomed.contains(p)))
            .map(|s| s.id.clone())
            .collect();
        let held = carry_on(self.delete_sessions(&victims))?;
        if self.load_error().is_some() {
            return held.map_or(Ok(()), Err);
        }
        for s in &self.sessions {
            for folder in self.breadcrumb(s.parent_id.as_deref()) {
                doomed.remove(&folder.id);
            }
        }
        self.folders.retain(|f| !doomed.contains(&f.id));
        let then = self.save();
        held.map_or(then, Err)
    }

    /// The SSH sessions directly in `folder_id`, or in it and every folder
    /// below it.
    pub fn sessions_in_folder(&self, folder_id: &str, include_subfolders: bool) -> Vec<&SessionProfile> {
        let folders = if include_subfolders {
            self.folder_subtree(folder_id)
        } else {
            HashSet::from([folder_id.to_owned()])
        };
        self.sessions
            .iter()
            .filter(|s| {
                s.protocol == SessionProtocol::Ssh && s.parent_id.as_ref().is_some_and(|p| folders.contains(p))
            })
            .collect()
    }

    /// What `change_credentials` would do with the same `change`.
    pub fn summarize_credential_change(&self, change: &CredentialChange) -> CredentialChangeSummary {
        let mut summary = CredentialChangeSummary::default();
        for s in self.sessions_in_folder(change.folder_id, change.include_subfolders) {
            if let Some(changed) = change.apply_to(s) {
                summary.sessions += 1;
                summary.usernames += usize::from(changed.username != s.username);
                summary.passwords += usize::from(changed.password != s.password);
            }
        }
        summary
    }

    /// Sets the username and/or password of the SSH sessions `change` names
    /// and returns how many changed.
    pub fn change_credentials(&mut self, change: &CredentialChange) -> Result<usize, SessionsError> {
        self.writable()?;
        let changed: Vec<SessionProfile> = self
            .sessions_in_folder(change.folder_id, change.include_subfolders)
            .into_iter()
            .filter_map(|s| change.apply_to(s))
            .collect();
        let count = changed.len();
        if count == 0 {
            return Ok(0);
        }
        let stamp = Local::now().naive_local();
        for mut new in changed {
            new.modified_at = stamp;
            if let Some(slot) = self.sessions.iter_mut().find(|s| s.id == new.id) {
                *slot = new;
            }
        }
        self.save()?;
        Ok(count)
    }

    pub fn copy_item(&mut self, item: ItemRef) {
        self.clipboard = Some(Clipboard { cut: false, item });
    }

    pub fn cut_item(&mut self, item: ItemRef) {
        self.clipboard = Some(Clipboard { cut: true, item });
    }

    pub fn has_clipboard(&self) -> bool {
        self.clipboard.is_some()
    }

    /// True when `candidate` is `ancestor` or sits below it.
    fn is_folder_descendant_of(&self, candidate: &str, ancestor: &str) -> bool {
        let mut visited = std::collections::HashSet::new();
        let mut current = Some(candidate);
        while let Some(id) = current {
            if !visited.insert(id) {
                break;
            }
            if id == ancestor {
                return true;
            }
            current = self
                .folders
                .iter()
                .find(|f| f.id == id)
                .and_then(|f| f.parent_id.as_deref());
        }
        false
    }

    fn set_session_parent(&mut self, id: &str, target: Option<&str>) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            s.parent_id = target.map(str::to_string);
            s.modified_at = Local::now().naive_local();
        }
    }

    fn set_folder_parent(&mut self, id: &str, target: Option<&str>) {
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == id) {
            f.parent_id = target.map(str::to_string);
            f.modified_at = Local::now().naive_local();
        }
    }

    fn check_folder_move(&self, id: &str, target: Option<&str>) -> Result<(), SessionsError> {
        match target {
            Some(t) if self.is_folder_descendant_of(t, id) => Err(SessionsError::InvalidMove(
                "cannot move a folder into its own descendant".into(),
            )),
            _ => Ok(()),
        }
    }

    pub fn paste_into(&mut self, target: Option<&str>) -> Result<(), SessionsError> {
        self.writable()?;
        let Some(clip) = self.clipboard.as_ref() else {
            return Ok(());
        };
        let (cut, item) = (clip.cut, clip.item.clone());
        let previous_clipboard = self.clipboard.clone();
        if cut {
            match &item {
                ItemRef::Session(id) => self.set_session_parent(id, target),
                ItemRef::Folder(id) => {
                    self.check_folder_move(id, target)?;
                    self.set_folder_parent(id, target);
                }
            }
            self.clipboard = None;
        } else {
            match &item {
                ItemRef::Session(id) => {
                    if let Some(orig) = self.session(id).cloned() {
                        let mut clone = orig.clone();
                        clone.id = self.free_session_id();
                        clone.parent_id = target.map(str::to_string);
                        clone.name = self.unique_copy_name(&orig.name, target, false);
                        clone.modified_at = Local::now().naive_local();
                        self.sessions.push(clone);
                    }
                }
                ItemRef::Folder(id) => {
                    if let Some(orig) = self.folders.iter().find(|f| f.id == *id).cloned() {
                        let name = self.unique_copy_name(&orig.name, target, true);
                        let folders = self.folders.clone();
                        let sessions = self.sessions.clone();
                        self.deep_clone_folder(&folders, &sessions, &orig.id, target, name);
                    }
                }
            }
        }
        let result = self.save();
        if result.is_err() {
            self.clipboard = previous_clipboard;
        }
        result
    }

    /// Clones `source` and everything below it. The source subtree is read
    /// from `folders`/`sessions`, snapshots taken before anything was added,
    /// so pasting a folder into itself copies the original subtree once.
    fn deep_clone_folder(
        &mut self,
        folders: &[SessionFolder],
        sessions: &[SessionProfile],
        source: &str,
        target_parent: Option<&str>,
        name: String,
    ) {
        let Some(orig) = folders.iter().find(|f| f.id == source) else {
            return;
        };
        let new_folder = SessionFolder {
            id: self.free_folder_id(),
            parent_id: target_parent.map(str::to_string),
            name,
            description: orig.description.clone(),
            modified_at: Local::now().naive_local(),
        };
        let new_id = new_folder.id.clone();
        self.folders.push(new_folder);

        for s in sessions.iter().filter(|s| s.parent_id.as_deref() == Some(source)) {
            let mut s = s.clone();
            s.id = self.free_session_id();
            s.parent_id = Some(new_id.clone());
            s.modified_at = Local::now().naive_local();
            self.sessions.push(s);
        }

        for cf in folders.iter().filter(|f| f.parent_id.as_deref() == Some(source)) {
            self.deep_clone_folder(folders, sessions, &cf.id, Some(&new_id), cf.name.clone());
        }
    }

    /// Dart `_generateUniqueSessionName` / `_generateUniqueFolderName`.
    fn unique_copy_name(&self, base: &str, parent: Option<&str>, folder: bool) -> String {
        let siblings: std::collections::HashSet<&str> = if folder {
            self.folders
                .iter()
                .filter(|f| f.parent_id.as_deref() == parent)
                .map(|f| f.name.as_str())
                .collect()
        } else {
            self.sessions
                .iter()
                .filter(|s| s.parent_id.as_deref() == parent)
                .map(|s| s.name.as_str())
                .collect()
        };
        let is_copy = base.contains(" - Copy");
        let name = if is_copy { base.to_string() } else { format!("{base} - Copy") };
        if !siblings.contains(name.as_str()) {
            return name;
        }
        let prefix = if is_copy {
            let re = Regex::new(r" - Copy( \(\d+\))?$").expect("static regex");
            re.replace_all(base, " - Copy").into_owned()
        } else {
            format!("{base} - Copy")
        };
        let mut counter = 2;
        while siblings.contains(format!("{prefix} ({counter})").as_str()) {
            counter += 1;
        }
        format!("{prefix} ({counter})")
    }

    pub fn move_session(&mut self, id: &str, target: Option<&str>) -> Result<(), SessionsError> {
        self.writable()?;
        let Some(s) = self.session(id) else {
            return Ok(());
        };
        if s.parent_id.as_deref() == target {
            return Ok(());
        }
        self.set_session_parent(id, target);
        self.save()
    }

    pub fn move_folder(&mut self, id: &str, target: Option<&str>) -> Result<(), SessionsError> {
        self.writable()?;
        if Some(id) == target {
            return Ok(());
        }
        self.check_folder_move(id, target)?;
        let Some(f) = self.folders.iter().find(|f| f.id == id) else {
            return Ok(());
        };
        if f.parent_id.as_deref() == target {
            return Ok(());
        }
        self.set_folder_parent(id, target);
        self.save()
    }

    pub fn duplicate_session(&mut self, id: &str) -> Result<SessionProfile, SessionsError> {
        self.writable()?;
        let orig = self
            .session(id)
            .cloned()
            .ok_or_else(|| SessionsError::NotFound(id.to_string()))?;
        let mut clone = orig.clone();
        clone.id = self.free_session_id();
        clone.name = self.unique_copy_name(&orig.name, orig.parent_id.as_deref(), false);
        clone.modified_at = Local::now().naive_local();
        self.sessions.push(clone.clone());
        self.save()?;
        Ok(clone)
    }

    /// Dart `resolveSshRoute`: the jump host is the last session in an
    /// existing-session chain.
    pub fn resolve_route(&self, session: &SessionProfile) -> Result<ResolvedRoute, SessionsError> {
        if session.jump_host_mode == JumpHostMode::Direct
            || session.protocol == SessionProtocol::Local
        {
            return Ok(ResolvedRoute::direct(session.clone()));
        }
        if session.jump_host_mode == JumpHostMode::CustomJumpHost {
            return Ok(ResolvedRoute {
                target: session.clone(),
                jump_host: session.custom_jump_host.clone(),
                jump_port: session.custom_jump_port,
                jump_fallback_host: session.custom_jump_fallback_host.clone(),
                jump_username: session.custom_jump_username.clone(),
                jump_password: session.custom_jump_password.clone(),
                jump_private_key: None,
            });
        }

        let mut visited = std::collections::HashSet::new();
        visited.insert(session.id.clone());
        let mut current = session.jump_session_id.clone();
        let mut jump: Option<&SessionProfile> = None;
        while let Some(id) = current {
            if !visited.insert(id.clone()) {
                return Err(SessionsError::CircularJumpHost(format!(
                    "Circular jump host dependency detected on session {id}"
                )));
            }
            jump = self.session(&id);
            let Some(j) = jump else { break };
            if j.jump_host_mode == JumpHostMode::ExistingSession {
                current = j.jump_session_id.clone();
            } else {
                break;
            }
        }

        let Some(j) = jump else {
            return Ok(ResolvedRoute::direct(session.clone()));
        };
        let key_path = j.private_key_path.as_deref().map(str::trim).unwrap_or("");
        let jump_private_key = (j.auth_method == AuthMethod::PrivateKey && !key_path.is_empty())
            .then(|| PrivateKeyRef {
                path: key_path.to_string(),
                passphrase: j.private_key_passphrase.clone(),
            });
        Ok(ResolvedRoute {
            target: session.clone(),
            jump_host: Some(j.host.clone()),
            jump_port: j.port,
            jump_fallback_host: j.fallback_host.clone(),
            jump_username: Some(j.username.clone()),
            jump_password: Some(j.password.clone()),
            jump_private_key,
        })
    }

    /// Refused while the manager is read-only (the in-memory tree is empty
    /// then) and when `path` is the manager's own sessions file, which would
    /// replace the store with an export (`InvalidMove`).
    pub fn export_to_file(&self, path: &Path) -> Result<(), SessionsError> {
        self.writable()?;
        if same_file(path, self.storage.file()) {
            return Err(SessionsError::InvalidMove(
                "cannot export over the sessions file itself".into(),
            ));
        }
        write_atomic(path, render_sessions(&snapshot(&self.folders, &self.sessions)).as_bytes())?;
        Ok(())
    }

    /// Dart `importFromFile`: `merge` appends entries whose id is new (an
    /// existing id keeps the local copy); otherwise everything is replaced.
    pub fn import_from_file(&mut self, path: &Path, merge: bool) -> Result<(), SessionsError> {
        self.writable()?;
        let text = std::fs::read_to_string(path)?;
        let file = parse_sessions(&text)?;
        if !merge {
            self.folders.clear();
            self.sessions.clear();
        }
        for f in file.folders {
            if !self.folders.iter().any(|x| x.id == f.id) {
                self.folders.push(f);
            }
        }
        for s in file.sessions {
            if !self.sessions.iter().any(|x| x.id == s.id) {
                self.sessions.push(s);
            }
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::model::*;
    use crate::sessions::SessionsError;
    use tempfile::TempDir;

    fn now() -> chrono::NaiveDateTime {
        chrono::Local::now().naive_local()
    }

    fn setup() -> (TempDir, std::path::PathBuf, SessionManager) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        let mgr = SessionManager::load(path.clone());
        (dir, path, mgr)
    }

    fn ssh(id: &str, name: &str, host: &str) -> SessionProfile {
        let mut p = SessionProfile::new(id.into(), name.into(), now());
        p.host = host.into();
        p
    }

    fn names<T>(items: &[&T], f: impl Fn(&T) -> &str) -> Vec<String> {
        items.iter().map(|i| f(i).to_string()).collect()
    }

    fn folder<'a>(mgr: &'a SessionManager, id: &str) -> &'a SessionFolder {
        mgr.folders().iter().find(|f| f.id == id).unwrap()
    }

    #[test]
    fn a_missing_file_seeds_the_local_session_and_saves_it() {
        let (_d, path, mgr) = setup();
        assert!(mgr.load_error().is_none());
        assert_eq!(mgr.sessions().len(), 1);
        let s = &mgr.sessions()[0];
        assert_eq!(s.id, "sess_local_default");
        assert_eq!(s.name, "LOCAL");
        assert_eq!(s.protocol, SessionProtocol::Local);
        assert_eq!(s.description, "Local system shell");
        assert_eq!(s.parent_id, None);
        assert!(path.exists());
    }

    #[test]
    fn a_file_loaded_alone_has_no_folder_rules() {
        let (dir, path, mut mgr) = setup();
        assert!(!mgr.uses_folder());
        assert_eq!(mgr.storage_folder(), Path::new(""));
        assert_eq!(mgr.pending_migration(), None);
        assert_eq!(mgr.name_problem("a/b", None, false, None), None);
        assert_eq!(mgr.migrate_to_folder(), Err("There is nothing to move.".to_string()));
        // The guard for an old file another window moved is only for
        // `open_storage`: a file loaded alone is saved again.
        std::fs::write(dir.path().join("sessions.json.migrated"), "{}").unwrap();
        std::fs::remove_file(&path).unwrap();
        mgr.create_session(ssh("s", "S", "h")).unwrap();
        assert!(path.exists());
        mgr.reload();
        assert!(mgr.session("s").is_some());
        assert_eq!(mgr.storage_warning(), None);
    }

    #[test]
    fn a_corrupt_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        let bytes: &[u8] = b"{\"version\":1,\"sessions\":[{\"id\":\"s1\",\"na";
        std::fs::write(&path, bytes).unwrap();
        let mut mgr = SessionManager::load(path.clone());
        assert!(mgr.load_error().is_some());
        assert!(mgr.sessions().is_empty());
        assert!(matches!(
            mgr.create_session(ssh("x", "X", "h")),
            Err(SessionsError::ReadOnly)
        ));
        assert!(matches!(mgr.create_folder(None, "F", ""), Err(SessionsError::ReadOnly)));
        assert!(matches!(mgr.delete_session("s1"), Err(SessionsError::ReadOnly)));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn an_empty_session_list_gets_the_local_session() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        std::fs::write(&path, "{\"version\":1,\"folders\":[],\"sessions\":[]}").unwrap();
        let mgr = SessionManager::load(path);
        assert!(mgr.load_error().is_none());
        assert_eq!(mgr.sessions().len(), 1);
        assert_eq!(mgr.sessions()[0].id, "sess_local_default");
    }

    #[test]
    fn saved_changes_survive_a_reload() {
        let (_d, path, mut mgr) = setup();
        let f = mgr.create_folder(None, "F", "d").unwrap();
        let mut s = ssh("s1", "S", "h");
        s.parent_id = Some(f.id.clone());
        mgr.create_session(s).unwrap();
        let again = SessionManager::load(path);
        assert_eq!(again.folders().len(), 1);
        assert!(again.session("s1").is_some());
    }

    #[test]
    fn creates_folders_sessions_and_resolves_breadcrumb_path() {
        let (_d, _p, mut mgr) = setup();
        let f1 = mgr.create_folder(None, "TSEL_PS", "").unwrap();
        let sub = mgr.create_folder(Some(&f1.id), "CLUSTER_A", "").unwrap();
        let mut s = ssh("sess_sub", "NODE_1", "10.0.0.1");
        s.parent_id = Some(sub.id.clone());
        let s = mgr.create_session(s).unwrap();
        assert!(names(&mgr.child_folders(None), |f| &f.name).contains(&"TSEL_PS".to_string()));
        assert_eq!(names(&mgr.child_folders(Some(&f1.id)), |f| &f.name), ["CLUSTER_A"]);
        assert_eq!(names(&mgr.child_sessions(Some(&sub.id)), |s| &s.name), ["NODE_1"]);
        assert_eq!(names(&mgr.breadcrumb(Some(&sub.id)), |f| &f.name), ["TSEL_PS", "CLUSTER_A"]);
        assert!(mgr.breadcrumb(None).is_empty());
        assert_eq!(mgr.full_path_label(&s), "TSEL_PS / CLUSTER_A / NODE_1");
        let root = ssh("r", "ROOT", "h");
        assert_eq!(mgr.full_path_label(&root), "ROOT");
    }

    #[test]
    fn copy_names_follow_dart() {
        let (_d, _p, mut mgr) = setup();
        mgr.create_session(ssh("web", "web", "h")).unwrap();
        let d1 = mgr.duplicate_session("web").unwrap();
        assert_eq!(d1.name, "web - Copy");
        assert_ne!(d1.id, "web");
        let d2 = mgr.duplicate_session("web").unwrap();
        assert_eq!(d2.name, "web - Copy (2)");
        // Copying "web - Copy" skips the taken "(2)".
        let d3 = mgr.duplicate_session(&d1.id).unwrap();
        assert_eq!(d3.name, "web - Copy (3)");
        // With only "web" and "web - Copy": copying the copy gives "(2)".
        let (_d, _p, mut m2) = setup();
        m2.create_session(ssh("a", "web", "h")).unwrap();
        let c1 = m2.duplicate_session("a").unwrap();
        assert_eq!(m2.duplicate_session(&c1.id).unwrap().name, "web - Copy (2)");
    }

    #[test]
    fn duplicating_a_missing_session_is_not_found() {
        let (_d, _p, mut mgr) = setup();
        assert!(matches!(mgr.duplicate_session("nope"), Err(SessionsError::NotFound(_))));
    }

    #[test]
    fn copying_a_folder_clones_its_whole_subtree_with_new_ids() {
        let (_d, _p, mut mgr) = setup();
        let parent = mgr.create_folder(None, "REGION_1", "desc").unwrap();
        let sub = mgr.create_folder(Some(&parent.id), "SITE_A", "").unwrap();
        let mut s = ssh("sess_site_a", "SERVER_A", "192.168.1.20");
        s.parent_id = Some(sub.id.clone());
        mgr.create_session(s).unwrap();

        mgr.copy_item(ItemRef::Folder(parent.id.clone()));
        assert!(mgr.has_clipboard());
        mgr.paste_into(None).unwrap();
        assert!(mgr.has_clipboard(), "copy leaves the clipboard for another paste");

        let roots = mgr.child_folders(None);
        let copied = roots.iter().find(|f| f.name == "REGION_1 - Copy").unwrap();
        assert_eq!(copied.description, "desc");
        assert_ne!(copied.id, parent.id);
        let subs = mgr.child_folders(Some(&copied.id));
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].name, "SITE_A");
        assert_ne!(subs[0].id, sub.id);
        let sessions = mgr.child_sessions(Some(&subs[0].id));
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].name, "SERVER_A");
        assert_ne!(sessions[0].id, "sess_site_a");
        assert_eq!(mgr.child_sessions(Some(&sub.id)).len(), 1);
    }

    #[test]
    fn copying_a_session_pastes_a_renamed_clone_into_the_target() {
        let (_d, _p, mut mgr) = setup();
        let f = mgr.create_folder(None, "F", "").unwrap();
        mgr.create_session(ssh("s", "S", "h")).unwrap();
        mgr.copy_item(ItemRef::Session("s".into()));
        mgr.paste_into(Some(&f.id)).unwrap();
        let kids = mgr.child_sessions(Some(&f.id));
        assert_eq!(kids.len(), 1);
        assert_eq!(kids[0].name, "S - Copy");
        assert!(mgr.session("s").is_some());
    }

    #[test]
    fn cut_then_paste_moves_and_clears_the_clipboard() {
        let (_d, _p, mut mgr) = setup();
        let f1 = mgr.create_folder(None, "F1", "").unwrap();
        let f2 = mgr.create_folder(None, "F2", "").unwrap();
        mgr.cut_item(ItemRef::Folder(f2.id.clone()));
        mgr.paste_into(Some(&f1.id)).unwrap();
        assert!(!mgr.has_clipboard());
        assert_eq!(names(&mgr.child_folders(None), |f| &f.name), ["F1"]);
        assert_eq!(names(&mgr.child_folders(Some(&f1.id)), |f| &f.name), ["F2"]);

        mgr.create_session(ssh("s", "S", "h")).unwrap();
        mgr.cut_item(ItemRef::Session("s".into()));
        mgr.paste_into(Some(&f1.id)).unwrap();
        assert_eq!(mgr.session("s").unwrap().parent_id.as_deref(), Some(f1.id.as_str()));
        assert!(!mgr.has_clipboard());
    }

    #[test]
    fn a_folder_cannot_be_moved_into_its_own_descendant() {
        let (_d, _p, mut mgr) = setup();
        let f1 = mgr.create_folder(None, "F1", "").unwrap();
        let f2 = mgr.create_folder(Some(&f1.id), "F2", "").unwrap();
        mgr.cut_item(ItemRef::Folder(f1.id.clone()));
        assert!(matches!(mgr.paste_into(Some(&f2.id)), Err(SessionsError::InvalidMove(_))));
        assert!(mgr.has_clipboard(), "a rejected paste keeps the clipboard");
        assert!(matches!(
            mgr.move_folder(&f1.id, Some(&f2.id)),
            Err(SessionsError::InvalidMove(_))
        ));
        // Moving a folder onto itself is a silent no-op in Dart.
        assert!(mgr.move_folder(&f1.id, Some(&f1.id)).is_ok());
        assert_eq!(folder(&mgr, &f1.id).parent_id, None);
    }

    #[test]
    fn move_session_and_move_folder_change_the_parent() {
        let (_d, _p, mut mgr) = setup();
        let a = mgr.create_folder(None, "A", "").unwrap();
        let b = mgr.create_folder(None, "B", "").unwrap();
        mgr.create_session(ssh("s", "S", "h")).unwrap();
        mgr.move_session("s", Some(&a.id)).unwrap();
        assert_eq!(mgr.session("s").unwrap().parent_id.as_deref(), Some(a.id.as_str()));
        mgr.move_session("s", Some(&b.id)).unwrap();
        assert_eq!(mgr.session("s").unwrap().parent_id.as_deref(), Some(b.id.as_str()));
        mgr.move_session("s", None).unwrap();
        assert_eq!(mgr.session("s").unwrap().parent_id, None);

        let c = mgr.create_folder(Some(&b.id), "C", "").unwrap();
        mgr.move_folder(&a.id, Some(&b.id)).unwrap();
        assert_eq!(folder(&mgr, &a.id).parent_id.as_deref(), Some(b.id.as_str()));
        assert!(matches!(
            mgr.move_folder(&b.id, Some(&c.id)),
            Err(SessionsError::InvalidMove(_))
        ));
        mgr.move_folder(&a.id, None).unwrap();
        assert_eq!(folder(&mgr, &a.id).parent_id, None);
    }

    #[test]
    fn deleting_a_jump_session_resets_its_dependants_to_direct() {
        let (_d, _p, mut mgr) = setup();
        mgr.create_session(ssh("jump_node", "JUMP", "192.168.1.1")).unwrap();
        let mut dep = ssh("dep_node", "DEP", "10.0.0.5");
        dep.jump_host_mode = JumpHostMode::ExistingSession;
        dep.jump_session_id = Some("jump_node".into());
        mgr.create_session(dep).unwrap();
        assert_eq!(mgr.dependent_sessions("jump_node").len(), 1);
        mgr.delete_session("jump_node").unwrap();
        let dep = mgr.session("dep_node").unwrap();
        assert_eq!(dep.jump_host_mode, JumpHostMode::Direct);
        assert_eq!(dep.jump_session_id, None);
        assert!(mgr.session("jump_node").is_none());
    }

    #[test]
    fn deleting_a_folder_deletes_everything_inside_it() {
        let (_d, _p, mut mgr) = setup();
        let f = mgr.create_folder(None, "F", "").unwrap();
        let sub = mgr.create_folder(Some(&f.id), "SUB", "").unwrap();
        let keep = mgr.create_folder(None, "KEEP", "").unwrap();
        for (id, parent) in [("s1", &f.id), ("s2", &sub.id)] {
            let mut s = ssh(id, id, "h");
            s.parent_id = Some(parent.clone());
            mgr.create_session(s).unwrap();
        }
        let mut out = ssh("out", "OUT", "h");
        out.jump_host_mode = JumpHostMode::ExistingSession;
        out.jump_session_id = Some("s1".into());
        mgr.create_session(out).unwrap();

        mgr.delete_folder(&f.id).unwrap();
        assert!(mgr.session("s1").is_none() && mgr.session("s2").is_none());
        assert_eq!(mgr.folders().len(), 1);
        assert_eq!(mgr.folders()[0].id, keep.id);
        let out = mgr.session("out").unwrap();
        assert_eq!(out.jump_host_mode, JumpHostMode::Direct);
        assert_eq!(out.jump_session_id, None);
    }

    #[test]
    fn route_through_a_chain_uses_the_last_session_in_the_chain() {
        let (_d, _p, mut mgr) = setup();
        let mut c = ssh("c", "C", "203.0.113.5");
        c.port = 2222;
        c.username = "bastion-user".into();
        c.password = "bastion-pass".into();
        let mut b = ssh("b", "B", "10.0.0.2");
        b.jump_host_mode = JumpHostMode::ExistingSession;
        b.jump_session_id = Some("c".into());
        let mut a = ssh("a", "A", "10.0.0.1");
        a.jump_host_mode = JumpHostMode::ExistingSession;
        a.jump_session_id = Some("b".into());
        mgr.create_session(c).unwrap();
        mgr.create_session(b).unwrap();
        let a = mgr.create_session(a).unwrap();
        let r = mgr.resolve_route(&a).unwrap();
        assert_eq!(r.target.id, "a");
        assert_eq!(r.jump_host.as_deref(), Some("203.0.113.5"));
        assert_eq!(r.jump_port, 2222);
        assert_eq!(r.jump_username.as_deref(), Some("bastion-user"));
        assert_eq!(r.jump_password.as_deref(), Some("bastion-pass"));
        assert!(r.has_jump_host());
        assert!(r.jump_private_key.is_none());
    }

    #[test]
    fn route_carries_the_jump_sessions_private_key() {
        let (_d, _p, mut mgr) = setup();
        let mut j = ssh("j", "J", "jump.example");
        j.auth_method = AuthMethod::PrivateKey;
        j.private_key_path = Some("  C:/keys/id_ed25519 ".into());
        j.private_key_passphrase = Some("pp".into());
        let mut t = ssh("t", "T", "h");
        t.jump_host_mode = JumpHostMode::ExistingSession;
        t.jump_session_id = Some("j".into());
        mgr.create_session(j).unwrap();
        let t = mgr.create_session(t).unwrap();
        let key = mgr.resolve_route(&t).unwrap().jump_private_key.unwrap();
        assert_eq!(key.path, "C:/keys/id_ed25519");
        assert_eq!(key.passphrase.as_deref(), Some("pp"));

        let mut j2 = mgr.session("j").unwrap().clone();
        j2.auth_method = AuthMethod::Password;
        mgr.update_session(j2).unwrap();
        assert!(mgr.resolve_route(&t).unwrap().jump_private_key.is_none());
        let mut j3 = mgr.session("j").unwrap().clone();
        j3.auth_method = AuthMethod::PrivateKey;
        j3.private_key_path = Some("   ".into());
        mgr.update_session(j3).unwrap();
        assert!(mgr.resolve_route(&t).unwrap().jump_private_key.is_none());
    }

    #[test]
    fn route_with_a_custom_jump_host_uses_the_custom_fields() {
        let (_d, _p, mgr) = setup();
        let mut t = ssh("t", "T", "h");
        t.jump_host_mode = JumpHostMode::CustomJumpHost;
        t.custom_jump_host = Some("cj".into());
        t.custom_jump_port = 2200;
        t.custom_jump_fallback_host = Some("cjf".into());
        t.custom_jump_username = Some("cu".into());
        t.custom_jump_password = Some("cp".into());
        let r = mgr.resolve_route(&t).unwrap();
        assert_eq!(r.jump_host.as_deref(), Some("cj"));
        assert_eq!(r.jump_port, 2200);
        assert_eq!(r.jump_fallback_host.as_deref(), Some("cjf"));
        assert_eq!(r.jump_username.as_deref(), Some("cu"));
        assert_eq!(r.jump_password.as_deref(), Some("cp"));
        assert!(r.jump_private_key.is_none());
    }

    #[test]
    fn a_direct_or_local_session_has_no_jump_host() {
        let (_d, _p, mgr) = setup();
        let r = mgr.resolve_route(&ssh("t", "T", "h")).unwrap();
        assert!(!r.has_jump_host());
        assert_eq!(r.jump_port, 22);
        let mut l = ssh("l", "L", "");
        l.protocol = SessionProtocol::Local;
        l.jump_host_mode = JumpHostMode::ExistingSession;
        l.jump_session_id = Some("x".into());
        assert!(!mgr.resolve_route(&l).unwrap().has_jump_host());
    }

    #[test]
    fn a_circular_jump_chain_is_an_error() {
        let (_d, _p, mut mgr) = setup();
        let mut a = ssh("a", "A", "h");
        a.jump_host_mode = JumpHostMode::ExistingSession;
        a.jump_session_id = Some("b".into());
        let mut b = ssh("b", "B", "h");
        b.jump_host_mode = JumpHostMode::ExistingSession;
        b.jump_session_id = Some("a".into());
        let a = mgr.create_session(a).unwrap();
        mgr.create_session(b).unwrap();
        assert!(matches!(mgr.resolve_route(&a), Err(SessionsError::CircularJumpHost(_))));
    }

    #[test]
    fn a_missing_jump_session_resolves_to_a_direct_route() {
        let (_d, _p, mgr) = setup();
        let mut t = ssh("t", "T", "h");
        t.jump_host_mode = JumpHostMode::ExistingSession;
        t.jump_session_id = Some("gone".into());
        let r = mgr.resolve_route(&t).unwrap();
        assert!(!r.has_jump_host());
        assert!(r.jump_private_key.is_none());
    }

    #[test]
    fn import_with_merge_keeps_existing_ids_and_appends_new_ones() {
        let (dir, _p, mut mgr) = setup();
        mgr.create_session(ssh("s1", "Mine", "mine.host")).unwrap();

        let (_d2, _p2, mut other) = setup();
        other.create_session(ssh("s1", "Theirs", "theirs.host")).unwrap();
        other.create_session(ssh("s2", "New", "new.host")).unwrap();
        other.create_folder(None, "OF", "").unwrap();
        let export = dir.path().join("export.json");
        other.export_to_file(&export).unwrap();

        mgr.import_from_file(&export, true).unwrap();
        // Dart skips ids that already exist: the local copy wins.
        assert_eq!(mgr.session("s1").unwrap().name, "Mine");
        assert!(mgr.session("s2").is_some());
        assert!(mgr.session("sess_local_default").is_some());
        assert_eq!(mgr.folders().len(), 1);
    }

    #[test]
    fn import_without_merge_replaces_everything_and_saves() {
        let (dir, path, mut mgr) = setup();
        mgr.create_folder(None, "Old", "").unwrap();
        let (_d2, _p2, mut other) = setup();
        other.create_session(ssh("s2", "New", "h")).unwrap();
        let export = dir.path().join("export.json");
        other.export_to_file(&export).unwrap();
        mgr.import_from_file(&export, false).unwrap();
        assert!(mgr.folders().is_empty());
        assert_eq!(mgr.sessions().len(), 2);
        let again = SessionManager::load(path);
        assert!(again.session("s2").is_some());
        let bad = dir.path().join("bad.json");
        std::fs::write(&bad, "{nope").unwrap();
        assert!(mgr.import_from_file(&bad, false).is_err());
        assert_eq!(mgr.sessions().len(), 2);
    }

    #[test]
    fn search_matches_name_host_username_description_across_folders_ignoring_case() {
        let (_d, _p, mut mgr) = setup();
        let f = mgr.create_folder(None, "Alpha Folder", "").unwrap();
        let sub = mgr.create_folder(Some(&f.id), "deep", "").unwrap();
        let mut by_name = ssh("1", "Needle One", "h");
        by_name.parent_id = Some(sub.id.clone());
        let by_host = ssh("2", "x2", "NEEDLE.example");
        let mut by_user = ssh("3", "x3", "h");
        by_user.username = "needleuser".into();
        let mut by_desc = ssh("4", "x4", "h");
        by_desc.description = "has a Needle inside".into();
        let miss = ssh("5", "other", "h");
        for s in [by_name, by_host, by_user, by_desc, miss] {
            mgr.create_session(s).unwrap();
        }
        let (folders, sessions) = mgr.search("NeEdLe");
        assert!(folders.is_empty());
        let mut ids: Vec<_> = sessions.iter().map(|s| s.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["1", "2", "3", "4"]);
        let (folders, sessions) = mgr.search("folder");
        assert_eq!(names(&folders, |f| &f.name), ["Alpha Folder"]);
        assert!(sessions.is_empty());
        let (folders, sessions) = mgr.search("");
        assert!(folders.is_empty() && sessions.is_empty());
    }

    #[test]
    fn children_are_sorted_by_name() {
        let (_d, _p, mut mgr) = setup();
        for n in ["b", "C", "a"] {
            mgr.create_folder(None, n, "").unwrap();
        }
        for (i, n) in ["zed", "Alpha", "beta"].iter().enumerate() {
            mgr.create_session(ssh(&format!("x{i}"), n, "h")).unwrap();
        }
        assert_eq!(names(&mgr.child_folders(None), |f| &f.name), ["a", "b", "C"]);
        let got = names(&mgr.child_sessions(None), |s| &s.name);
        assert_eq!(got, ["Alpha", "beta", "LOCAL", "zed"]);
    }

    #[test]
    fn export_is_refused_while_read_only_and_over_the_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        let bytes: &[u8] = b"{\"version\":1,\"sessions\":[{\"id\":\"s1\",\"na";
        std::fs::write(&path, bytes).unwrap();
        let broken = SessionManager::load(path.clone());
        assert!(matches!(broken.export_to_file(&path), Err(SessionsError::ReadOnly)));
        assert!(matches!(
            broken.export_to_file(&dir.path().join("out.json")),
            Err(SessionsError::ReadOnly)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        let (d2, p2, mgr) = setup();
        let before = std::fs::read(&p2).unwrap();
        assert!(matches!(mgr.export_to_file(&p2), Err(SessionsError::InvalidMove(_))));
        let alias = d2.path().join(".").join("sessions.json");
        assert!(matches!(mgr.export_to_file(&alias), Err(SessionsError::InvalidMove(_))));
        assert_eq!(std::fs::read(&p2).unwrap(), before);
        mgr.export_to_file(&d2.path().join("ok.json")).unwrap();
    }

    #[test]
    fn copying_a_folder_into_itself_terminates_with_one_nested_copy() {
        let (_d, _p, mut mgr) = setup();
        let f = mgr.create_folder(None, "F", "").unwrap();
        let mut s = ssh("s", "S", "h");
        s.parent_id = Some(f.id.clone());
        mgr.create_session(s).unwrap();
        let (folders0, sessions0) = (mgr.folders().len(), mgr.sessions().len());
        mgr.copy_item(ItemRef::Folder(f.id.clone()));
        mgr.paste_into(Some(&f.id)).unwrap();
        assert_eq!(mgr.folders().len(), folders0 + 1);
        assert_eq!(mgr.sessions().len(), sessions0 + 1);
        let inner = mgr.child_folders(Some(&f.id));
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].name, "F - Copy");
        assert_eq!(mgr.child_sessions(Some(&inner[0].id)).len(), 1);
        assert!(mgr.child_folders(Some(&inner[0].id)).is_empty());
    }

    #[test]
    fn copying_a_folder_into_a_descendant_terminates() {
        let (_d, _p, mut mgr) = setup();
        let a = mgr.create_folder(None, "A", "").unwrap();
        let b = mgr.create_folder(Some(&a.id), "B", "").unwrap();
        let folders0 = mgr.folders().len();
        mgr.copy_item(ItemRef::Folder(a.id.clone()));
        mgr.paste_into(Some(&b.id)).unwrap();
        // The copy holds A's original subtree (A, B) once: two new folders.
        assert_eq!(mgr.folders().len(), folders0 + 2);
        let under_b = mgr.child_folders(Some(&b.id));
        assert_eq!(under_b.len(), 1);
        assert_eq!(under_b[0].name, "A - Copy");
        let copied_b = mgr.child_folders(Some(&under_b[0].id));
        assert_eq!(copied_b.len(), 1);
        assert_eq!(copied_b[0].name, "B");
        assert!(mgr.child_folders(Some(&copied_b[0].id)).is_empty());
    }

    #[test]
    fn a_failed_save_leaves_memory_and_clipboard_unchanged() {
        let (_d, path, mut mgr) = setup();
        let f = mgr.create_folder(None, "F", "").unwrap();
        mgr.create_session(ssh("s", "S", "h")).unwrap();
        mgr.cut_item(ItemRef::Session("s".into()));
        // Make every save fail: the target path becomes a non-empty directory.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("blocker"), "x").unwrap();
        let folders = mgr.folders().to_vec();
        let sessions = mgr.sessions().to_vec();

        assert!(mgr.paste_into(Some(&f.id)).is_err());
        assert!(mgr.has_clipboard());
        assert_eq!(mgr.folders(), folders.as_slice());
        assert_eq!(mgr.sessions(), sessions.as_slice());
        assert!(mgr.create_folder(None, "G", "").is_err());
        assert!(mgr.create_session(ssh("t", "T", "h")).is_err());
        assert!(mgr.delete_session("s").is_err());
        assert!(mgr.delete_folder(&f.id).is_err());
        assert!(mgr.move_session("s", Some(&f.id)).is_err());
        assert!(mgr.duplicate_session("s").is_err());
        assert_eq!(mgr.folders(), folders.as_slice());
        assert_eq!(mgr.sessions(), sessions.as_slice());
        assert!(mgr.has_clipboard());
    }

    #[test]
    fn creating_in_the_same_microsecond_never_reuses_an_id() {
        let (_d, _p, mut mgr) = setup();
        let ids: std::collections::HashSet<_> =
            (0..50).map(|_| mgr.create_folder(None, "F", "").unwrap().id).collect();
        assert_eq!(ids.len(), 50);
    }

    #[test]
    fn updating_stamps_modified_at_and_ignores_unknown_ids() {
        let (_d, _p, mut mgr) = setup();
        let mut s = ssh("s", "S", "h");
        let old = chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
        s.modified_at = old;
        mgr.create_session(s.clone()).unwrap();
        s.name = "S2".into();
        mgr.update_session(s).unwrap();
        let got = mgr.session("s").unwrap();
        assert_eq!(got.name, "S2");
        assert!(got.modified_at > old);
        mgr.update_session(ssh("ghost", "G", "h")).unwrap();
        assert!(mgr.session("ghost").is_none());
    }

    // Dart `session_manager_service_test.dart`: deleteSessions, changeCredentials.

    fn year_2020() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()
    }

    fn login(id: &str, parent: Option<&str>, username: &str, password: &str) -> SessionProfile {
        let mut p = SessionProfile::new(id.into(), id.into(), year_2020());
        p.parent_id = parent.map(str::to_owned);
        p.host = "10.0.0.1".into();
        p.username = username.into();
        p.password = password.into();
        p
    }

    fn jumping(id: &str, via: &str) -> SessionProfile {
        let mut p = login(id, None, "", "");
        p.jump_host_mode = JumpHostMode::ExistingSession;
        p.jump_session_id = Some(via.into());
        p
    }

    fn ids<'a>(sessions: impl IntoIterator<Item = &'a SessionProfile>) -> Vec<&'a str> {
        let mut ids: Vec<&str> = sessions.into_iter().map(|s| s.id.as_str()).collect();
        ids.sort_unstable();
        ids
    }

    fn of<'a>(mgr: &'a SessionManager, id: &str) -> &'a SessionProfile {
        mgr.session(id).unwrap()
    }

    /// `a`, `b`, and `c` and `d` behind `a`.
    fn four() -> (TempDir, std::path::PathBuf, SessionManager) {
        let (dir, path, mut mgr) = setup();
        for p in [login("a", None, "", ""), login("b", None, "", ""), jumping("c", "a"), jumping("d", "a")] {
            mgr.create_session(p).unwrap();
        }
        (dir, path, mgr)
    }

    fn gone(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn deleting_several_removes_all_of_them_and_persists() {
        let (_d, path, mut mgr) = four();
        mgr.delete_sessions(&gone(&["a", "b"])).unwrap();
        assert_eq!(ids(mgr.sessions()), ["c", "d", "sess_local_default"]);
        assert_eq!(ids(SessionManager::load(path).sessions()), ["c", "d", "sess_local_default"]);
    }

    #[test]
    fn deleting_several_resets_only_dependants_of_what_is_gone() {
        let (_d, path, mut mgr) = four();
        mgr.create_session(jumping("e", "b")).unwrap();
        mgr.delete_sessions(&gone(&["a", "d"])).unwrap();
        let reloaded = SessionManager::load(path);
        let c = of(&reloaded, "c");
        assert_eq!((c.jump_host_mode, c.jump_session_id.as_deref()), (JumpHostMode::Direct, None));
        let e = of(&reloaded, "e");
        assert_eq!((e.jump_host_mode, e.jump_session_id.as_deref()), (JumpHostMode::ExistingSession, Some("b")));
        assert_eq!(e.modified_at, year_2020());
    }

    #[test]
    fn deleting_unknown_ids_changes_nothing() {
        let (_d, path, mut mgr) = four();
        let before = std::fs::read(&path).unwrap();
        mgr.delete_sessions(&gone(&["missing"])).unwrap();
        assert_eq!(mgr.sessions().len(), 5);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    /// F holds a1, a2 (key), r1 (own jump login), n1 (no user) and a local
    /// l1; Sub below F holds s1; Other holds o1.
    fn team() -> (TempDir, std::path::PathBuf, SessionManager, String) {
        let (dir, path, mut mgr) = setup();
        let f = mgr.create_folder(None, "F", "").unwrap().id;
        let sub = mgr.create_folder(Some(&f), "Sub", "").unwrap().id;
        let other = mgr.create_folder(None, "Other", "").unwrap().id;
        let mut a2 = login("a2", Some(&f), "admin", "");
        a2.auth_method = AuthMethod::PrivateKey;
        let mut r1 = login("r1", Some(&f), "root", "old");
        r1.jump_host_mode = JumpHostMode::CustomJumpHost;
        r1.custom_jump_username = Some("jump".into());
        r1.custom_jump_password = Some("jumppw".into());
        let mut l1 = login("l1", Some(&f), "", "");
        l1.protocol = SessionProtocol::Local;
        for p in [
            login("a1", Some(&f), "admin", "old"),
            a2,
            r1,
            login("n1", Some(&f), "", "old"),
            l1,
            login("s1", Some(&sub), "admin", "old"),
            login("o1", Some(&other), "admin", "old"),
        ] {
            mgr.create_session(p).unwrap();
        }
        (dir, path, mgr, f)
    }

    fn change<'a>(folder_id: &'a str, new_username: &'a str, new_password: &'a str) -> CredentialChange<'a> {
        CredentialChange { folder_id, include_subfolders: false, only_username: None, new_username, new_password }
    }

    #[test]
    fn sessions_in_folder_lists_the_ssh_sessions_of_the_folder() {
        let (_d, _p, mgr, f) = team();
        assert_eq!(ids(mgr.sessions_in_folder(&f, false)), ["a1", "a2", "n1", "r1"]);
        assert_eq!(ids(mgr.sessions_in_folder(&f, true)), ["a1", "a2", "n1", "r1", "s1"]);
    }

    #[test]
    fn changing_only_the_password_leaves_key_auth_sessions_alone() {
        let (_d, _p, mut mgr, f) = team();
        assert_eq!(mgr.change_credentials(&change(&f, "", "new")).unwrap(), 3);
        for (id, password) in [("a1", "new"), ("r1", "new"), ("n1", "new"), ("a2", ""), ("s1", "old"), ("o1", "old"), ("l1", "")] {
            assert_eq!(of(&mgr, id).password, password, "{id}");
        }
        assert_eq!(of(&mgr, "a2").modified_at, year_2020());
        assert_eq!(of(&mgr, "l1").modified_at, year_2020());
    }

    #[test]
    fn a_change_can_be_limited_to_one_current_username() {
        let (_d, _p, mut mgr, f) = team();
        let only = CredentialChange { only_username: Some("admin"), ..change(&f, "ops", "new") };
        assert_eq!(mgr.change_credentials(&only).unwrap(), 2);
        assert_eq!((of(&mgr, "a1").username.as_str(), of(&mgr, "a1").password.as_str()), ("ops", "new"));
        assert_eq!((of(&mgr, "a2").username.as_str(), of(&mgr, "a2").password.as_str()), ("ops", ""));
        assert_eq!((of(&mgr, "r1").username.as_str(), of(&mgr, "r1").password.as_str()), ("root", "old"));
    }

    #[test]
    fn the_empty_username_filter_matches_only_sessions_without_a_user() {
        let (_d, _p, mut mgr, f) = team();
        let only = CredentialChange { only_username: Some(""), ..change(&f, "ops", "") };
        assert_eq!(mgr.change_credentials(&only).unwrap(), 1);
        assert_eq!(of(&mgr, "n1").username, "ops");
        assert_eq!(of(&mgr, "a1").username, "admin");
        assert_eq!(of(&mgr, "r1").username, "root");
    }

    #[test]
    fn a_change_includes_subfolders_when_asked() {
        let (_d, _p, mut mgr, f) = team();
        let all = CredentialChange { include_subfolders: true, ..change(&f, "", "new") };
        assert_eq!(mgr.change_credentials(&all).unwrap(), 4);
        assert_eq!(of(&mgr, "s1").password, "new");
        assert_eq!(of(&mgr, "o1").password, "old");
    }

    #[test]
    fn a_change_that_changes_nothing_updates_no_modified_at() {
        let (_d, path, mut mgr, f) = team();
        let before = std::fs::read(&path).unwrap();
        assert_eq!(mgr.change_credentials(&change(&f, "   ", "")).unwrap(), 0);
        let same = CredentialChange { only_username: Some("admin"), ..change(&f, "admin", "old") };
        assert_eq!(mgr.change_credentials(&same).unwrap(), 0);
        assert_eq!(mgr.change_credentials(&change("missing", "", "x")).unwrap(), 0);
        assert_eq!(of(&mgr, "a1").modified_at, year_2020());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_change_trims_the_username_and_keeps_the_password_verbatim() {
        let (_d, path, mut mgr, f) = team();
        let only = CredentialChange { only_username: Some("root"), ..change(&f, "  ops ", " p w ") };
        mgr.change_credentials(&only).unwrap();
        let reloaded = SessionManager::load(path);
        assert_eq!((of(&reloaded, "r1").username.as_str(), of(&reloaded, "r1").password.as_str()), ("ops", " p w "));
        assert!(of(&reloaded, "r1").modified_at > year_2020());
    }

    #[test]
    fn jump_logins_are_never_changed() {
        let (_d, _p, mut mgr, f) = team();
        mgr.change_credentials(&change(&f, "ops", "new")).unwrap();
        let r1 = of(&mgr, "r1");
        assert_eq!(r1.username, "ops");
        assert_eq!(r1.custom_jump_username.as_deref(), Some("jump"));
        assert_eq!(r1.custom_jump_password.as_deref(), Some("jumppw"));
    }

    #[test]
    fn the_summary_matches_what_a_change_does() {
        let (_d, _p, mgr, f) = team();
        let summary = mgr.summarize_credential_change(&change(&f, "ops", "new"));
        assert_eq!(summary, CredentialChangeSummary { sessions: 4, usernames: 4, passwords: 3 });
        assert_eq!((of(&mgr, "a1").username.as_str(), of(&mgr, "a1").password.as_str()), ("admin", "old"));
    }

    #[test]
    fn listing_a_folder_cycle_terminates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessions.json");
        std::fs::write(
            &path,
            r#"{"version":1,"folders":[{"id":"x","parentId":"y","name":"X"},{"id":"y","parentId":"x","name":"Y"}],
                "sessions":[{"id":"c1","parentId":"x","name":"c1","protocol":"ssh","host":"h"}]}"#,
        )
        .unwrap();
        assert_eq!(SessionManager::load(path).sessions_in_folder("x", true).len(), 1);
    }
}
