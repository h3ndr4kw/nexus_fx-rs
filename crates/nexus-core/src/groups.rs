//! Session groups: named sets of sessions kept in `groups.nxgroups` in the
//! sessions folder, so they travel with the sessions (OneDrive). Not in
//! Dart; see docs/superpowers/specs/2026-12-21-nexus-fx-rs-session-groups-design.md.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::sessions::manager::SessionManager;
use crate::workspace::SessionId;

/// The file, at the root of the sessions folder. Dart reads only `*.nxsh`.
pub const GROUPS_FILE: &str = "groups.nxgroups";

const FORMAT: &str = "nxgroups";
const VERSION: u64 = 1;

/// The colour of a group's square in the sidebar; the theme says how each one
/// looks. The names, their order and [`GroupColor::next`] are herdr's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupColor {
    Cyan,
    Yellow,
    Blue,
    Magenta,
    Green,
    Red,
}

impl GroupColor {
    pub const ALL: [GroupColor; 6] =
        [GroupColor::Cyan, GroupColor::Yellow, GroupColor::Blue, GroupColor::Magenta, GroupColor::Green, GroupColor::Red];

    /// As the file has it.
    fn name(self) -> &'static str {
        match self {
            GroupColor::Cyan => "cyan",
            GroupColor::Yellow => "yellow",
            GroupColor::Blue => "blue",
            GroupColor::Magenta => "magenta",
            GroupColor::Green => "green",
            GroupColor::Red => "red",
        }
    }

    fn from_name(name: &str) -> Option<GroupColor> {
        GroupColor::ALL.into_iter().find(|c| c.name() == name)
    }

    /// The colour the fewest of `used` have, the first of those in `ALL`.
    fn next(used: &[GroupColor]) -> GroupColor {
        let uses = |c: &GroupColor| used.iter().filter(|u| *u == c).count();
        GroupColor::ALL.into_iter().min_by_key(uses).expect("there are colours")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Kept for the group's life, so no change to another group moves it.
    pub color: GroupColor,
    /// Session ids, in the order they were added; ids of sessions this PC
    /// does not know are kept.
    pub sessions: Vec<String>,
    /// Keys of the group this app does not know, kept on rewrite.
    extra: Map<String, Value>,
}

impl Group {
    pub fn new(id: String, name: String, sessions: Vec<String>) -> Group {
        Group { id, name, color: GroupColor::Cyan, sessions, extra: Map::new() }
    }
}

/// One change to the groups. Applied to the file as it is when saving, so
/// changes made on another PC to other groups or members are kept.
#[derive(Clone, Debug, PartialEq)]
pub enum GroupOp {
    Create { name: String, sessions: Vec<String> },
    Rename { id: String, name: String },
    AddMembers { id: String, sessions: Vec<String> },
    RemoveMembers { id: String, sessions: Vec<String> },
    /// Sessions deleted in the Session Manager leave every group.
    RemoveEverywhere { sessions: Vec<String> },
    Delete { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupsError {
    NameEmpty,
    NameTaken,
    /// The group, by the name this app last knew, is no longer in the file.
    Gone(String),
    /// Groups cannot be changed now; the text says why.
    Unavailable(String),
    Io(String),
}

impl std::fmt::Display for GroupsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GroupsError::NameEmpty => f.write_str("Enter a name for the group."),
            GroupsError::NameTaken => f.write_str("A group with this name already exists."),
            GroupsError::Gone(name) => write!(f, "The group \"{name}\" was deleted elsewhere."),
            GroupsError::Unavailable(why) => f.write_str(why),
            GroupsError::Io(why) => write!(f, "{GROUPS_FILE} cannot be saved: {why}"),
        }
    }
}

impl std::error::Error for GroupsError {}

/// Why `name` cannot be the name of a group (other than `except_id`): blank,
/// or already used without regard to case and outer spaces.
pub fn name_problem(groups: &[&Group], name: &str, except_id: Option<&str>) -> Option<GroupsError> {
    let name = name.trim();
    if name.is_empty() {
        return Some(GroupsError::NameEmpty);
    }
    let lower = name.to_lowercase();
    groups
        .iter()
        .any(|g| Some(g.id.as_str()) != except_id && g.name.trim().to_lowercase() == lower)
        .then_some(GroupsError::NameTaken)
}

