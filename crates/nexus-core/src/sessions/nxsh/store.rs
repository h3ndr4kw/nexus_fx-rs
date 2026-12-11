//! A sessions folder on disk: directories are session folders, `.nxsh` files
//! are sessions. Port of `lib/services/nxsh/nxsh_store.dart`. The store
//! remembers what it read, so a save touches only what changed and never a
//! file someone else has changed since.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, NaiveDateTime};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};

use super::format::{
    decode_nxsh, encode_nxsh, file_name_problem, safe_file_name, session_signature, DecodedSession, NXSH_EXTENSION,
    NXSH_FOLDER_FILE,
};
use crate::fsio::write_atomic;
use crate::sessions::model::{SessionFolder, SessionProfile};

#[derive(Debug, Clone, Default)]
pub struct NxshLoad {
    pub folders: Vec<SessionFolder>,
    pub sessions: Vec<SessionProfile>,
    /// Files and directories that could not be read. They are left alone.
    pub unreadable: Vec<String>,
    /// Why the sessions folder itself could not be listed, if it could not.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NxshSaveReport {
    /// Names of sessions left alone because their file changed or
    /// disappeared since it was read.
    pub skipped: Vec<String>,
    /// "name: reason" for what could not be written or removed.
    pub failed: Vec<String>,
    /// Id to the name actually used, where the wanted one was invalid or taken.
    pub renamed: BTreeMap<String, String>,
}

impl NxshSaveReport {
    pub fn is_clean(&self) -> bool {
        self.skipped.is_empty() && self.failed.is_empty() && self.renamed.is_empty()
    }
}

/// What was read from one session file.
struct SessionEntry {
    /// Path below the root, with `/` separators.
    rel: String,
    text: String,
    signature: String,
    extra: Map<String, Value>,
    locked_secrets: BTreeMap<String, String>,
}

struct FolderEntry {
    rel: String,
    description: String,
    /// False when the directory's name (or one above it) is not valid
    /// Unicode, so `rel` holds a lossy copy that may name another directory.
    /// Saving never renames, writes into or removes such a folder.
    exact: bool,
}

/// A session file found while walking, before ids are settled.
struct Found {
    rel: String,
    text: String,
    decoded: DecodedSession,
}

impl Found {
    fn stem(&self) -> &str {
        let name = &self.rel[self.rel.rfind('/').map_or(0, |i| i + 1)..];
        &name[..name.len() - NXSH_EXTENSION.len()]
    }
}

/// What one walk collects besides the store's own state.
#[derive(Default)]
struct Walk {
    folders: Vec<SessionFolder>,
    unreadable: Vec<String>,
    found: Vec<Found>,
}

#[derive(PartialEq)]
enum Kind {
    Directory,
    File,
    Other,
}

/// One entry of a directory listing; links are not followed.
struct Listed {
    name: String,
    /// Whether `name` is the entry's real name, not a lossy copy.
    exact: bool,
    kind: Kind,
    modified: Option<SystemTime>,
}

pub struct NxshStore {
    root: PathBuf,
    sessions: HashMap<String, SessionEntry>,
    folders: HashMap<String, FolderEntry>,
    /// Folder ids by lower-cased path, so an id survives a reload.
    folder_ids: HashMap<String, String>,
    load_error: Option<String>,
    /// Ids given in memory to copies of a session, by the id they share on disk.
    copies: HashMap<String, Vec<String>>,
    /// Secrets for sessions not written yet; see [`NxshStore::lock_secrets`].
    pending_locks: HashMap<String, BTreeMap<String, String>>,
    /// Files and directories this instance made, for
    /// [`NxshStore::remove_created`].
    created_files: Vec<String>,
    created_dirs: Vec<String>,
}

const RENAMING_SUFFIX: &str = ".renaming";

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") }
}

/// Whether `name` ends with `suffix`, ignoring ASCII case.
fn ends_with_ignore_case(name: &str, suffix: &str) -> bool {
    name.len()
        .checked_sub(suffix.len())
        .and_then(|start| name.get(start..))
        .is_some_and(|end| end.eq_ignore_ascii_case(suffix))
}

fn is_session_file(name: &str) -> bool {
    ends_with_ignore_case(name, NXSH_EXTENSION)
}

