//! The list behind the Sessions dialog: rows, selection, and the keyboard
//! map of `sessions_screen.dart` `_handleKeyEvent` (commit 313ba7f).
//!
//! Keys are gpui key names ("escape", "down", "j", "n", ...). Ctrl and Meta
//! both count as Ctrl, as in Dart.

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
    NewSession,
    NewFolder,
    Duplicate,
    Copy,
    Cut,
    Paste,
    Delete,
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

    /// The search text changed (`onChanged`): select row 0, or nothing when
    /// there are no results.
    pub fn set_search(&mut self, text: &str, m: &SessionManager) {
        self.query = text.trim().to_lowercase();
        self.selected = self.rows(m).into_iter().next();
    }

    /// The search box's clear button (and Escape): empty the query, select
    /// row 0 if there is one.
    pub fn clear_search(&mut self, m: &SessionManager) {
        self.query.clear();
        if let Some(first) = self.rows(m).into_iter().next() {
            self.selected = Some(first);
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
            self.selected = self.rows(m).into_iter().next();
        }
    }

    /// Select a row by identity (after create or paste), if it is visible.
    pub fn select_row(&mut self, row: &Row, m: &SessionManager) {
        if self.rows(m).contains(row) {
            self.selected = Some(row.clone());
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
            self.selected = None;
            return ListCommand::None;
        }
        let i = index.min(rows.len() - 1);
        self.selected = Some(rows[i].clone());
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
        self.selected = target.map(|i| rows[i].clone());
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
            Row::Session(id) => ListCommand::Connect(id),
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
            "d" if ctrl && !shift && !alt => ListCommand::Duplicate,
            "c" if ctrl && !shift && !alt => ListCommand::Copy,
            "x" if ctrl && !shift && !alt => ListCommand::Cut,
            "v" if ctrl && !shift && !alt => ListCommand::Paste,
            "delete" if plain => ListCommand::Delete,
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
        assert_eq!(l.key("enter", ctrl(), false, &m), ListCommand::None);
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
