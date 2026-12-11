//! Where the session tree is kept: the single `sessions.json` of older
//! versions, or a folder with one `.nxsh` file per session, and the move
//! from the first to the second. Port of the storage half of Dart
//! `SessionManagerService` (`openStorage`, `_apply`, `saveSessions`,
//! `_saveToFolder`, `reload`, `storageWarning`, `migrateToFolder`).
//!
//! The manager keeps the lists; every function here that reads or saves
//! takes them, so the manager's operations never need to know which kind of
//! storage is in use.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::manager::local_session;
use super::model::{parse_sessions, render_sessions, SessionFolder, SessionProfile, SessionsFile};
use super::nxsh::{session_signature, NxshLoad, NxshStore, NXSH_EXTENSION};
use super::vault::{decrypt, PREFIX};
use super::SessionsError;
use crate::fsio::write_atomic;

/// Dart's reason when the old file is gone because another window moved it.
const MOVED_ELSEWHERE: &str = "another window moved the sessions to files. Restart NexusFX.";

const SECRET_FIELDS: [&str; 3] = ["password", "privateKeyPassphrase", "customJumpPassword"];

enum Kind {
    /// One `sessions.json`; memory goes back to `saved` when a write fails.
    File { saved: SessionsFile },
    Folder(Box<NxshStore>),
}

pub(super) struct Storage {
    kind: Kind,
    /// The `sessions.json` in use, or (in folder mode) the old one.
    file: PathBuf,
    /// The sessions folder; empty for a manager loaded from a file alone.
    folder: PathBuf,
    /// Whether `file` is the old file of `open_storage`, which another
    /// window may move away.
    legacy: bool,
    pending_migration: Option<usize>,
    load_error: Option<String>,
    load_warning: Option<String>,
    /// Names whose file changed outside the app, in the order reported.
    skipped: Vec<String>,
    failed: Vec<String>,
    warning_seen: bool,
}

/// A storage and the lists it read.
pub(super) struct Opened {
    pub storage: Storage,
    pub folders: Vec<SessionFolder>,
    pub sessions: Vec<SessionProfile>,
}

pub(super) fn snapshot(folders: &[SessionFolder], sessions: &[SessionProfile]) -> SessionsFile {
    SessionsFile { version: 1, folders: folders.to_vec(), sessions: sessions.to_vec() }
}

/// `<path><suffix>`, such as `sessions.json.migrating`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// The marker present while a move is under way.
fn marker_path(legacy: &Path) -> PathBuf {
    beside(legacy, ".migrating")
}

/// Whether the marker beside `legacy` means a move was interrupted. The
/// marker holds the folder (as Dart) and, on a second line, the name the old
/// file is renamed to (a Rust addition). A marker counts only while the old
/// file exists and the named file does not: otherwise its move finished, and
/// taking it for an interrupted one would let the old file overwrite newer
/// files. A marker without a second line (Dart's) counts while the old file
/// exists.
fn interrupted_move(legacy: &Path) -> bool {
    let marker = marker_path(legacy);
    if !marker.exists() || !legacy.is_file() {
        return false;
    }
    let kept = fs::read_to_string(&marker).ok().and_then(|text| {
        let name = text.lines().nth(1)?.trim();
        Path::new(name).file_name().map(|n| legacy.with_file_name(n))
    });
    !kept.is_some_and(|kept| kept.exists())
}

/// The first free name of `.migrated`, `.migrated.2`, ... for the old file.
fn kept_name(legacy: &Path) -> PathBuf {
    let mut kept = beside(legacy, ".migrated");
    let mut n = 2;
    while kept.exists() {
        kept = beside(legacy, &format!(".migrated.{n}"));
        n += 1;
    }
    kept
}

/// Dart `_wasMigrated`.
fn was_migrated(legacy: &Path) -> bool {
    beside(legacy, ".migrated").exists()
}

/// Adds what is not there yet, keeping the order (Dart's insertion-ordered sets).
fn add_new(list: &mut Vec<String>, items: Vec<String>) {
    for item in items {
        if !list.contains(&item) {
            list.push(item);
        }
    }
}