/// The id of a session file that has none: `sess_` and the SHA-1 of its
/// lower-cased relative path.
fn path_id(rel: &str) -> String {
    let digest = Sha1::digest(rel.to_lowercase().as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("sess_{hex}")
}

/// The operating system's message for `e`, without Rust's `(os error N)`,
/// as Dart's `osError.message`.
pub(crate) fn reason(e: &io::Error) -> String {
    let text = e.to_string();
    match text.rfind(" (os error ") {
        Some(i) if text.ends_with(')') => text[..i].to_owned(),
        _ => text,
    }
}

fn local_time(time: SystemTime) -> NaiveDateTime {
    DateTime::<Local>::from(time).naive_local()
}

fn list(dir: &Path) -> io::Result<Vec<Listed>> {
    let mut listed = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let kind = if file_type.is_dir() {
            Kind::Directory
        } else if file_type.is_file() {
            Kind::File
        } else {
            Kind::Other
        };
        // A stat of the folder itself (Dart `entity.stat()`), not
        // `entry.metadata()`: on Windows the parent's listing can hold a
        // time from before the last change inside the folder.
        let modified = match kind {
            Kind::Directory => fs::symlink_metadata(entry.path()).and_then(|m| m.modified()).ok(),
            _ => None,
        };
        let (name, exact) = match entry.file_name().into_string() {
            Ok(name) => (name, true),
            Err(raw) => (raw.to_string_lossy().into_owned(), false),
        };
        listed.push(Listed { name, exact, kind, modified });
    }
    Ok(listed)
}

/// Gives a session file stranded by an interrupted case-only rename its name
/// back.
fn finish_renames(dir: &Path, entries: &mut [Listed]) {
    let suffix = format!("{NXSH_EXTENSION}{RENAMING_SUFFIX}");
    for entry in entries.iter_mut() {
        if entry.kind != Kind::File || !ends_with_ignore_case(&entry.name, &suffix) {
            continue;
        }
        let target = entry.name[..entry.name.len() - RENAMING_SUFFIX.len()].to_owned();
        if dir.join(&target).try_exists().is_ok_and(|exists| !exists)
            && fs::rename(dir.join(&entry.name), dir.join(&target)).is_ok()
        {
            entry.name = target;
        }
    }
}

