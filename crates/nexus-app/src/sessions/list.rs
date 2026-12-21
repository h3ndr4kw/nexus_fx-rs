//! The list behind the Sessions dialog: rows, selection, and the keyboard
//! map of `sessions_screen.dart` `_handleKeyEvent` (commit 313ba7f).
//!
//! Keys are gpui key names ("escape", "down", "j", "n", ...). Ctrl and Meta
//! both count as Ctrl, as in Dart.

use std::collections::HashSet;

use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::{JumpHostMode, SessionProtocol};
use nexus_core::terminal::input::Mods;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Parent,
    Folder(String),
    Session(String),
}

/// What the dialog must do after a key. Navigation and selection have
/// already been applied to the list when a command comes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListCommand {
    None,
    /// Selection moved to this row index.
    Select(usize),
    /// A folder was entered (the list already navigated).
    Open(Row),
    /// Went up one folder (the list already navigated).
    Up,
    Connect(String),
    /// Enter on a multi-selection: these sessions, in list order.
    ConnectMany(Vec<String>),
    NewSession,
    NewFolder,
    Duplicate,
    Copy,
    Cut,
    Paste,
    Delete,
    /// Delete on a multi-selection: these sessions, in list order.
    DeleteMany(Vec<String>),
    Properties,
    /// Focus the search box (the dialog calls `set_search_focused(true)`).
    FocusSearch,
    Close,
}

pub const COLUMNS: [&str; 8] = [
    "Name",
    "Host",
    "User Name",
    "Protocol",
    "Port",
    "Route",
    "Description",
    "Modified",
];

#[derive(Debug, Default)]
pub struct SessionList {
    folder: Option<String>,
    /// Trimmed and lowercased, as Dart stores it.
    query: String,
    /// The selected row by identity, as Dart keeps ids (`_selectedFolderId`..).
    selected: Option<Row>,
    /// `_multiSelected`: the sessions picked with Ctrl/Shift+click,
    /// Shift+Arrow or Ctrl+A. It only counts while it holds the cursor
    /// session, so moving the cursor anywhere else is a single selection.
    multi: HashSet<String>,
    /// `_rangeAnchorId`: where a Shift range starts, the last session picked
    /// without Shift.
    anchor: Option<String>,
    /// Picks made with Ctrl+Arrow and Ctrl+Space: `multi` is the selection
    /// on its own and the cursor may sit outside it (a cursor-only row).
    kept: bool,
    search_focused: bool,
}

impl SessionList {
    /// At the root, first row selected (Dart's post-frame auto-selection).
    pub fn new(m: &SessionManager) -> SessionList {
        let mut l = SessionList::default();
        l.selected = l.rows(m).into_iter().next();
        l
    }