/// Dart `_applyRenames`: names the store had to change.
fn apply_renames(renamed: &BTreeMap<String, String>, folders: &mut [SessionFolder], sessions: &mut [SessionProfile]) {
    for f in folders {
        if let Some(name) = renamed.get(&f.id) {
            f.name = name.clone();
        }
    }
    for s in sessions {
        if let Some(name) = renamed.get(&s.id) {
            s.name = name.clone();
        }
    }
}

impl Storage {
    fn new(kind: Kind, file: PathBuf, folder: PathBuf, legacy: bool) -> Storage {
        Storage {
            kind,
            file,
            folder,
            legacy,
            pending_migration: None,
            load_error: None,
            load_warning: None,
            skipped: Vec::new(),
            failed: Vec::new(),
            warning_seen: false,
        }
    }

    /// The single file `path`. A missing file, or one without sessions, gets
    /// the LOCAL session, saved when `write_seed`. A file that cannot be
    /// read or parsed is left untouched and the storage turns read-only.
    pub(super) fn open_file(path: PathBuf, write_seed: bool) -> Opened {
        Self::read_file(path, PathBuf::new(), false, write_seed)
    }

    fn read_file(file: PathBuf, folder: PathBuf, legacy: bool, write_seed: bool) -> Opened {
        let empty = SessionsFile { version: 1, folders: Vec::new(), sessions: Vec::new() };
        let mut storage = Storage::new(Kind::File { saved: empty }, file, folder, legacy);
        let mut folders = Vec::new();
        let mut sessions = Vec::new();
        match fs::read_to_string(&storage.file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                sessions.push(local_session());
                storage.seed(write_seed, &mut folders, &mut sessions);
            }
            Err(e) => storage.load_error = Some(e.to_string()),
            Ok(text) => match parse_sessions(&text) {
                Err(e) => storage.load_error = Some(e.to_string()),
                Ok(file) => {
                    storage.kind = Kind::File { saved: file.clone() };
                    folders = file.folders;
                    sessions = file.sessions;
                    if sessions.is_empty() {
                        sessions.push(local_session());
                        storage.seed(write_seed, &mut folders, &mut sessions);
                    }
                }
            },
        }
        Opened { storage, folders, sessions }
    }

    /// Only for the file kind: a failed seed save leaves the file as it
    /// was, so stay read-only.
    fn seed(&mut self, write: bool, folders: &mut Vec<SessionFolder>, sessions: &mut Vec<SessionProfile>) {
        if write {
            if let Err(e) = self.save(folders, sessions) {
                self.load_error = Some(e.to_string());
            }
        } else if let Kind::File { saved } = &mut self.kind {
            *saved = snapshot(folders, sessions);
        }
    }

    /// Dart `openStorage`: the folder is used when it holds sessions, has
    /// unreadable session files or cannot be read; otherwise, or while a
    /// move was interrupted, an existing `legacy_file` stays in use and its
    /// sessions wait to be moved. With neither, the LOCAL session is seeded
    /// into the folder unless the old file was already moved.
    pub(super) fn open(folder: PathBuf, legacy_file: PathBuf, write_seed: bool) -> Opened {
        let mut store = NxshStore::new(folder.clone());
        let load = store.load();
        let in_use = load.error.is_some()
            || !load.sessions.is_empty()
            || load.unreadable.iter().any(|p| p.to_lowercase().ends_with(NXSH_EXTENSION));

        let interrupted = interrupted_move(&legacy_file);
        if !interrupted {
            // A stale marker: its move finished or there is nothing to move.
            // What is used next never depends on this working.
            let _ = fs::remove_file(marker_path(&legacy_file));
        }
        if (!in_use || interrupted) && legacy_file.is_file() {
            let mut opened = Self::read_file(legacy_file, folder, true, write_seed);
            let storage = &mut opened.storage;
            if storage.load_error.is_some() {
                // Saving or moving would drop what was not read: leave it as it is.
                storage.load_warning =
                    Some(format!("{} could not be read completely. Nothing will be saved.", storage.file.display()));
            } else {
                storage.pending_migration = Some(opened.sessions.len());
            }
            return opened;
        }

        let mut storage = Storage::new(Kind::Folder(Box::new(store)), legacy_file, folder, true);
        let mut folders = Vec::new();
        let mut sessions = Vec::new();
        storage.apply(load, &mut folders, &mut sessions);
        if !in_use && !was_migrated(&storage.file) {
            sessions.push(local_session());
            if write_seed {
                // A problem is in the warning, as for any save.
                let _ = storage.save(&mut folders, &mut sessions);
            }
        }
        Opened { storage, folders, sessions }
    }

    /// Dart `_apply`: the lists become what was read.
    fn apply(&mut self, load: NxshLoad, folders: &mut Vec<SessionFolder>, sessions: &mut Vec<SessionProfile>) {
        *folders = load.folders;
        *sessions = load.sessions;
        self.load_warning = load.error.clone().or_else(|| match load.unreadable.len() {
            0 => None,
            1 => Some("1 file could not be read and is left as it is.".into()),
            n => Some(format!("{n} files could not be read and are left as they are.")),
        });
        self.load_error = load.error;
    }

    pub(super) fn uses_folder(&self) -> bool {
        matches!(self.kind, Kind::Folder(_))
    }

    pub(super) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(super) fn file(&self) -> &Path {
        &self.file
    }

    pub(super) fn pending_migration(&self) -> Option<usize> {
        self.pending_migration
    }

    pub(super) fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// Dart `storageWarning`.
    pub(super) fn warning(&self) -> Option<String> {
        let mut lines = Vec::new();
        if let Some(warning) = &self.load_warning {
            lines.push(warning.clone());
        }
        if !self.skipped.is_empty() {
            let names: Vec<String> = self.skipped.iter().map(|n| format!("\"{n}\"")).collect();
            lines.push(format!(
                "{} changed outside the app, so your change was not saved. Make it again.",
                names.join(", ")
            ));
        }
        if !self.failed.is_empty() {
            lines.push(format!("Could not save: {}", self.failed.join("; ")));
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    pub(super) fn mark_warning_seen(&mut self) {
        self.warning_seen = true;
    }

    /// Dart `reload`: reads the folder again. The save problems go once the
    /// warning has been seen.
    pub(super) fn reload(&mut self, folders: &mut Vec<SessionFolder>, sessions: &mut Vec<SessionProfile>) {
        let Kind::Folder(store) = &mut self.kind else {
            return;
        };
        let load = store.load();
        if self.warning_seen {
            self.skipped.clear();
            self.failed.clear();
        }
        self.apply(load, folders, sessions);
    }

    /// Notes save problems for the warning.
    fn note(&mut self, skipped: Vec<String>, failed: Vec<String>) {
        self.warning_seen = false;
        add_new(&mut self.skipped, skipped);
        add_new(&mut self.failed, failed);
    }

    fn storage_error(&self) -> SessionsError {
        SessionsError::Storage(self.warning().unwrap_or_default())
    }

    /// Writes the lists. In the file kind a failure puts memory back to
    /// what is on disk; in the folder kind a problem reloads the folder so
    /// memory shows what is really there.
    pub(super) fn save(
        &mut self,
        folders: &mut Vec<SessionFolder>,
        sessions: &mut Vec<SessionProfile>,
    ) -> Result<(), SessionsError> {
        match self.kind {
            Kind::File { .. } => self.save_to_file(folders, sessions),
            Kind::Folder(_) => self.save_to_folder(folders, sessions),
        }
    }

    fn save_to_file(
        &mut self,
        folders: &mut Vec<SessionFolder>,
        sessions: &mut Vec<SessionProfile>,
    ) -> Result<(), SessionsError> {
        let snap = snapshot(folders, sessions);
        // Writing would bring back the file another window just moved.
        let result = if self.legacy && !self.file.exists() && was_migrated(&self.file) {
            self.note(Vec::new(), vec![MOVED_ELSEWHERE.into()]);
            Err(self.storage_error())
        } else {
            write_atomic(&self.file, render_sessions(&snap).as_bytes()).map_err(SessionsError::from)
        };
        if let Kind::File { saved } = &mut self.kind {
            match &result {
                Ok(()) => *saved = snap,
                Err(_) => {
                    *folders = saved.folders.clone();
                    *sessions = saved.sessions.clone();
                }
            }
        }
        result
    }

    /// Dart `_saveToFolder`.
    fn save_to_folder(
        &mut self,
        folders: &mut Vec<SessionFolder>,
        sessions: &mut Vec<SessionProfile>,
    ) -> Result<(), SessionsError> {
        let Kind::Folder(store) = &mut self.kind else {
            return Ok(());
        };
        let report = store.save(folders, sessions);
        apply_renames(&report.renamed, folders, sessions);
        if report.skipped.is_empty() && report.failed.is_empty() {
            return Ok(());
        }
        // Show what is really on disk, unless the folder itself is gone.
        let load = store.load();
        self.note(report.skipped, report.failed);
        match load.error {
            None => self.apply(load, folders, sessions),
            // The lists stay; nothing is saved until a reload succeeds.
            Some(error) => {
                self.load_warning = Some(error.clone());
                self.load_error = Some(error);
            }
        }
        Err(self.storage_error())
    }

    /// Dart `migrateToFolder`: moves the sessions of the old file into the
    /// folder. On `Err` the old file is still in use and only what this call
    /// created is removed.
    pub(super) fn migrate(
        &mut self,
        folders: &mut Vec<SessionFolder>,
        sessions: &mut Vec<SessionProfile>,
    ) -> Result<(), String> {
        if self.uses_folder() || self.pending_migration.is_none() {
            return Err("There is nothing to move.".into());
        }
        // Present while a move is under way, so an interrupted one is offered again.
        let marker = marker_path(&self.file);
        let resuming = interrupted_move(&self.file);
        // First, so a folder that cannot be read is reported as that.
        if let Some(error) = NxshStore::new(self.folder.clone()).load().error {
            return Err(error);
        }
        if !resuming {
            match NxshStore::try_holds_sessions(&self.folder) {
                Ok(false) => {}
                Ok(true) => {
                    return Err(format!(
                        "{} already holds sessions. Use Import Sessions to add the old ones.",
                        self.folder.display()
                    ));
                }
                // A part of it cannot be listed. It is not taken for empty,
                // and not called full either.
                Err(_) => return Err(format!("{} could not be read completely.", self.folder.display())),
            }
        }
        // Not loaded, so nothing already in the folder is considered ours.
        let mut store = NxshStore::new(self.folder.clone());
        let kept = kept_name(&self.file);
        let moved = self
            .write_and_check(&mut store, &marker, &kept, resuming, folders, sessions)
            .and_then(|()| self.keep_legacy(&kept));
        if let Err(reason) = moved {
            // A file that could not be taken back would pass for the
            // sessions folder at the next start and hide the old file. The
            // marker then stays: that start works from the old file and
            // offers the move again, which takes the file for its own.
            let all_gone = store.remove_created();
            if !resuming && all_gone && marker.exists() {
                let _ = fs::remove_file(&marker);
            }
            return Err(reason);
        }
        // The old file is gone, so a marker left behind is never acted on;
        // undoing the move now would only lose it.
        let _ = fs::remove_file(&marker);

        let load = store.load();
        self.kind = Kind::Folder(Box::new(store));
        self.pending_migration = None;
        self.apply(load, folders, sessions);
        Ok(())
    }

    /// Writes the lists into the folder and checks what reads back.
    fn write_and_check(
        &self,
        store: &mut NxshStore,
        marker: &Path,
        kept: &Path,
        resuming: bool,
        folders: &[SessionFolder],
        sessions: &[SessionProfile],
    ) -> Result<(), String> {
        for (id, secrets) in undecryptable(&self.file)? {
            store.lock_secrets(&id, secrets);
        }
        if resuming {
            store.adopt_sessions(&sessions.iter().map(|s| s.id.clone()).collect::<BTreeSet<_>>());
        }
        // The folder (as Dart), then the name the old file will get, so a
        // marker left after that rename is known to be stale.
        let kept_name = kept.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = format!("{}\n{kept_name}", self.folder.display());
        write_atomic(marker, text.as_bytes()).map_err(|e| e.to_string())?;
        let report = store.save(folders, sessions);
        let check = NxshStore::new(self.folder.clone()).load();
        if let Some(failed) = report.failed.first() {
            return Err(failed.clone());
        }
        if let Some(skipped) = report.skipped.first() {
            return Err(format!("\"{skipped}\" changed while it was being written."));
        }
        match difference(&check, folders, sessions, &report.renamed) {
            Some(problem) => Err(problem),
            None => Ok(()),
        }
    }

    /// Renames the old file to `kept`, the name on the marker; a file that
    /// took that name meanwhile is never replaced.
    fn keep_legacy(&self, kept: &Path) -> Result<(), String> {
        if kept.exists() {
            return Err(format!("{} already exists.", kept.display()));
        }
        fs::rename(&self.file, kept).map_err(|e| e.to_string())
    }
}

/// Dart `_undecryptable`: stored secrets of the old file that cannot be
/// decrypted, by session id.
fn undecryptable(legacy: &Path) -> Result<BTreeMap<String, BTreeMap<String, String>>, String> {
    let text = fs::read_to_string(legacy).map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut result: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for item in data.get("sessions").and_then(Value::as_array).into_iter().flatten() {
        for field in SECRET_FIELDS {
            let Some(value) = item.get(field).and_then(Value::as_str) else {
                continue;
            };
            if !value.starts_with(PREFIX) || decrypt(value).is_ok() {
                continue;
            }
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                result.entry(id.to_owned()).or_default().insert(field.to_owned(), value.to_owned());
            }
        }
    }
    Ok(result)
}