fn holds_sessions_in(dir: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_file() && is_session_file(&entry.file_name().to_string_lossy()) {
            return Ok(true);
        }
        if file_type.is_dir() && holds_sessions_in(&entry.path())? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl NxshStore {
    pub fn new(root: PathBuf) -> NxshStore {
        NxshStore {
            root,
            sessions: HashMap::new(),
            folders: HashMap::new(),
            folder_ids: HashMap::new(),
            load_error: None,
            copies: HashMap::new(),
            pending_locks: HashMap::new(),
            created_files: Vec::new(),
            created_dirs: Vec::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn full(&self, rel: &str) -> PathBuf {
        self.root.join(rel.replace('/', MAIN_SEPARATOR_STR))
    }

    /// Whether any `.nxsh` file exists under `root`. A directory that cannot
    /// be listed counts as holding some: what cannot be seen is never taken
    /// for empty.
    pub fn holds_sessions(root: &Path) -> bool {
        Self::try_holds_sessions(root).unwrap_or(true)
    }

    /// As [`Self::holds_sessions`], with a directory that could not be
    /// listed told apart as the error.
    pub fn try_holds_sessions(root: &Path) -> io::Result<bool> {
        if root.is_dir() { holds_sessions_in(root) } else { Ok(false) }
    }

    pub fn load(&mut self) -> NxshLoad {
        self.sessions.clear();
        self.folders.clear();
        self.copies.clear();
        self.load_error = None;

        let root = self.root.display().to_string();
        match fs::metadata(&self.root) {
            Err(_) => {
                if self.reachable() {
                    return NxshLoad::default();
                }
                return self.failed(format!("{root} is not available. Is its drive connected?"));
            }
            Ok(meta) if !meta.is_dir() => return self.failed(format!("{root} is not a folder.")),
            Ok(_) => {}
        }

        let mut walk = Walk::default();
        self.walk("", None, true, &mut walk);
        if let Some(error) = &self.load_error {
            return NxshLoad { error: Some(error.clone()), ..NxshLoad::default() };
        }
        let Walk { folders, unreadable, found } = walk;

        // Among files sharing an id, the shortest name is taken to be the
        // original so jump host references do not move to a copy.
        let mut owners: Vec<usize> = (0..found.len()).collect();
        owners.sort_by(|&a, &b| {
            let (a, b) = (&found[a], &found[b]);
            let length = |f: &Found| f.stem().encode_utf16().count();
            length(a).cmp(&length(b)).then_with(|| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()))
        });
        let mut ids = vec![String::new(); found.len()];
        let mut taken = HashSet::new();
        for i in owners {
            let mut id = found[i].decoded.profile.id.clone();
            if !taken.insert(id.clone()) {
                let shared = id;
                id = path_id(&found[i].rel);
                taken.insert(id.clone());
                self.copies.entry(shared).or_default().push(id.clone());
            }
            ids[i] = id;
        }

        let mut sessions = Vec::with_capacity(found.len());
        for (file, id) in found.into_iter().zip(ids) {
            let DecodedSession { mut profile, extra, locked_secrets } = file.decoded;
            profile.id = id;
            let entry = SessionEntry {
                rel: file.rel,
                text: file.text,
                signature: session_signature(&profile),
                extra,
                locked_secrets,
            };
            self.sessions.insert(profile.id.clone(), entry);
            sessions.push(profile);
        }
        NxshLoad { folders, sessions, unreadable, error: None }
    }

    fn failed(&mut self, error: String) -> NxshLoad {
        self.load_error = Some(error.clone());
        NxshLoad { error: Some(error), ..NxshLoad::default() }
    }

    /// `exact`: whether `rel` is the directory's real path, not a lossy copy.
    fn walk(&mut self, rel: &str, folder_id: Option<&str>, exact: bool, walk: &mut Walk) {
        let dir = if rel.is_empty() { self.root.clone() } else { self.full(rel) };
        let mut entries = match list(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                if rel.is_empty() {
                    self.load_error = Some(format!("{} cannot be read: {}", self.root.display(), reason(&e)));
                } else {
                    walk.unreadable.push(dir.display().to_string());
                }
                return;
            }
        };
        finish_renames(&dir, &mut entries);
        entries.sort_by_cached_key(|e| e.name.to_lowercase());
        for entry in entries {
            let child_rel = join(rel, &entry.name);
            let child_exact = exact && entry.exact;
            match entry.kind {
                Kind::Directory => {
                    let key = child_rel.to_lowercase();
                    let id = match self.folder_ids.get(&key) {
                        Some(id) => id.clone(),
                        None => {
                            let id = self.new_folder_id(&child_rel);
                            self.folder_ids.insert(key, id.clone());
                            id
                        }
                    };
                    let description = self.read_description(&child_rel);
                    self.folders.insert(
                        id.clone(),
                        FolderEntry { rel: child_rel.clone(), description: description.clone(), exact: child_exact },
                    );
                    walk.folders.push(SessionFolder {
                        id: id.clone(),
                        parent_id: folder_id.map(str::to_owned),
                        name: entry.name,
                        description,
                        modified_at: local_time(entry.modified.unwrap_or(UNIX_EPOCH)),
                    });
                    self.walk(&child_rel, Some(&id), child_exact, walk);
                }
                Kind::File if is_session_file(&entry.name) => {
                    let path = self.full(&child_rel);
                    // A lossy path may name another file: never read it as this one.
                    if !child_exact {
                        walk.unreadable.push(path.display().to_string());
                        continue;
                    }
                    let stem = &entry.name[..entry.name.len() - NXSH_EXTENSION.len()];
                    let read = fs::read_to_string(&path).ok().and_then(|text| {
                        decode_nxsh(&text, stem, folder_id, &path_id(&child_rel))
                            .ok()
                            .map(|decoded| Found { rel: child_rel, text, decoded })
                    });
                    match read {
                        Some(found) => walk.found.push(found),
                        None => walk.unreadable.push(path.display().to_string()),
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether some part of the path to the root exists.
    fn reachable(&self) -> bool {
        std::path::absolute(&self.root).is_ok_and(|dir| dir.ancestors().take(64).any(Path::is_dir))
    }

    fn new_folder_id(&self, rel: &str) -> String {
        let mut id = format!("folder:{rel}");
        let mut n = 2;
        while self.folder_ids.values().any(|v| *v == id) {
            id = format!("folder:{rel}~{n}");
            n += 1;
        }
        id
    }

    fn read_description(&self, folder_rel: &str) -> String {
        let Ok(text) = fs::read_to_string(self.full(&join(folder_rel, NXSH_FOLDER_FILE))) else {
            return String::new();
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map.get("description").and_then(Value::as_str).unwrap_or("").to_owned(),
            _ => String::new(),
        }
    }

    /// Treats the files already holding any of `ids` as this store's own, so
    /// saving those sessions updates them instead of writing second copies.
    pub fn adopt_sessions(&mut self, ids: &BTreeSet<String>) {
        let mut existing = NxshStore::new(self.root.clone());
        existing.load();
        for (id, entry) in existing.sessions {
            if ids.contains(&id) {
                self.sessions.insert(id, entry);
            }
        }
    }

    /// Removes what this instance created, and nothing that was there
    /// before. `false` when a file it made is still there (another program
    /// has it open, for one): the folder then still holds something of this
    /// store's, and the caller must not treat it as untouched.
    #[must_use]
    pub fn remove_created(&mut self) -> bool {
        let mut all_gone = true;
        for rel in std::mem::take(&mut self.created_files) {
            let path = self.full(&rel);
            if path.is_file() {
                let _ = fs::remove_file(&path);
                all_gone &= !path.exists();
            }
        }
        // Newest first, so a directory goes after those made inside it;
        // `remove_dir` leaves a directory that is not empty.
        for rel in std::mem::take(&mut self.created_dirs).into_iter().rev() {
            let _ = fs::remove_dir(self.full(&rel));
        }
        all_gone
    }

    /// Stored values to write for a new session whose secrets could not be
    /// decrypted, so moving it does not lose them.
    pub fn lock_secrets(&mut self, session_id: &str, secrets: BTreeMap<String, String>) {
        if !secrets.is_empty() {
            self.pending_locks.insert(session_id.to_owned(), secrets);
        }
    }

    /// Makes the disk match `folders` and `sessions`, relative to what was
    /// last loaded or saved.
    pub fn save(&mut self, folders: &[SessionFolder], sessions: &[SessionProfile]) -> NxshSaveReport {
        let mut report = NxshSaveReport::default();
        if let Some(error) = &self.load_error {
            report.failed.push(error.clone());
            return report;
        }
        if let Err(e) = fs::create_dir_all(&self.root) {
            report.failed.push(format!("{}: {}", self.root.display(), reason(&e)));
            return report;
        }
        // Removals first, so their names are free for what follows.
        self.remove_sessions(&sessions.iter().map(|s| s.id.as_str()).collect(), &mut report);
        self.save_folders(folders, &mut report);
        self.save_sessions(sessions, &mut report);
        self.remove_folders(&folders.iter().map(|f| f.id.as_str()).collect(), &mut report);
        report
    }

    /// A usable, unused name for `wanted` in `parent_rel`. `own_rel` is the
    /// item being renamed, whose own name does not count as taken. Only a
    /// name the file system reports as missing is free.
    fn free_name(&self, parent_rel: &str, wanted: &str, extension: &str, own_rel: Option<&str>) -> io::Result<String> {
        let base = safe_file_name(wanted);
        let mut n = 1;
        loop {
            let name = if n == 1 { base.clone() } else { format!("{base} ({n})") };
            let file_name = format!("{name}{extension}");
            let rel = join(parent_rel, &file_name);
            if let Some(own) = own_rel
                && own.to_lowercase() == rel.to_lowercase()
            {
                // Its own name in other letter case, unless a case-sensitive
                // directory holds a separate entry of exactly that name
                // (unlike Dart, which would replace that file).
                if own == rel || !exact_entry_exists(&self.full(parent_rel), &file_name)? {
                    return Ok(name);
                }
                n += 1;
                continue;
            }
            match fs::symlink_metadata(self.full(&rel)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(name),
                Err(e) => return Err(e),
                Ok(_) => n += 1,
            }
        }
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let rename = |a: &str, b: &str| fs::rename(self.full(a), self.full(b));
        // A change of letter case only: Windows sees the target as the
        // source, so go through another name.
        if from.to_lowercase() == to.to_lowercase() {
            let via = format!("{from}{RENAMING_SUFFIX}");
            // A file stranded there by an earlier rename is not replaced
            // (unlike Dart): the rename fails and is reported.
            match fs::symlink_metadata(self.full(&via)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
                Ok(_) => {
                    let name = &via[via.rfind('/').map_or(0, |i| i + 1)..];
                    return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{name} is in the way")));
                }
            }
            rename(from, &via)?;
            if let Err(e) = rename(&via, to) {
                rename(&via, from)?;
                return Err(e);
            }
            Ok(())
        } else {
            rename(from, to)
        }
    }

    fn write(&self, rel: &str, text: &str) -> io::Result<()> {
        let path = self.full(rel);
        // Fails like Dart's write in a directory that is gone, which
        // `write_atomic` would make again.
        if let Some(parent) = path.parent() {
            fs::metadata(parent)?;
        }
        write_atomic(&path, text.as_bytes())
    }

    /// Whether the file is still as it was last read or written.
    fn unchanged(&self, entry: &SessionEntry) -> bool {
        fs::read_to_string(self.full(&entry.rel)).is_ok_and(|text| text == entry.text)
    }

    fn remove_sessions(&mut self, keep: &HashSet<&str>, report: &mut NxshSaveReport) {
        let mut gone: Vec<String> = self.sessions.keys().filter(|id| !keep.contains(id.as_str())).cloned().collect();
        gone.sort_by_cached_key(|id| self.sessions[id].rel.to_lowercase());
        for id in gone {
            let entry = &self.sessions[&id];
            let path = self.full(&entry.rel);
            let removed = if !path.is_file() {
                Ok(true)
            } else if !self.unchanged(entry) {
                Ok(false)
            } else {
                fs::remove_file(&path).map(|()| true)
            };
            match removed {
                Ok(true) => {
                    self.sessions.remove(&id);
                }
                Ok(false) => report.skipped.push(stem(&entry.rel).to_owned()),
                Err(e) => report.failed.push(format!("{}: {}", stem(&entry.rel), reason(&e))),
            }
        }
    }

    /// Updates every remembered path under a renamed directory.
    fn repath(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let moved = |rel: &str| (rel == from || rel.starts_with(&prefix)).then(|| format!("{to}{}", &rel[from.len()..]));
        let mut released = Vec::new();
        for (id, entry) in &mut self.sessions {
            if let Some(rel) = moved(&entry.rel) {
                entry.rel = rel;
                released.push(id.clone());
            }
        }
        for id in released {
            self.release_copies(&id);
        }
        for (id, entry) in &mut self.folders {
            if let Some(rel) = moved(&entry.rel) {
                self.folder_ids.remove(&entry.rel.to_lowercase());
                self.folder_ids.insert(rel.to_lowercase(), id.clone());
                entry.rel = rel;
            }
        }
    }

    /// Copies of a session whose original moves must get their new id on
    /// disk, or one of them could be taken for the original afterwards.
    fn release_copies(&mut self, id: &str) {
        for copy in self.copies.remove(id).unwrap_or_default() {
            if let Some(entry) = self.sessions.get_mut(&copy) {
                entry.signature.clear();
            }
        }
    }

    /// The path of the folder `id` and whether it is exact; the root for
    /// none or an unknown one.
    fn folder_rel(&self, id: Option<&str>) -> (String, bool) {
        match id.and_then(|id| self.folders.get(id)) {
            Some(folder) => (folder.rel.clone(), folder.exact),
            None => (String::new(), true),
        }
    }

    fn save_folders(&mut self, folders: &[SessionFolder], report: &mut NxshSaveReport) {
        let by_id: HashMap<&str, &SessionFolder> = folders.iter().map(|f| (f.id.as_str(), f)).collect();
        let depth = |folder: &SessionFolder| {
            let mut seen = HashSet::new();
            let mut current = folder.parent_id.as_deref();
            while let Some(id) = current
                && seen.insert(id)
            {
                current = by_id.get(id).and_then(|f| f.parent_id.as_deref());
            }
            seen.len()
        };
        let mut ordered: Vec<&SessionFolder> = folders.iter().collect();
        ordered.sort_by_cached_key(|f| depth(f));
        for folder in ordered {
            if let Err(e) = self.save_folder(folder, report) {
                report.failed.push(format!("{}: {}", folder.name, reason(&e)));
            }
        }
    }

    fn save_folder(&mut self, folder: &SessionFolder, report: &mut NxshSaveReport) -> io::Result<()> {
        let (parent_rel, parent_exact) = self.folder_rel(folder.parent_id.as_deref());
        let wanted = join(&parent_rel, &folder.name);
        match self.folders.get(&folder.id) {
            None => {
                if !parent_exact {
                    return Err(left_alone());
                }
                let adopt = file_name_problem(&folder.name).is_none()
                    && self.full(&wanted).is_dir()
                    && !self.folders.values().any(|f| f.rel.to_lowercase() == wanted.to_lowercase());
                let entry = if adopt {
                    // A description already there stays.
                    let existing = self.read_description(&wanted);
                    let description = if existing.is_empty() { String::new() } else { folder.description.clone() };
                    FolderEntry { rel: wanted, description, exact: true }
                } else {
                    let name = self.free_name(&parent_rel, &folder.name, "", None)?;
                    if name != folder.name {
                        report.renamed.insert(folder.id.clone(), name.clone());
                    }
                    let rel = join(&parent_rel, &name);
                    fs::create_dir(self.full(&rel))?;
                    self.created_dirs.push(rel.clone());
                    FolderEntry { rel, description: String::new(), exact: true }
                };
                self.folder_ids.insert(entry.rel.to_lowercase(), folder.id.clone());
                self.folders.insert(folder.id.clone(), entry);
            }
            Some(entry) if entry.rel != wanted => {
                if !entry.exact || !parent_exact {
                    return Err(left_alone());
                }
                let from = entry.rel.clone();
                let name = self.free_name(&parent_rel, &folder.name, "", Some(&from))?;
                if name != folder.name {
                    report.renamed.insert(folder.id.clone(), name.clone());
                }
                let to = join(&parent_rel, &name);
                if to != from {
                    self.rename(&from, &to)?;
                    self.repath(&from, &to);
                }
            }
            Some(_) => {}
        }

        let entry = &self.folders[&folder.id];
        if folder.description != entry.description {
            if !entry.exact {
                return Err(left_alone());
            }
            let rel = join(&entry.rel, NXSH_FOLDER_FILE);
            let path = self.full(&rel);
            if folder.description.is_empty() {
                if path.is_file() {
                    fs::remove_file(&path)?;
                }
            } else {
                let existed = path.is_file();
                self.write(&rel, &json!({"description": folder.description}).to_string())?;
                if !existed {
                    self.created_files.push(rel);
                }
            }
            if let Some(entry) = self.folders.get_mut(&folder.id) {
                entry.description = folder.description.clone();
            }
        }
        Ok(())
    }

    fn save_sessions(&mut self, sessions: &[SessionProfile], report: &mut NxshSaveReport) {
        for s in sessions {
            if let Some(entry) = self.sessions.get(&s.id)
                && entry.rel != self.wanted_rel(s)
            {
                self.release_copies(&s.id);
            }
        }
        for s in sessions {
            if let Err(e) = self.save_session(s, report) {
                report.failed.push(format!("{}: {}", s.name, reason(&e)));
            }
        }
    }

    /// Where the file of `s` belongs, by its name and folder.
    fn wanted_rel(&self, s: &SessionProfile) -> String {
        join(&self.folder_rel(s.parent_id.as_deref()).0, &format!("{}{NXSH_EXTENSION}", s.name))
    }

    fn save_session(&mut self, s: &SessionProfile, report: &mut NxshSaveReport) -> io::Result<()> {
        let signature = session_signature(s);
        let (parent_rel, parent_exact) = self.folder_rel(s.parent_id.as_deref());
        let Some(entry) = self.sessions.get(&s.id) else {
            if !parent_exact {
                return Err(left_alone());
            }
            let name = self.free_name(&parent_rel, &s.name, NXSH_EXTENSION, None)?;
            if name != s.name {
                report.renamed.insert(s.id.clone(), name.clone());
            }
            let rel = join(&parent_rel, &format!("{name}{NXSH_EXTENSION}"));
            let locked = self.pending_locks.get(&s.id).cloned().unwrap_or_default();
            let text = encode_nxsh(s, &Map::new(), &locked);
            self.write(&rel, &text)?;
            self.pending_locks.remove(&s.id);
            self.created_files.push(rel.clone());
            let entry = SessionEntry { rel, text, signature, extra: Map::new(), locked_secrets: locked };
            self.sessions.insert(s.id.clone(), entry);
            return Ok(());
        };

        let moves = entry.rel != self.wanted_rel(s);
        if !moves && entry.signature == signature {
            return Ok(());
        }
        if !self.unchanged(entry) {
            report.skipped.push(s.name.clone());
            return Ok(());
        }
        if moves {
            if !parent_exact {
                return Err(left_alone());
            }
            let from = entry.rel.clone();
            let name = self.free_name(&parent_rel, &s.name, NXSH_EXTENSION, Some(&from))?;
            if name != s.name {
                report.renamed.insert(s.id.clone(), name.clone());
            }
            let rel = join(&parent_rel, &format!("{name}{NXSH_EXTENSION}"));
            if rel != from {
                self.rename(&from, &rel)?;
                if let Some(entry) = self.sessions.get_mut(&s.id) {
                    entry.rel = rel;
                }
            }
        }

        let entry = &self.sessions[&s.id];
        if entry.signature != signature {
            let text = encode_nxsh(s, &entry.extra, &entry.locked_secrets);
            self.write(&entry.rel, &text)?;
            if let Some(entry) = self.sessions.get_mut(&s.id) {
                entry.text = text;
                entry.signature = signature;
                // A typed secret replaces the one that could not be read.
                let typed = |field: &str| match field {
                    "password" => !s.password.is_empty(),
                    "privateKeyPassphrase" => s.private_key_passphrase.as_deref().is_some_and(|v| !v.is_empty()),
                    "customJumpPassword" => s.custom_jump_password.as_deref().is_some_and(|v| !v.is_empty()),
                    _ => false,
                };
                entry.locked_secrets.retain(|field, _| !typed(field));
            }
        }
        Ok(())
    }

    /// Deepest first. A directory holding files the app does not know stays.
    fn remove_folders(&mut self, keep: &HashSet<&str>, report: &mut NxshSaveReport) {
        let mut gone: Vec<String> = self.folders.keys().filter(|id| !keep.contains(id.as_str())).cloned().collect();
        gone.sort_by_cached_key(|id| {
            let rel = &self.folders[id].rel;
            (Reverse(rel.encode_utf16().count()), rel.to_lowercase())
        });
        for id in gone {
            let entry = &self.folders[&id];
            let rel = entry.rel.clone();
            // A folder the store cannot name exactly is only forgotten.
            if entry.exact
                && let Err(e) = self.remove_folder_directory(&rel)
            {
                report.failed.push(format!("{}: {}", stem(&rel), reason(&e)));
                continue;
            }
            self.folders.remove(&id);
            self.folder_ids.remove(&rel.to_lowercase());
        }
    }

    fn remove_folder_directory(&self, rel: &str) -> io::Result<()> {
        let dir = self.full(rel);
        if dir.is_dir() {
            let own = self.full(&join(rel, NXSH_FOLDER_FILE));
            if own.is_file() {
                fs::remove_file(own)?;
            }
            if fs::read_dir(&dir)?.next().is_none() {
                fs::remove_dir(&dir)?;
            }
        }
        Ok(())
    }
}

/// Whether `dir` holds an entry named exactly `name`, letter case included.
/// A stat cannot tell: a case-insensitive directory finds `web.nxsh` for
/// `Web.nxsh`.
fn exact_entry_exists(dir: &Path, name: &str) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        if entry?.file_name() == name {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The name of the item at `rel`, without `.nxsh` for a session file.
fn stem(rel: &str) -> &str {
    let name = &rel[rel.rfind('/').map_or(0, |i| i + 1)..];
    if is_session_file(name) { &name[..name.len() - NXSH_EXTENSION.len()] } else { name }
}

/// Why a folder whose name on disk is not valid Unicode is not changed.
fn left_alone() -> io::Error {
    io::Error::other("its name on disk cannot be read exactly, so it is left as it is")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exact_entry_matches_letter_case_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("web.nxsh"), "{}").unwrap();
        assert!(exact_entry_exists(dir.path(), "web.nxsh").unwrap());
        assert!(!exact_entry_exists(dir.path(), "Web.nxsh").unwrap());
        assert!(!exact_entry_exists(dir.path(), "other.nxsh").unwrap());
    }
}