/// What the Edit dialog changed: a new name, the sessions ticked that were
/// not members, and the members it showed unticked. Members it did not show
/// (sessions this PC does not know) are left alone.
pub fn edit_ops(before: &Group, name: &str, picked: &BTreeSet<String>, shown: &HashSet<String>) -> Vec<GroupOp> {
    let mut ops = Vec::new();
    let name = name.trim();
    if name != before.name {
        ops.push(GroupOp::Rename { id: before.id.clone(), name: name.to_string() });
    }
    let added: Vec<String> = picked.iter().filter(|s| !before.sessions.contains(s)).cloned().collect();
    if !added.is_empty() {
        ops.push(GroupOp::AddMembers { id: before.id.clone(), sessions: added });
    }
    let removed: Vec<String> =
        before.sessions.iter().filter(|s| shown.contains(*s) && !picked.contains(*s)).cloned().collect();
    if !removed.is_empty() {
        ops.push(GroupOp::RemoveMembers { id: before.id.clone(), sessions: removed });
    }
    ops
}

/// The open tabs of the ticked groups, once each, in the order of `tabs`
/// (`(tab, profile id)`, left strip then right). Ticks of groups that no
/// longer exist match nothing.
pub fn tabs_of(groups: &[&Group], ticked: &BTreeSet<String>, tabs: &[(SessionId, &str)]) -> Vec<SessionId> {
    let members: HashSet<&str> = groups
        .iter()
        .filter(|g| ticked.contains(&g.id))
        .flat_map(|g| g.sessions.iter().map(String::as_str))
        .collect();
    let mut seen = HashSet::new();
    tabs.iter().filter(|(tab, profile)| members.contains(profile) && seen.insert(*tab)).map(|(tab, _)| *tab).collect()
}

/// Whether groups can be changed with the sessions as they are: not while
/// the sessions cannot be read (a partial list would decide wrongly), and
/// not while they are still in the old single file.
pub fn availability(m: &SessionManager) -> Result<(), GroupsError> {
    if m.load_error().is_some() {
        return Err(GroupsError::Unavailable("Groups cannot be changed while the sessions cannot be read.".into()));
    }
    if !m.uses_folder() {
        return Err(GroupsError::Unavailable("Groups are available once sessions are kept as files.".into()));
    }
    Ok(())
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
    /// Off while the sessions are still in the old single file: nothing is
    /// read or written then.
    off: bool,
}

impl Groups {
    /// Reads `folder/groups.nxgroups`. A missing or blank file is no groups.
    pub fn load(folder: &Path) -> Groups {
        let mut g = Groups::load_nothing(folder);
        g.reload();
        g
    }

    /// No groups, and the file in `folder` left unread: groups are off
    /// while the sessions are in the old single file (design §4.2).
    pub fn off(folder: &Path) -> Groups {
        let mut g = Groups::load_nothing(folder);
        g.off = true;
        g
    }

    fn load_nothing(folder: &Path) -> Groups {
        Groups {
            folder: folder.to_path_buf(),
            groups: Vec::new(),
            extra: Map::new(),
            broken: None,
            conflicts: Vec::new(),
            off: false,
        }
    }

    /// False for `Groups::off`.
    pub fn is_on(&self) -> bool {
        !self.off
    }