/// Dart `_pathLabel`: the folder path of `parent_id` as names, using
/// `renamed` where given.
fn path_label(parent_id: Option<&str>, folders: &[SessionFolder], renamed: &BTreeMap<String, String>) -> String {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    let mut current = parent_id;
    while let Some(id) = current
        && seen.insert(id)
    {
        let Some(folder) = folders.iter().find(|f| f.id == id) else {
            break;
        };
        names.insert(0, renamed.get(&folder.id).unwrap_or(&folder.name).clone());
        current = folder.parent_id.as_deref();
    }
    names.join("/")
}

/// Dart `_difference`: how the files read back differ from the lists, if
/// they do.
fn difference(
    files: &NxshLoad,
    folders: &[SessionFolder],
    sessions: &[SessionProfile],
    renamed: &BTreeMap<String, String>,
) -> Option<String> {
    let none = BTreeMap::new();
    let line = |path: String, name: &str, s: &SessionProfile| format!("{path}|{name}|{}", session_signature(s));
    let expected: HashSet<String> = sessions
        .iter()
        .map(|s| {
            let name = renamed.get(&s.id).unwrap_or(&s.name);
            line(path_label(s.parent_id.as_deref(), folders, renamed), name, s)
        })
        .collect();
    let actual: HashSet<String> = files
        .sessions
        .iter()
        .map(|s| line(path_label(s.parent_id.as_deref(), &files.folders, &none), &s.name, s))
        .collect();
    let folder_paths: HashSet<String> =
        files.folders.iter().map(|f| path_label(Some(&f.id), &files.folders, &none)).collect();
    let complete = expected.is_subset(&actual)
        && folders.iter().all(|f| folder_paths.contains(&path_label(Some(&f.id), folders, renamed)));
    (!complete).then(|| "The files read back do not match the sessions.".to_string())
}