    pub fn folder(&self) -> Option<&str> {
        self.folder.as_deref()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Index of the selected row in `rows` (None when it is not visible).
    pub fn selected(&self, m: &SessionManager) -> Option<usize> {
        let sel = self.selected.as_ref()?;
        self.rows(m).iter().position(|r| r == sel)
    }

    pub fn search_focused(&self) -> bool {
        self.search_focused
    }

    pub fn set_search_focused(&mut self, focused: bool) {
        self.search_focused = focused;
    }

    pub fn selected_row(&self, m: &SessionManager) -> Option<Row> {
        let sel = self.selected.as_ref()?;
        self.rows(m).into_iter().find(|r| r == sel)
    }

    fn shown_sessions(&self, m: &SessionManager) -> Vec<String> {
        self.rows(m)
            .into_iter()
            .filter_map(|row| match row {
                Row::Session(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    fn cursor_session(&self) -> Option<&str> {
        match &self.selected {
            Some(Row::Session(id)) => Some(id),
            _ => None,
        }
    }

    /// `_selectedSessions`: the sessions an action applies to, in list order:
    /// the multi-selection when there is one, else the cursor session. Never
    /// a session the list does not show.
    pub fn selected_sessions(&self, m: &SessionManager) -> Vec<String> {
        if self.kept {
            return self.shown_sessions(m).into_iter().filter(|id| self.multi.contains(id)).collect();
        }
        let Some(cursor) = self.cursor_session() else { return Vec::new() };
        let shown = self.shown_sessions(m);
        if self.multi.contains(cursor) {
            let picked: Vec<String> = shown.iter().filter(|id| self.multi.contains(*id)).cloned().collect();
            if picked.len() > 1 {
                return picked;
            }
        }
        shown.into_iter().filter(|id| id == cursor).collect()
    }

    /// `inMultiSelection`: several sessions are selected. Keyboard picks
    /// count as one too, since the cursor need not be one of them: actions
    /// on one item (Properties, Copy, dragging) stay off.
    pub fn is_multi(&self) -> bool {
        self.kept || self.multi.len() > 1 && self.cursor_session().is_some_and(|id| self.multi.contains(id))
    }

    /// Whether `row` is drawn selected: every session of a multi-selection,
    /// else the cursor row.
    pub fn highlights(&self, row: &Row) -> bool {
        match row {
            _ if self.kept => matches!(row, Row::Session(id) if self.multi.contains(id)),
            Row::Session(id) if self.is_multi() => self.multi.contains(id),
            _ => self.selected.as_ref() == Some(row),
        }
    }

    /// The cursor row while it is not one of the keyboard picks: drawn with
    /// an outline only.
    pub fn is_cursor_only(&self, row: &Row) -> bool {
        self.kept && self.selected.as_ref() == Some(row) && !self.highlights(row)
    }

    /// One selected row and nothing else (`_selectItemAtIndex`).
    fn select_single(&mut self, row: Option<Row>) {
        self.multi.clear();
        self.kept = false;
        self.anchor = match &row {
            Some(Row::Session(id)) => Some(id.clone()),
            _ => None,
        };
        self.selected = row;
    }

    /// A left press on `row`. Ctrl toggles a session in the selection, Shift
    /// selects the sessions from the anchor to it; anything else, and any
    /// press on a folder or `..`, selects that row alone.
    pub fn click(&mut self, row: &Row, ctrl: bool, shift: bool, m: &SessionManager) {
        match row {
            Row::Session(id) if ctrl => self.toggle(id, m),
            Row::Session(id) if shift => self.extend_to(id, m),
            _ => self.select_row(row, m),
        }
    }

    /// `_showSessionContextMenu`: a right-click inside the selection keeps
    /// it and moves the cursor there; anywhere else picks that row alone.
    pub fn context_click(&mut self, row: &Row, m: &SessionManager) {
        let keeps = matches!(row, Row::Session(id) if self.selected_sessions(m).contains(id));
        if keeps {
            // Keyboard picks become an ordinary selection around the cursor.
            self.multi = self.selected_sessions(m).into_iter().collect();
            self.kept = false;
            self.selected = Some(row.clone());
        } else {
            self.select_row(row, m);
        }
    }

    /// `_toggleSessionSelection`.
    fn toggle(&mut self, id: &str, m: &SessionManager) {
        let mut current = self.selected_sessions(m);
        match current.iter().position(|picked| picked == id) {
            Some(i) => {
                current.remove(i);
            }
            None => current.push(id.to_string()),
        }
        self.anchor = Some(id.to_string());
        let cursor = if current.iter().any(|picked| picked == id) { Some(id.to_string()) } else { current.first().cloned() };
        self.selected = cursor.map(Row::Session);
        self.multi = current.into_iter().collect();
        self.kept = false;
    }

    /// `_extendSessionSelectionTo`: every session between the anchor and `id`.
    fn extend_to(&mut self, id: &str, m: &SessionManager) {
        let ids = self.shown_sessions(m);
        let Some(to) = ids.iter().position(|shown| shown == id) else { return };
        let start = self.anchor.as_deref().or(self.cursor_session()).unwrap_or(id);
        let from = ids.iter().position(|shown| shown == start).unwrap_or(to);
        self.anchor = Some(ids[from].clone());
        self.multi = ids[from.min(to)..=from.max(to)].iter().cloned().collect();
        self.selected = Some(Row::Session(id.to_string()));
        self.kept = false;
    }

    /// Start keyboard picking: the selection so far becomes the picks.
    fn keep_picks(&mut self, m: &SessionManager) {
        if !self.kept {
            self.multi = self.selected_sessions(m).into_iter().collect();
            self.kept = true;
        }
    }

    /// Ctrl+Up/Down: the cursor moves, the picks stay.
    fn move_keeping(&mut self, delta: i64, m: &SessionManager) -> ListCommand {
        let rows = self.rows(m);
        if rows.is_empty() {
            return ListCommand::None;
        }
        self.keep_picks(m);
        let next = match self.selected(m) {
            None if delta > 0 => 0,
            None => rows.len() - 1,
            Some(c) => (c as i64 + delta).clamp(0, rows.len() as i64 - 1) as usize,
        };
        self.selected = Some(rows[next].clone());
        ListCommand::Select(next)
    }

    /// Ctrl+Space: the cursor session in or out of the picks; the cursor
    /// stays. Nothing on a folder or `..`.
    fn toggle_cursor(&mut self, m: &SessionManager) -> ListCommand {
        let Some(id) = self.cursor_session().map(str::to_string) else { return ListCommand::None };
        let Some(i) = self.selected(m) else { return ListCommand::None };
        self.keep_picks(m);
        if !self.multi.remove(&id) {
            self.multi.insert(id.clone());
        }
        self.anchor = Some(id);
        ListCommand::Select(i)
    }

    /// `_extendSessionSelectionBy`: Shift+Arrow grows or shrinks the range by
    /// one session; it stops at a row that is not a session.
    fn extend_by(&mut self, delta: i64, m: &SessionManager) -> ListCommand {
        let rows = self.rows(m);
        let Some(current) = self.selected(m) else { return ListCommand::None };
        if !matches!(rows[current], Row::Session(_)) {
            return ListCommand::None;
        }
        let next = current as i64 + delta;
        if next < 0 || next >= rows.len() as i64 {
            return ListCommand::None;
        }
        let Row::Session(id) = &rows[next as usize] else { return ListCommand::None };
        self.extend_to(id, m);
        ListCommand::Select(next as usize)
    }

    /// `_selectAllSessions`: every session in the list, as the search
    /// filters it.
    fn select_all(&mut self, m: &SessionManager) -> ListCommand {
        let ids = self.shown_sessions(m);
        if ids.is_empty() {
            return ListCommand::None;
        }
        if !self.cursor_session().is_some_and(|cursor| ids.iter().any(|id| id == cursor)) {
            self.selected = Some(Row::Session(ids[0].clone()));
        }
        self.anchor = self.cursor_session().map(str::to_string);
        self.multi = ids.into_iter().collect();
        self.kept = false;
        self.selected(m).map_or(ListCommand::None, ListCommand::Select)
    }

    /// The search text changed (`onChanged`): select row 0, or nothing when
    /// there are no results.
    pub fn set_search(&mut self, text: &str, m: &SessionManager) {
        self.query = text.trim().to_lowercase();
        let first = self.rows(m).into_iter().next();
        self.select_single(first);
    }

    /// The search box's clear button (and Escape): empty the query, select
    /// row 0 if there is one.
    pub fn clear_search(&mut self, m: &SessionManager) {
        self.query.clear();
        if let Some(first) = self.rows(m).into_iter().next() {
            self.select_single(Some(first));
        }
    }

    /// The `Up to ...` label of the `..` row.
    pub fn parent_name(&self, m: &SessionManager) -> String {
        let parent_id = self
            .folder
            .as_deref()
            .and_then(|id| m.folders().iter().find(|f| f.id == id))
            .and_then(|f| f.parent_id.clone());
        match parent_id {
            None => "All Sessions (Root)".to_string(),
            Some(pid) => m
                .folders()
                .iter()
                .find(|f| f.id == pid)
                .map(|f| f.name.clone())
                .unwrap_or_else(|| "Parent Folder".to_string()),
        }
    }

    /// `..` first inside a folder when not searching, then folders, then
    /// sessions. A search spans every folder.
    pub fn rows(&self, m: &SessionManager) -> Vec<Row> {
        let mut rows = Vec::new();
        if self.folder.is_some() && self.query.is_empty() {
            rows.push(Row::Parent);
        }
        if self.query.is_empty() {
            let f = m.child_folders(self.folder.as_deref());
            let s = m.child_sessions(self.folder.as_deref());
            rows.extend(f.iter().map(|f| Row::Folder(f.id.clone())));
            rows.extend(s.iter().map(|s| Row::Session(s.id.clone())));
        } else {
            let (f, s) = m.search(&self.query);
            rows.extend(f.iter().map(|f| Row::Folder(f.id.clone())));
            rows.extend(s.iter().map(|s| Row::Session(s.id.clone())));
        }
        rows
    }

    /// After the manager changed: keep the selection if it is valid, else
    /// select the first row (`_onManagerChanged`).
    pub fn refresh(&mut self, m: &SessionManager) {
        if self.selected_row(m).is_none() {
            let first = self.rows(m).into_iter().next();
            self.select_single(first);
            return;
        }
        // What is gone from the list is gone from the selection.
        let shown: HashSet<String> = self.shown_sessions(m).into_iter().collect();
        self.multi.retain(|id| shown.contains(id));
        if self.anchor.as_ref().is_some_and(|id| !shown.contains(id)) {
            self.anchor = None;
        }
    }

    /// Select a row by identity (a plain click, or after create or paste),
    /// if it is visible. It is the only selected row then.
    pub fn select_row(&mut self, row: &Row, m: &SessionManager) {
        if self.rows(m).contains(row) {
            self.select_single(Some(row.clone()));
        }
    }

    /// Show `folder` (`_navigateToFolder` without a row to select): the
    /// breadcrumb, a double click on a folder row and Open Folder.
    pub fn open_folder(&mut self, folder: Option<String>, m: &SessionManager) {
        self.navigate_to(folder, None, m);
    }

    /// Up one folder, selecting the folder left (`_navigateUp`).
    pub fn go_up(&mut self, m: &SessionManager) {
        self.navigate_up(m);
    }

    fn select_index(&mut self, index: usize, m: &SessionManager) -> ListCommand {
        let rows = self.rows(m);
        if rows.is_empty() {
            self.select_single(None);
            return ListCommand::None;
        }
        let i = index.min(rows.len() - 1);
        self.select_single(Some(rows[i].clone()));
        ListCommand::Select(i)
    }

    fn move_cursor(&mut self, delta: i64, m: &SessionManager) -> ListCommand {
        let n = self.rows(m).len();
        if n == 0 {
            return ListCommand::None;
        }
        let next = match self.selected(m) {
            None if delta > 0 => 0,
            None => n - 1,
            Some(c) => (c as i64 + delta).clamp(0, n as i64 - 1) as usize,
        };
        self.select_index(next, m)
    }

    /// `_navigateToFolder`: select the first child folder, else first child
    /// session, else `..` (or nothing at the root).
    fn navigate_to(&mut self, folder: Option<String>, select: Option<Row>, m: &SessionManager) {
        self.folder = folder;
        let rows = self.rows(m);
        let target = match select {
            Some(r) => rows.iter().position(|x| *x == r),
            None => {
                let first_folder = rows.iter().position(|r| matches!(r, Row::Folder(_)));
                let first_session = rows.iter().position(|r| matches!(r, Row::Session(_)));
                first_folder.or(first_session).or(if self.folder.is_some() && !rows.is_empty() {
                    Some(0)
                } else {
                    None
                })
            }
        };
        self.select_single(target.map(|i| rows[i].clone()));
    }

    fn navigate_up(&mut self, m: &SessionManager) -> ListCommand {
        let Some(cur) = self.folder.clone() else {
            return ListCommand::None;
        };
        let parent = m
            .folders()
            .iter()
            .find(|f| f.id == cur)
            .and_then(|f| f.parent_id.clone());
        self.navigate_to(parent, Some(Row::Folder(cur)), m);
        ListCommand::Up
    }

    /// `_openOrConnectActiveItem`.
    fn open_active(&mut self, m: &SessionManager) -> ListCommand {
        // Keyboard picks open wherever the cursor is.
        if self.kept && !self.multi.is_empty() {
            return connect_command(self.selected_sessions(m));
        }
        let Some(row) = self.selected_row(m) else {
            return ListCommand::None;
        };
        match row {
            Row::Parent => self.navigate_up(m),
            Row::Folder(id) => {
                if !self.query.is_empty() {
                    self.query.clear();
                    self.search_focused = false;
                }
                self.navigate_to(Some(id.clone()), None, m);
                ListCommand::Open(Row::Folder(id))
            }
            // `_connectSessions(_selectedSessions())`.
            Row::Session(_) => connect_command(self.selected_sessions(m)),
        }
    }

    /// One key press; `repeat` is an auto-repeat of a held key. `key` is the
    /// gpui key name.
    pub fn key(&mut self, key: &str, mods: Mods, repeat: bool, m: &SessionManager) -> ListCommand {
        let ctrl = mods.ctrl || mods.meta;
        let (shift, alt) = (mods.shift, mods.alt);
        let plain = !ctrl && !shift && !alt;

        // Dart acts on key repeats only for the cursor keys; everything else
        // needs a KeyDownEvent.
        if repeat && !matches!(key, "down" | "up" | "j" | "k" | "pagedown" | "pageup") {
            return ListCommand::None;
        }

        // Picking from the keyboard, in the search box and in the list.
        let only_ctrl = ctrl && !shift && !alt;
        match key {
            "down" if only_ctrl => return self.move_keeping(1, m),
            "up" if only_ctrl => return self.move_keeping(-1, m),
            "space" if only_ctrl => return self.toggle_cursor(m),
            "enter" if only_ctrl => return connect_command(self.shown_sessions(m)),
            "down" if shift && !ctrl && !alt => return self.extend_by(1, m),
            "up" if shift && !ctrl && !alt => return self.extend_by(-1, m),
            _ => {}
        }

        if self.search_focused {
            return match key {
                "escape" => {
                    if !self.query.is_empty() {
                        self.clear_search(m);
                    }
                    self.search_focused = false;
                    ListCommand::None
                }
                "down" => self.move_cursor(1, m),
                "up" => self.move_cursor(-1, m),
                "enter" if plain => self.open_active(m),
                _ => ListCommand::None,
            };
        }

        match key {
            "n" if ctrl && !alt => {
                if shift {
                    ListCommand::NewFolder
                } else {
                    ListCommand::NewSession
                }
            }
            "a" if ctrl && !shift && !alt => self.select_all(m),
            "d" if ctrl && !shift && !alt => ListCommand::Duplicate,
            "c" if ctrl && !shift && !alt => ListCommand::Copy,
            "x" if ctrl && !shift && !alt => ListCommand::Cut,
            "v" if ctrl && !shift && !alt => ListCommand::Paste,
            "delete" if plain => {
                let ids = self.selected_sessions(m);
                if ids.len() > 1 { ListCommand::DeleteMany(ids) } else { ListCommand::Delete }
            }
            "enter" if alt && !ctrl && !shift => ListCommand::Properties,
            "/" | "slash" if plain => ListCommand::FocusSearch,
            "f" if ctrl && !shift && !alt => ListCommand::FocusSearch,
            "down" | "j" if plain => self.move_cursor(1, m),
            "up" | "k" if plain => self.move_cursor(-1, m),
            "pagedown" => self.move_cursor(10, m),
            "pageup" => self.move_cursor(-10, m),
            "home" => self.select_index(0, m),
            "end" => self.select_index(usize::MAX, m),
            "enter" | "right" | "l" if plain => self.open_active(m),
            "backspace" | "left" | "h" if plain && self.folder.is_some() => self.navigate_up(m),
            // Dart leaves Escape to the dialog route when search is not focused.
            "escape" => ListCommand::Close,
            _ => ListCommand::None,
        }
    }
}

/// Open these sessions: nothing, one, or several at once.
fn connect_command(mut ids: Vec<String>) -> ListCommand {
    match ids.len() {
        0 => ListCommand::None,
        1 => ListCommand::Connect(ids.remove(0)),
        _ => ListCommand::ConnectMany(ids),
    }
}

fn dash() -> String {
    "-".to_string()
}

/// `yyyy-MM-dd HH:mm` (`_formatDate`).
fn format_date(dt: chrono::NaiveDateTime) -> String {
    dt.format("%Y-%m-%d %H:%M").to_string()
}

/// Name, Host, User Name, Protocol, Port, Route, Description, Modified.
/// The `..` row's description (`Up to ...`) comes from
/// [`SessionList::parent_name`], so it is empty here.
pub fn column_values(row: &Row, m: &SessionManager) -> [String; 8] {
    match row {
        Row::Parent => [
            "..".into(),
            dash(),
            dash(),
            dash(),
            dash(),
            dash(),
            String::new(),
            dash(),
        ],
        Row::Folder(id) => match m.folders().iter().find(|f| f.id == *id) {
            Some(f) => [
                f.name.clone(),
                dash(),
                dash(),
                dash(),
                dash(),
                dash(),
                f.description.clone(),
                format_date(f.modified_at),
            ],
            None => Default::default(),
        },
        Row::Session(id) => match m.session(id) {
            Some(s) => {
                let local = s.protocol == SessionProtocol::Local;
                let mut route = "Direct".to_string();
                if !local {
                    match s.jump_host_mode {
                        JumpHostMode::ExistingSession => {
                            let name = s
                                .jump_session_id
                                .as_deref()
                                .and_then(|j| m.session(j))
                                .map(|j| j.name.clone())
                                .unwrap_or_else(|| "Unknown".into());
                            route = format!("Via: {name}");
                        }
                        JumpHostMode::CustomJumpHost => {
                            route = format!(
                                "Via: {}",
                                s.custom_jump_host.clone().unwrap_or_else(dash)
                            );
                        }
                        JumpHostMode::Direct => {}
                    }
                }
                [
                    s.name.clone(),
                    if local { dash() } else { s.host.clone() },
                    if local { dash() } else { s.username.clone() },
                    if local { "LOCAL".into() } else { "SSH".into() },
                    if local { dash() } else { s.port.to_string() },
                    route,
                    s.description.clone(),
                    format_date(s.modified_at),
                ]
            }
            None => Default::default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_core::sessions::model::SessionProfile;

    fn now() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 3, 7)
            .unwrap()
            .and_hms_opt(9, 5, 0)
            .unwrap()
    }

    fn setup() -> (tempfile::TempDir, SessionManager) {
        let dir = tempfile::tempdir().unwrap();
        let m = SessionManager::load(dir.path().join("sessions.json"));
        (dir, m)
    }

    fn ssh(id: &str, parent: Option<&str>, name: &str, host: &str) -> SessionProfile {
        let mut p = SessionProfile::new(id.into(), name.into(), now());
        p.protocol = SessionProtocol::Ssh;
        p.host = host.into();
        p.parent_id = parent.map(String::from);
        p
    }

    /// FolderA { ServerInFolderA }, plus the seeded LOCAL at the root.
    fn with_folder_a() -> (tempfile::TempDir, SessionManager, String) {
        let (d, mut m) = setup();
        let f = m.create_folder(None, "FolderA", "").unwrap();
        m.create_session(ssh("s_inside_a", Some(&f.id), "ServerInFolderA", "10.0.0.1"))
            .unwrap();
        let id = f.id.clone();
        (d, m, id)
    }

    fn none() -> Mods {
        Mods::default()
    }
    fn ctrl() -> Mods {
        Mods { ctrl: true, ..Mods::default() }
    }

    fn shift() -> Mods {
        Mods { shift: true, ..Mods::default() }
    }

    /// Folder F { s01 .. s05 } on screen; a session's id is its name.
    fn five() -> (tempfile::TempDir, SessionManager, SessionList) {
        let (d, mut m) = setup();
        let f = m.create_folder(None, "F", "").unwrap();
        for i in 1..=5 {
            let name = format!("s{i:02}");
            m.create_session(ssh(&name, Some(&f.id), &name, "10.0.0.1")).unwrap();
        }
        let mut l = SessionList::new(&m);
        l.open_folder(Some(f.id.clone()), &m);
        (d, m, l)
    }

    fn s(id: &str) -> Row {
        Row::Session(id.into())
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|id| id.to_string()).collect()
    }

    // sessions_multi_select_test.dart: the Ctrl+click, Shift+click and plain
    // click cases.
    #[test]
    fn ctrl_click_toggles_and_shift_click_selects_the_range() {
        let (_d, m, mut l) = five();
        // 'Ctrl+click adds sessions and Enter opens them all in list order'
        l.click(&s("s03"), false, false, &m);
        l.click(&s("s01"), true, false, &m);
        l.click(&s("s05"), true, false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s03", "s05"]));
        assert!(l.is_multi());
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::ConnectMany(ids(&["s01", "s03", "s05"])));
        // 'Ctrl+click on a selected session takes it out again'
        l.click(&s("s03"), true, false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s05"]));
        l.click(&s("s05"), true, false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01"]));
        assert!(!l.is_multi());
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::Connect("s01".into()));
        l.click(&s("s01"), true, false, &m);
        assert_eq!(l.selected_sessions(&m), Vec::<String>::new());
        assert_eq!(l.selected_row(&m), None);

        // 'Shift+click selects the range from the last plain click'
        l.click(&s("s02"), false, false, &m);
        l.click(&s("s05"), false, true, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s02", "s03", "s04", "s05"]));
        // The anchor stays: the next Shift+click ranges from it again.
        l.click(&s("s01"), false, true, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02"]));
        // 'a plain click goes back to one session'
        l.click(&s("s04"), false, false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s04"]));
        assert!(!l.is_multi());
    }

    // 'Shift+Arrow extends the selection and shrinks it on the way back'
    #[test]
    fn shift_arrows_extend_and_shrink_and_a_plain_move_is_single_again() {
        let (_d, m, mut l) = five();
        l.click(&s("s02"), false, false, &m);
        // Rows: `..`, s01, s02, s03, ...
        assert_eq!(l.key("down", shift(), false, &m), ListCommand::Select(3));
        l.key("down", shift(), true, &m);
        l.key("up", shift(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s02", "s03"]));
        // Past the anchor the range flips.
        l.key("up", shift(), false, &m);
        l.key("up", shift(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02"]));
        // The `..` row is not a session: the range stops there.
        assert_eq!(l.key("up", shift(), false, &m), ListCommand::None);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02"]));
        // Any plain move is a single selection again.
        l.key("down", none(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s02"]));
        assert!(!l.is_multi());
    }

    // 'Ctrl+A selects every session ...' and 'Delete removes every selected
    // session ...' (the key's half).
    #[test]
    fn ctrl_a_selects_every_session_shown() {
        let (_d, m, mut l) = five();
        assert_ne!(l.key("a", ctrl(), false, &m), ListCommand::None, "the key is used");
        let all = ids(&["s01", "s02", "s03", "s04", "s05"]);
        assert_eq!(l.selected_sessions(&m), all);
        assert_eq!(l.key("delete", none(), false, &m), ListCommand::DeleteMany(all.clone()));
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::ConnectMany(all));
        // One session is the ordinary Delete and Connect.
        l.click(&s("s02"), false, false, &m);
        assert_eq!(l.key("delete", none(), false, &m), ListCommand::Delete);
        // In the search box Ctrl+A belongs to the text.
        l.set_search_focused(true);
        assert_eq!(l.key("a", ctrl(), false, &m), ListCommand::None);
        assert!(!l.is_multi());
    }

    /// Review Focus 5.
    #[test]
    fn a_multi_selection_never_reaches_rows_the_list_no_longer_shows() {
        let (_d, mut m) = setup();
        let f = m.create_folder(None, "F", "").unwrap();
        for name in ["a", "b", "c"] {
            m.create_session(ssh(name, Some(&f.id), name, "10.0.0.1")).unwrap();
        }
        let mut list = SessionList::new(&m);
        list.open_folder(Some(f.id.clone()), &m);
        list.key("a", ctrl(), false, &m); // Ctrl+A
        assert_eq!(list.selected_sessions(&m).len(), 3);
        list.set_search("b", &m);
        let shown = list.rows(&m);
        assert!(list.selected_sessions(&m).iter().all(|id| shown.contains(&Row::Session(id.clone()))));
        assert!(list.selected_sessions(&m).len() <= 1);

        // 'Ctrl+A selects only the sessions the search shows'
        list.key("a", ctrl(), false, &m);
        assert_eq!(list.selected_sessions(&m), ids(&["b"]));
        // Leaving the search, or the folder, does not bring the old one back.
        list.clear_search(&m);
        assert!(!list.is_multi());
        list.key("a", ctrl(), false, &m);
        assert_eq!(list.selected_sessions(&m).len(), 3);
        list.go_up(&m);
        assert!(!list.is_multi());
        list.open_folder(Some(f.id.clone()), &m);
        assert_eq!(list.selected_sessions(&m), ids(&["a"]));
    }

    #[test]
    fn a_session_deleted_outside_drops_out_of_the_selection_on_refresh() {
        let (_d, mut m, mut l) = five();
        l.key("a", ctrl(), false, &m);
        // A member that is not the cursor goes: the rest stays selected.
        m.delete_session("s04").unwrap();
        l.refresh(&m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02", "s03", "s05"]));
        // The cursor's own session goes: nothing of the old selection is left.
        let cursor = match l.selected_row(&m) {
            Some(Row::Session(id)) => id,
            other => panic!("the cursor is a session, got {other:?}"),
        };
        m.delete_session(&cursor).unwrap();
        l.refresh(&m);
        let shown = l.rows(&m);
        assert!(l.selected_sessions(&m).iter().all(|id| shown.contains(&Row::Session(id.clone()))));
        assert!(!l.is_multi());
        assert!(l.selected_sessions(&m).len() <= 1);
    }

    #[test]
    fn folders_are_never_part_of_a_multi_selection() {
        let (_d, mut m, _) = five();
        m.create_session(ssh("x1", None, "x1", "10.0.0.2")).unwrap();
        m.create_session(ssh("x2", None, "x2", "10.0.0.3")).unwrap();
        // The root: folder F (the cursor), then LOCAL, x1, x2.
        let mut l = SessionList::new(&m);
        let folder = l.rows(&m)[0].clone();
        assert!(matches!(folder, Row::Folder(_)));
        l.key("a", ctrl(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["sess_local_default", "x1", "x2"]));
        assert!(!l.highlights(&folder));
        // Ctrl or Shift on a folder is a plain click on it.
        l.click(&folder, true, false, &m);
        assert_eq!(l.selected_row(&m), Some(folder.clone()));
        assert_eq!(l.selected_sessions(&m), Vec::<String>::new());
        assert!(!l.is_multi());
        l.click(&s("x1"), false, false, &m);
        l.click(&folder, false, true, &m);
        assert_eq!(l.selected_row(&m), Some(folder.clone()));
        assert!(!l.is_multi());
        // Shift+Arrow from a folder does nothing.
        assert_eq!(l.key("down", shift(), false, &m), ListCommand::None);
        assert_eq!(l.selected_row(&m), Some(folder));
    }

    // 'right-clicking outside the selection acts on that one session', and
    // which rows are drawn selected.
    #[test]
    fn a_right_click_inside_the_selection_keeps_it() {
        let (_d, m, mut l) = five();
        l.click(&s("s01"), false, false, &m);
        l.click(&s("s03"), true, false, &m);
        assert!(l.highlights(&s("s01")) && l.highlights(&s("s03")) && !l.highlights(&s("s02")));
        l.context_click(&s("s01"), &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s03"]));
        assert_eq!(l.selected_row(&m), Some(s("s01")), "the cursor moves to the clicked row");
        l.context_click(&s("s04"), &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s04"]));
        assert!(l.highlights(&s("s04")) && !l.highlights(&s("s01")));
    }

    #[test]
    fn dart_navigation_flow_j_k_enter_backspace_h_l() {
        let (_d, m, fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        // Root: FolderA then LOCAL; FolderA auto-selected.
        assert_eq!(
            l.rows(&m),
            vec![Row::Folder(fa.clone()), Row::Session("sess_local_default".into())]
        );
        assert_eq!(l.selected_row(&m), Some(Row::Folder(fa.clone())));
        // l enters FolderA.
        assert_eq!(l.key("l", none(), false, &m), ListCommand::Open(Row::Folder(fa.clone())));
        assert_eq!(l.rows(&m), vec![Row::Parent, Row::Session("s_inside_a".into())]);
        // First content row auto-selected; Enter connects.
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::Connect("s_inside_a".into()));
        // h goes back; FolderA remembered.
        assert_eq!(l.key("h", none(), false, &m), ListCommand::Up);
        assert_eq!(l.selected_row(&m), Some(Row::Folder(fa.clone())));
        // j to LOCAL, Enter connects.
        assert_eq!(l.key("j", none(), false, &m), ListCommand::Select(1));
        assert_eq!(
            l.key("enter", none(), false, &m),
            ListCommand::Connect("sess_local_default".into())
        );
        // k back to FolderA, Enter enters, Backspace leaves.
        assert_eq!(l.key("k", none(), false, &m), ListCommand::Select(0));
        l.key("enter", none(), false, &m);
        assert_eq!(l.folder(), Some(fa.as_str()));
        assert_eq!(l.key("backspace", none(), false, &m), ListCommand::Up);
        assert_eq!(l.folder(), None);
        // Backspace at the root does nothing.
        assert_eq!(l.key("backspace", none(), false, &m), ListCommand::None);
    }

    #[test]
    fn an_empty_folder_selects_the_parent_row() {
        let (_d, mut m) = setup();
        let f = m.create_folder(None, "Empty", "").unwrap();
        let mut l = SessionList::new(&m);
        l.key("l", none(), false, &m);
        assert_eq!(l.folder(), Some(f.id.as_str()));
        assert_eq!(l.selected_row(&m), Some(Row::Parent));
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::Up);
        assert_eq!(l.folder(), None);
    }

    #[test]
    fn slash_focuses_search_and_typing_keys_do_not_navigate() {
        let (_d, mut m) = setup();
        m.create_folder(None, "JavaDev", "").unwrap();
        let mut l = SessionList::new(&m);
        assert_eq!(l.key("/", none(), false, &m), ListCommand::FocusSearch);
        l.set_search_focused(true);
        l.set_search("  JAVA ", &m);
        assert_eq!(l.query(), "java");
        assert_eq!(l.rows(&m).len(), 1);
        // j/k/l/h are text while the search box has focus.
        for k in ["j", "k", "l", "h", "backspace", "delete"] {
            assert_eq!(l.key(k, none(), false, &m), ListCommand::None, "{k}");
        }
        // Escape clears, unfocuses and selects the first row; no Close.
        assert_eq!(l.key("escape", none(), false, &m), ListCommand::None);
        assert!(!l.search_focused());
        assert_eq!(l.query(), "");
        assert_eq!(l.selected(&m), Some(0));
        assert_eq!(l.rows(&m).len(), 2);
        // Now Escape closes the dialog.
        assert_eq!(l.key("escape", none(), false, &m), ListCommand::Close);
    }

    #[test]
    fn search_box_arrows_and_enter() {
        let (_d, m, _fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        l.set_search_focused(true);
        l.set_search("server", &m);
        l.key("down", none(), false, &m);
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::Connect("s_inside_a".into()));
        // Ctrl+Enter opens every session found: here the one.
        assert_eq!(l.key("enter", ctrl(), false, &m), ListCommand::Connect("s_inside_a".into()));
    }

    // Picking several sessions from the search box (2026-12-21 design).
    #[test]
    fn the_search_box_picks_sessions_with_shift_and_ctrl_keys() {
        let (_d, m, mut l) = five();
        l.set_search_focused(true);
        l.set_search("s0", &m);
        // Rows: s01 .. s05 (a search has no `..`). Shift+Down grows a range.
        assert_eq!(l.key("down", shift(), false, &m), ListCommand::Select(1));
        l.key("down", shift(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02", "s03"]));
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::ConnectMany(ids(&["s01", "s02", "s03"])));
        // Ctrl+Space takes the cursor session out; the cursor stays there.
        assert_eq!(l.key("space", ctrl(), false, &m), ListCommand::Select(2));
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02"]));
        assert_eq!(l.selected(&m), Some(2));
        assert!(!l.highlights(&s("s03")));
        assert!(l.is_cursor_only(&s("s03")));
        assert!(l.is_multi());
        // Ctrl+Down moves the cursor and keeps the picks; Ctrl+Space adds.
        assert_eq!(l.key("down", ctrl(), false, &m), ListCommand::Select(3));
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02"]));
        l.key("space", ctrl(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02", "s04"]));
        assert!(!l.is_cursor_only(&s("s04")));
        // Enter opens the picks wherever the cursor is.
        l.key("down", ctrl(), false, &m);
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::ConnectMany(ids(&["s01", "s02", "s04"])));
        // A held Ctrl+Space does not toggle again.
        assert_eq!(l.key("space", ctrl(), true, &m), ListCommand::None);
        // A plain arrow is one session again.
        l.key("up", none(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s04"]));
        assert!(!l.is_multi());
        assert!(!l.is_cursor_only(&s("s04")));
    }

    #[test]
    fn ctrl_arrows_from_one_session_keep_it_and_unpicking_all_opens_nothing() {
        let (_d, m, mut l) = five();
        l.set_search_focused(true);
        l.set_search("s0", &m);
        l.key("down", ctrl(), false, &m);
        l.key("space", ctrl(), false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02"]));
        // Taking both out leaves nothing to open.
        l.key("space", ctrl(), false, &m);
        l.key("up", ctrl(), false, &m);
        l.key("space", ctrl(), false, &m);
        assert_eq!(l.selected_sessions(&m), Vec::<String>::new());
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::None);
        // Typing starts again from row 0 alone.
        l.set_search("s0", &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01"]));
        // A Ctrl+click after keyboard picks works on the picks.
        l.key("down", ctrl(), false, &m);
        l.key("space", ctrl(), false, &m);
        l.click(&s("s05"), true, false, &m);
        assert_eq!(l.selected_sessions(&m), ids(&["s01", "s02", "s05"]));
        assert_eq!(l.selected(&m), Some(4));
    }

    #[test]
    fn ctrl_enter_opens_every_session_found_and_the_keys_skip_folders() {
        let (_d, m, mut l) = five();
        l.set_search_focused(true);
        l.set_search("s0", &m);
        let all = ids(&["s01", "s02", "s03", "s04", "s05"]);
        assert_eq!(l.key("enter", ctrl(), false, &m), ListCommand::ConnectMany(all.clone()));
        assert_eq!(l.key("enter", ctrl(), true, &m), ListCommand::None, "a held key");
        l.set_search("nothing", &m);
        assert_eq!(l.key("enter", ctrl(), false, &m), ListCommand::None);
        // The same keys work in the list.
        l.key("escape", none(), false, &m);
        assert_eq!(l.key("enter", ctrl(), false, &m), ListCommand::ConnectMany(all));

        let (_d, m, fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        l.set_search_focused(true);
        l.set_search("foldera", &m);
        assert_eq!(l.selected_row(&m), Some(Row::Folder(fa)));
        assert_eq!(l.key("space", ctrl(), false, &m), ListCommand::None);
        assert_eq!(l.key("down", shift(), false, &m), ListCommand::None);
        assert_eq!(l.key("down", ctrl(), false, &m), ListCommand::Select(1));
        assert_eq!(l.selected_sessions(&m), Vec::<String>::new());
        l.key("space", ctrl(), false, &m);
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::Connect("s_inside_a".into()));
    }

    #[test]
    fn opening_a_folder_from_search_clears_the_search() {
        let (_d, m, fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        l.set_search_focused(true);
        l.set_search("foldera", &m);
        assert_eq!(l.key("enter", none(), false, &m), ListCommand::Open(Row::Folder(fa.clone())));
        assert_eq!(l.query(), "");
        assert!(!l.search_focused());
        assert_eq!(l.folder(), Some(fa.as_str()));
    }

    #[test]
    fn search_ignores_case_and_spans_folders() {
        let (_d, m, fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        l.set_search("SERVERINFOLDER", &m);
        assert_eq!(l.rows(&m), vec![Row::Session("s_inside_a".into())]);
        l.set_search("10.0.0", &m);
        assert_eq!(l.rows(&m), vec![Row::Session("s_inside_a".into())]);
        // The folder by name, and the session whose name contains it.
        l.set_search("foldera", &m);
        assert_eq!(l.rows(&m), vec![Row::Folder(fa), Row::Session("s_inside_a".into())]);
        l.set_search("   ", &m);
        assert_eq!(l.rows(&m).len(), 2);
    }

    #[test]
    fn parent_row_only_inside_a_folder() {
        let (_d, m, _fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        assert!(!l.rows(&m).contains(&Row::Parent));
        l.key("l", none(), false, &m);
        assert_eq!(l.rows(&m)[0], Row::Parent);
        assert_eq!(l.parent_name(&m), "All Sessions (Root)");
        // Not while searching, even inside a folder.
        l.set_search("server", &m);
        assert!(!l.rows(&m).contains(&Row::Parent));
    }

    #[test]
    fn cursor_keys_clamp_and_page_by_ten() {
        let (_d, mut m) = setup();
        for i in 0..15 {
            m.create_session(ssh(&format!("s{i}"), None, &format!("S{i:02}"), "h"))
                .unwrap();
        }
        // 16 rows (LOCAL + 15).
        let mut l = SessionList::new(&m);
        assert_eq!(l.key("up", none(), false, &m), ListCommand::Select(0));
        assert_eq!(l.key("pagedown", none(), false, &m), ListCommand::Select(10));
        assert_eq!(l.key("pagedown", none(), false, &m), ListCommand::Select(15));
        assert_eq!(l.key("pageup", none(), false, &m), ListCommand::Select(5));
        assert_eq!(l.key("home", none(), false, &m), ListCommand::Select(0));
        assert_eq!(l.key("end", none(), false, &m), ListCommand::Select(15));
        assert_eq!(l.key("down", none(), false, &m), ListCommand::Select(15));
        assert_eq!(l.key("j", ctrl(), false, &m), ListCommand::None);
    }

    #[test]
    fn command_keys_follow_dart_modifiers() {
        let (_d, m, _fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        let shift = Mods { shift: true, ..Mods::default() };
        let cs = Mods { ctrl: true, shift: true, ..Mods::default() };
        let alt = Mods { alt: true, ..Mods::default() };
        let meta = Mods { meta: true, ..Mods::default() };
        assert_eq!(l.key("n", ctrl(), false, &m), ListCommand::NewSession);
        assert_eq!(l.key("n", meta, false, &m), ListCommand::NewSession);
        assert_eq!(l.key("n", cs, false, &m), ListCommand::NewFolder);
        assert_eq!(l.key("n", none(), false, &m), ListCommand::None);
        assert_eq!(l.key("d", ctrl(), false, &m), ListCommand::Duplicate);
        assert_eq!(l.key("d", cs, false, &m), ListCommand::None);
        assert_eq!(l.key("c", ctrl(), false, &m), ListCommand::Copy);
        assert_eq!(l.key("x", ctrl(), false, &m), ListCommand::Cut);
        assert_eq!(l.key("v", ctrl(), false, &m), ListCommand::Paste);
        assert_eq!(l.key("delete", none(), false, &m), ListCommand::Delete);
        assert_eq!(l.key("delete", shift, false, &m), ListCommand::None);
        assert_eq!(l.key("enter", alt, false, &m), ListCommand::Properties);
        assert_eq!(l.key("f", ctrl(), false, &m), ListCommand::FocusSearch);
        assert_eq!(l.key("/", none(), false, &m), ListCommand::FocusSearch);
        assert_eq!(l.key("/", ctrl(), false, &m), ListCommand::None);
    }

    #[test]
    fn column_values_match_the_dart_table() {
        let (_d, mut m) = setup();
        let f = m.create_folder(None, "Prod", "all prod").unwrap();
        let mut jump = ssh("jump", None, "Jump", "j.example.com");
        jump.port = 2200;
        jump.username = "root".into();
        jump.description = "bastion".into();
        m.create_session(jump).unwrap();
        let mut via = ssh("via", None, "Via", "10.1.1.1");
        via.jump_host_mode = JumpHostMode::ExistingSession;
        via.jump_session_id = Some("jump".into());
        m.create_session(via).unwrap();
        let mut custom = ssh("cust", None, "Custom", "10.1.1.2");
        custom.jump_host_mode = JumpHostMode::CustomJumpHost;
        m.create_session(custom).unwrap();
        let mut gone = ssh("gone", None, "Gone", "10.1.1.3");
        gone.jump_host_mode = JumpHostMode::ExistingSession;
        gone.jump_session_id = Some("nope".into());
        m.create_session(gone).unwrap();

        let cv = |id: &str| column_values(&Row::Session(id.into()), &m);
        assert_eq!(
            cv("jump")[..7],
            ["Jump", "j.example.com", "root", "SSH", "2200", "Direct", "bastion"]
        );
        assert_eq!(cv("jump")[7], format_date(m.session("jump").unwrap().modified_at));
        assert_eq!(cv("via")[5], "Via: Jump");
        assert_eq!(cv("cust")[5], "Via: -");
        assert_eq!(cv("gone")[5], "Via: Unknown");
        assert_eq!(
            cv("sess_local_default")[..6],
            ["LOCAL", "-", "-", "LOCAL", "-", "Direct"]
        );
        let fv = column_values(&Row::Folder(f.id.clone()), &m);
        assert_eq!(fv[..7], ["Prod", "-", "-", "-", "-", "-", "all prod"]);
        assert_eq!(column_values(&Row::Parent, &m)[0], "..");
        assert_eq!(COLUMNS[2], "User Name");
    }

    #[test]
    fn typing_in_search_selects_row_zero_or_nothing() {
        let (_d, mut m) = setup();
        for i in 0..5 {
            m.create_session(ssh(&format!("s{i}"), None, &format!("Srv{i}"), "h")).unwrap();
        }
        let mut l = SessionList::new(&m);
        l.key("j", none(), false, &m);
        l.key("j", none(), false, &m);
        l.key("j", none(), false, &m);
        assert_eq!(l.selected(&m), Some(3));
        m.create_session(ssh("x", None, "Srv10", "h")).unwrap();
        l.set_search("srv1", &m);
        assert_eq!(l.rows(&m).len(), 2);
        assert_eq!(l.selected(&m), Some(0));
        l.set_search("nomatch", &m);
        assert_eq!(l.selected(&m), None);
        assert_eq!(l.selected_row(&m), None);
        l.clear_search(&m);
        assert_eq!(l.selected(&m), Some(0));
    }

    #[test]
    fn refresh_keeps_the_selected_row_by_identity() {
        let (_d, mut m) = setup();
        for i in 0..4 {
            m.create_session(ssh(&format!("s{i}"), None, &format!("Srv{i}"), "h")).unwrap();
        }
        let mut l = SessionList::new(&m);
        l.select_row(&Row::Session("s2".into()), &m);
        let before = l.selected(&m).unwrap();
        m.delete_session("s0").unwrap();
        l.refresh(&m);
        assert_eq!(l.selected_row(&m), Some(Row::Session("s2".into())));
        assert_eq!(l.selected(&m), Some(before - 1));
        m.delete_session("s2").unwrap();
        l.refresh(&m);
        assert_eq!(l.selected(&m), Some(0));
    }

    #[test]
    fn key_repeats_only_move_the_cursor() {
        let (_d, m, _fa) = with_folder_a();
        let mut l = SessionList::new(&m);
        assert_eq!(l.key("enter", none(), true, &m), ListCommand::None);
        assert_eq!(l.key("escape", none(), true, &m), ListCommand::None);
        assert_eq!(l.key("delete", none(), true, &m), ListCommand::None);
        assert_eq!(l.key("n", ctrl(), true, &m), ListCommand::None);
        assert_eq!(l.key("/", none(), true, &m), ListCommand::None);
        assert_eq!(l.key("home", none(), true, &m), ListCommand::None);
        assert_eq!(l.key("down", none(), true, &m), ListCommand::Select(1));
        assert_eq!(l.key("k", none(), true, &m), ListCommand::Select(0));
        l.set_search_focused(true);
        assert_eq!(l.key("down", none(), true, &m), ListCommand::Select(1));
        assert_eq!(l.key("enter", none(), true, &m), ListCommand::None);
    }

    #[test]
    fn dates_are_zero_padded() {
        assert_eq!(format_date(now()), "2026-03-07 09:05");
    }
}