    /// Reads the file again, picking up changes made outside the app.
    pub fn reload(&mut self) {
        self.groups.clear();
        self.extra.clear();
        self.broken = None;
        if self.off {
            return;
        }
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

    /// Reads the file again, applies `ops` in order to what it holds and
    /// writes it. All or nothing: the first op that fails is returned and
    /// nothing is written. Returns the ids of the groups created.
    pub fn apply(&mut self, ops: &[GroupOp]) -> Result<Vec<String>, GroupsError> {
        // An unchanged dialog writes nothing: every write is a chance of a
        // OneDrive conflict copy.
        if ops.is_empty() {
            return Ok(Vec::new());
        }
        let known: Vec<(String, String)> = self.groups.iter().map(|g| (g.id.clone(), g.name.clone())).collect();
        let gone = |id: &str| {
            let name = known.iter().find(|(k, _)| k == id).map_or(id, |(_, name)| name.as_str());
            GroupsError::Gone(name.to_string())
        };
        self.reload();
        if let Some(why) = &self.broken {
            return Err(GroupsError::Unavailable(why.clone()));
        }
        let mut groups = self.groups.clone();
        let mut created = Vec::new();
        for op in ops {
            match op {
                GroupOp::Create { name, sessions } => {
                    if let Some(problem) = name_problem(&groups.iter().collect::<Vec<_>>(), name, None) {
                        return Err(problem);
                    }
                    let id = free_id(&groups);
                    let mut members = Vec::new();
                    add(&mut members, sessions);
                    let color = GroupColor::next(&groups.iter().map(|g| g.color).collect::<Vec<_>>());
                    groups.push(Group { color, ..Group::new(id.clone(), name.trim().to_string(), members) });
                    created.push(id);
                }
                GroupOp::Rename { id, name } => {
                    if let Some(problem) = name_problem(&groups.iter().collect::<Vec<_>>(), name, Some(id)) {
                        return Err(problem);
                    }
                    groups.iter_mut().find(|g| &g.id == id).ok_or_else(|| gone(id))?.name = name.trim().to_string();
                }
                GroupOp::AddMembers { id, sessions } => {
                    add(&mut groups.iter_mut().find(|g| &g.id == id).ok_or_else(|| gone(id))?.sessions, sessions);
                }
                GroupOp::RemoveMembers { id, sessions } => {
                    groups.iter_mut().find(|g| &g.id == id).ok_or_else(|| gone(id))?.sessions.retain(|s| !sessions.contains(s));
                }
                GroupOp::RemoveEverywhere { sessions } => {
                    for g in &mut groups {
                        g.sessions.retain(|s| !sessions.contains(s));
                    }
                }
                GroupOp::Delete { id } => groups.retain(|g| &g.id != id),
            }
        }
        let text = serde_json::to_string_pretty(&self.to_json(&groups)).expect("a JSON value always serializes");
        crate::fsio::write_atomic(&self.folder.join(GROUPS_FILE), text.as_bytes())
            .map_err(|e| GroupsError::Io(e.to_string()))?;
        self.groups = groups;
        Ok(created)
    }

    fn to_json(&self, groups: &[Group]) -> Value {
        let mut root = Map::new();
        root.insert("format".into(), FORMAT.into());
        root.insert("version".into(), VERSION.into());
        let list = groups
            .iter()
            .map(|g| {
                let mut m = Map::new();
                m.insert("id".into(), g.id.clone().into());
                m.insert("name".into(), g.name.clone().into());
                m.insert("color".into(), g.color.name().into());
                m.insert("sessions".into(), g.sessions.clone().into());
                m.extend(g.extra.clone());
                Value::Object(m)
            })
            .collect();
        root.insert("groups".into(), Value::Array(list));
        root.extend(self.extra.clone());
        Value::Object(root)
    }
}

fn add(members: &mut Vec<String>, sessions: &[String]) {
    for s in sessions {
        if !members.contains(s) {
            members.push(s.clone());
        }
    }
}

/// `grp_<local micros>`, moved on until no group of `groups` has it.
fn free_id(groups: &[Group]) -> String {
    let mut micros = chrono::Local::now().timestamp_micros();
    loop {
        let id = format!("grp_{micros}");
        if !groups.iter().any(|g| g.id == id) {
            return id;
        }
        micros += 1;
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
    let mut colors: Vec<Option<GroupColor>> = Vec::with_capacity(list.len());
    for item in list {
        let (group, color) = parse_group(item)?;
        if groups.iter().any(|g| g.id == group.id) {
            return Err(format!("the id {} is used twice", group.id));
        }
        groups.push(group);
        colors.push(color);
    }
    // Groups from before there were colours get theirs in file order; the
    // next change of any group writes them down.
    let mut used: Vec<GroupColor> = colors.iter().flatten().copied().collect();
    for (group, color) in groups.iter_mut().zip(colors) {
        group.color = color.unwrap_or_else(|| {
            let next = GroupColor::next(&used);
            used.push(next);
            next
        });
    }
    Ok((groups, root))
}

/// The group and the colour it has in the file, if that is one of ours.
fn parse_group(item: Value) -> Result<(Group, Option<GroupColor>), String> {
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
    // Another colour stays among the unknown keys, and so in the file.
    let color = map.get("color").and_then(Value::as_str).and_then(GroupColor::from_name);
    if color.is_some() {
        map.remove("color");
    }
    Ok((Group { extra: map, ..Group::new(id, name, sessions) }, color))
}
