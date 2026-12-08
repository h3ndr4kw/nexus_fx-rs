//! A sessions folder on disk: directories are session folders, `.nxsh` files
//! are sessions. Port of `lib/services/nxsh/nxsh_store.dart`. The store
//! remembers what it read, so a save touches only what changed and never a
//! file someone else has changed since.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, NaiveDateTime};
use serde_json::{Map, Value};
use sha1::{Digest, Sha1};

use super::format::{decode_nxsh, session_signature, DecodedSession, NXSH_EXTENSION, NXSH_FOLDER_FILE};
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

/// What was read from one session file.
#[expect(dead_code, reason = "read by saving, which this store gains next")]
struct SessionEntry {
    /// Path below the root, with `/` separators.
    rel: String,
    text: String,
    signature: String,
    extra: Map<String, Value>,
    locked_secrets: BTreeMap<String, String>,
}

#[expect(dead_code, reason = "read by saving, which this store gains next")]
struct FolderEntry {
    rel: String,
    description: String,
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
fn reason(e: &io::Error) -> String {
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
        listed.push(Listed { name: entry.file_name().to_string_lossy().into_owned(), kind, modified });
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
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn full(&self, rel: &str) -> PathBuf {
        self.root.join(rel.replace('/', MAIN_SEPARATOR_STR))
    }

    /// Whether any `.nxsh` file exists under `root`.
    pub fn holds_sessions(root: &Path) -> bool {
        root.is_dir() && holds_sessions_in(root).unwrap_or(false)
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
        self.walk("", None, &mut walk);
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

    fn walk(&mut self, rel: &str, folder_id: Option<&str>, walk: &mut Walk) {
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
                        FolderEntry { rel: child_rel.clone(), description: description.clone() },
                    );
                    walk.folders.push(SessionFolder {
                        id: id.clone(),
                        parent_id: folder_id.map(str::to_owned),
                        name: entry.name,
                        description,
                        modified_at: local_time(entry.modified.unwrap_or(UNIX_EPOCH)),
                    });
                    self.walk(&child_rel, Some(&id), walk);
                }
                Kind::File if is_session_file(&entry.name) => {
                    let path = self.full(&child_rel);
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
}
