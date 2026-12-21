//! Session groups: named sets of sessions kept in `groups.nxgroups` in the
//! sessions folder, so they travel with the sessions (OneDrive). Not in
//! Dart; see docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// The file, at the root of the sessions folder. Dart reads only `*.nxsh`.
pub const GROUPS_FILE: &str = "groups.nxgroups";

const FORMAT: &str = "nxgroups";
const VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Session ids, in the order they were added; ids of sessions this PC
    /// does not know are kept.
    pub sessions: Vec<String>,
    /// Keys of the group this app does not know, kept on rewrite.
    extra: Map<String, Value>,
}

/// The groups of one sessions folder.
pub struct Groups {
    folder: PathBuf,
    /// In file order.
    groups: Vec<Group>,
    /// Root keys this app does not know, kept on rewrite.
    extra: Map<String, Value>,
    /// Why the file could not be read; it is never written over then.
    broken: Option<String>,
    /// OneDrive conflict copies beside the file.
    conflicts: Vec<String>,
}

impl Groups {
    /// Reads `folder/groups.nxgroups`. A missing or blank file is no groups.
    pub fn load(folder: &Path) -> Groups {
        let mut g = Groups {
            folder: folder.to_path_buf(),
            groups: Vec::new(),
            extra: Map::new(),
            broken: None,
            conflicts: Vec::new(),
        };
        g.reload();
        g
    }

    /// Reads the file again, picking up changes made outside the app.
    pub fn reload(&mut self) {
        self.groups.clear();
        self.extra.clear();
        self.broken = None;
        self.conflicts = conflict_copies(&self.folder);
        match fs::read(self.folder.join(GROUPS_FILE)) {
            Ok(bytes) => match parse(&bytes) {
                Ok((groups, extra)) => {
                    self.groups = groups;
                    self.extra = extra;
                }
                Err(why) => self.broken = Some(format!("{GROUPS_FILE} cannot be read: {why}")),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => self.broken = Some(format!("{GROUPS_FILE} cannot be read: {e}")),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Sorted by name without case, then id.
    pub fn groups(&self) -> Vec<&Group> {
        let mut v: Vec<&Group> = self.groups.iter().collect();
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
        v
    }

    pub fn get(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// `groups.nxgroups cannot be read: …`, when it cannot.
    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }

    /// File names of OneDrive conflict copies (`groups*.nxgroups` other than
    /// the file itself), sorted.
    pub fn conflicts(&self) -> &[String] {
        &self.conflicts
    }
}

fn conflict_copies(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| {
            let lower = name.to_lowercase();
            lower.starts_with("groups") && lower.ends_with(".nxgroups") && lower != GROUPS_FILE
        })
        .collect();
    names.sort();
    names
}

type Parsed = (Vec<Group>, Map<String, Value>);

fn parse(bytes: &[u8]) -> Result<Parsed, String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if bytes.trim_ascii().is_empty() {
        return Ok((Vec::new(), Map::new()));
    }
    let root: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let Value::Object(mut root) = root else { return Err("not an nxgroups file".into()) };
    if root.remove("format").as_ref().and_then(Value::as_str) != Some(FORMAT) {
        return Err("not an nxgroups file".into());
    }
    match root.remove("version").as_ref().and_then(Value::as_u64) {
        Some(VERSION) => {}
        _ => return Err("an unknown version".into()),
    }
    let Some(Value::Array(list)) = root.remove("groups") else { return Err("no list of groups".into()) };
    let mut groups: Vec<Group> = Vec::with_capacity(list.len());
    for item in list {
        let group = parse_group(item)?;
        if groups.iter().any(|g| g.id == group.id) {
            return Err(format!("the id {} is used twice", group.id));
        }
        groups.push(group);
    }
    Ok((groups, root))
}

fn parse_group(item: Value) -> Result<Group, String> {
    let Value::Object(mut map) = item else { return Err("a group is not an object".into()) };
    let id = match map.remove("id") {
        Some(Value::String(id)) if !id.is_empty() => id,
        _ => return Err("a group has no id".into()),
    };
    let name = match map.remove("name") {
        Some(Value::String(name)) => name,
        _ => return Err(format!("the group {id} has no name")),
    };
    let Some(Value::Array(list)) = map.remove("sessions") else {
        return Err(format!("the group {id} has no list of sessions"));
    };
    let mut sessions: Vec<String> = Vec::with_capacity(list.len());
    for s in list {
        let Value::String(s) = s else { return Err(format!("the group {id} lists a session that is not an id")) };
        if !sessions.contains(&s) {
            sessions.push(s);
        }
    }
    Ok(Group { id, name, sessions, extra: map })
}
