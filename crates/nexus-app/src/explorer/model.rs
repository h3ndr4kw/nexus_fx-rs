//! What the File Explorer page keeps for a tab and its two panes, and
//! the texts and sizes worked out from it. No drawing here.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{Entity, ScrollHandle, SharedString, Subscription, Task};
use gpui_component::input::InputState;
use nexus_core::connection::ssh::SshAuth;
use nexus_core::files::{
    Density, ExplorerFont, FileEntry, IconTheme, NodeTarget, PaneState, SortKey, StatusBarStyle, format_size, local_parent, remote_parent,
};
use nexus_core::settings::Settings;

/// The left pane or the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

/// The `file_explorer_*` settings the page draws by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefs {
    pub density: Density,
    pub font: ExplorerFont,
    pub icons: IconTheme,
    pub status: StatusBarStyle,
    pub sort: (SortKey, bool),
    pub archive: nexus_core::files::archive::ArchiveFormat,
}

impl Prefs {
    pub fn read(settings: &Settings) -> Prefs {
        Prefs {
            density: settings.explorer_density(),
            font: settings.explorer_font(),
            icons: settings.explorer_icons(),
            status: settings.explorer_status_bar(),
            sort: settings.explorer_sort(),
            archive: nexus_core::files::archive::ArchiveFormat::from_name(&settings.file_explorer_archive_format),
        }
    }

    pub fn write(&self, settings: &mut Settings) {
        settings.set_explorer_density(self.density);
        settings.set_explorer_font(self.font);
        settings.set_explorer_icons(self.icons);
        settings.set_explorer_status_bar(self.status);
        settings.set_explorer_sort(self.sort.0, self.sort.1);
        settings.file_explorer_archive_format = self.archive.name().to_string();
    }
}

/// One pane: where it points, what it lists, and how it is being loaded.
pub struct Pane {
    pub target: NodeTarget,
    pub path: String,
    pub state: PaneState,
    pub loading: bool,
    pub error: Option<SharedString>,
    /// Counts the loads begun. A listing that comes back for an earlier
    /// one is dropped: the pane has moved on.
    pub seq: u64,
    /// The load under way. Replacing it stops the old one.
    pub load: Option<Task<()>>,
    /// Its folders are counted for the Size column: they are on a disk of
    /// this computer.
    pub sized: bool,
    /// An operation on this folder's files is under way.
    pub busy: bool,
    /// The name the cursor goes to when the listing of this number comes.
    pub focus_name: Option<(u64, String)>,
    /// The first listing of a node says `Connected to ...` when it comes.
    pub announce: bool,
    /// The first row drawn. Only the rows in sight are drawn: a folder
    /// may hold tens of thousands.
    pub top: usize,
    /// The height of the list, known once it was drawn.
    pub body_height: Rc<Cell<f32>>,
    pub crumb_scroll: ScrollHandle,
    /// The row last clicked and when: a second click within half a second
    /// opens it.
    pub last_click: Option<(usize, Instant)>,
    pub filter_input: Entity<InputState>,
    pub _filter_changes: Subscription,
}

impl Pane {
    pub fn is_remote(&self) -> bool {
        !self.target.is_local()
    }

    /// The folder above this one; a root has none.
    pub fn parent(&self) -> Option<String> {
        if self.target.is_local() {
            return local_parent(&self.path);
        }
        let parent = remote_parent(&self.path);
        (parent != self.path).then_some(parent)
    }

    /// What the body shows: loading (only over an empty list), then the
    /// error, then the list.
    pub fn body(&self) -> Body {
        if self.loading && self.state.is_empty() {
            Body::Loading
        } else if self.error.is_some() {
            Body::Error
        } else {
            Body::List
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Loading,
    Error,
    List,
}

/// One tab: two panes, of which one is the active one.
pub struct Tab {
    pub id: u64,
    pub panes: [Pane; 2],
    pub active: Side,
    pub dual: bool,
    /// The left pane's share of the width.
    pub share: f32,
    /// What the tab is named after (Dart's `rightTarget`): the right pane's
    /// node, and also whatever node was last picked for the left pane.
    pub named_for: NodeTarget,
    /// The terminals that can stand in place of one pane.
    pub cli: crate::explorer::cli::Cli,
}

impl Tab {
    pub fn pane(&self, side: Side) -> &Pane {
        &self.panes[side.index()]
    }

    pub fn pane_mut(&mut self, side: Side) -> &mut Pane {
        &mut self.panes[side.index()]
    }

    pub fn active_pane(&self) -> &Pane {
        self.pane(self.active)
    }
}

/// Dart's `target.label`: this computer is `Local Filesystem` there.
pub fn long_label(target: &NodeTarget) -> &str {
    if target.is_local() { "Local Filesystem" } else { target.label() }
}

/// The first row to draw so that row `cursor` is in sight, moving the
/// list no further than it must: `rows` whole rows fit.
pub fn top_for(top: usize, cursor: Option<usize>, rows: usize, count: usize) -> usize {
    let rows = rows.max(1);
    let last_top = count.saturating_sub(rows);
    let top = top.min(last_top);
    match cursor {
        Some(c) if c < top => c,
        Some(c) if c >= top + rows => (c + 1 - rows).min(last_top),
        _ => top,
    }
}

/// The name of a tab.
pub fn tab_label(target: &NodeTarget) -> String {
    if target.is_local() { "Local Explorer".to_string() } else { format!("SFTP: {}", target.label()) }
}

/// The text of the source selector: `SFTP: lab`, `Local Drive (C)` for a
/// local path with a drive letter, or `Local`.
pub fn source_label(target: &NodeTarget, path: &str) -> String {
    if !target.is_local() {
        return format!("SFTP: {}", target.label());
    }
    let b = path.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        format!("Local Drive ({})", (b[0] as char).to_ascii_uppercase())
    } else {
        "Local".to_string()
    }
}

/// `_idleStatusText`: what the status bar says when nothing happened.
pub fn idle_status(pane: &Pane, style: StatusBarStyle) -> String {
    if style == StatusBarStyle::Minimal {
        return "Ready".to_string();
    }
    let entries: Vec<&FileEntry> = pane.state.shown().iter().filter(|e| !e.is_parent()).collect();
    let n = entries.len();
    let mut parts = vec![long_label(&pane.target).to_string(), format!("{n} item{}", if n == 1 { "" } else { "s" })];
    if pane.state.selected_count() > 0 {
        let selected: Vec<&&FileEntry> = entries.iter().filter(|e| pane.state.is_selected(e)).collect();
        let bytes: u64 = selected.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
        parts.push(format!("{} selected", selected.len()));
        if bytes > 0 {
            parts.push(format_size(bytes));
        }
    }
    parts.join("  ·  ")
}

/// How many rows the wheel moves the cursor, from Flutter's `dy` (down is
/// positive): a row for every 80 px begun, five at the most.
pub fn wheel_rows(dy: f32) -> i64 {
    if dy > 0.0 {
        ((dy / 80.0).ceil() as i64).clamp(1, 5)
    } else if dy < 0.0 {
        ((dy / 80.0).floor() as i64).clamp(-5, -1)
    } else {
        0
    }
}

/// The handle between two panes.
pub const DIVIDER_WIDTH: f32 = 5.0;

/// The widths of two panes in `width`: what both share, the least one
/// may have, and the left one's.
pub fn dual_widths(width: f32, share: f32) -> (f32, f32, f32) {
    let total = (width - DIVIDER_WIDTH).max(0.0);
    let min = (total / 2.0).min(420.0);
    let left = (total * share).clamp(min, (total - min).max(min));
    (total, min, left)
}

/// The share after the handle was dragged: `accumulated` is the left
/// width the drag began with plus every move since, not clamped, so the
/// pointer and the handle meet again when it comes back.
pub fn share_after_drag(accumulated: f32, total: f32, min: f32) -> f32 {
    if total <= 0.0 {
        return 0.5;
    }
    accumulated.clamp(min, (total - min).max(min)) / total
}

/// The widths of the columns beside the name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    pub modified: f32,
    /// The Type column; a narrow pane has none, so that names can be read.
    pub kind: Option<f32>,
    pub size: f32,
}

/// The columns of a pane as wide as `pane_width`.
pub fn columns(density: Density, pane_width: f32) -> Columns {
    /// The edges of the pane and of a row, the tick and the icon.
    const BESIDE: f32 = 72.0;
    const LEAST_NAME: f32 = 150.0;
    // `1023 KB` is the longest size; Dart's column is 80 (95) wide.
    let (size, modified) = if density == Density::Large { (80.0, 130.0) } else { (68.0, 110.0) };
    let kind = (pane_width * 0.22).clamp(110.0, 180.0);
    let name = pane_width - BESIDE - modified - size - kind;
    Columns { modified, kind: (name >= LEAST_NAME).then_some(kind), size }
}

/// The edges of a pane, and the gap before its source button.
pub const HEADER_EDGES: f32 = 24.0;
/// What `New Folder` takes beside its icon, in the wider of the two fonts.
pub const NEW_FOLDER_LABEL: f32 = 86.0;

/// How the header of a pane shares its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeaderRoom {
    /// `New Folder` is written beside its icon.
    pub label: bool,
    /// The most that the source button may take.
    pub source: f32,
}

/// The header of a pane as wide as `pane_width`, in which the buttons that are
/// an icon only take `buttons`.
pub fn header_room(pane_width: f32, buttons: f32) -> HeaderRoom {
    /// The path has more than its least where there is room for it.
    const LEAST_PATH: f32 = 84.0;
    const GOOD_PATH: f32 = 142.0;
    /// What the path and the source button want before a word is written out.
    const BEFORE_LABEL: f32 = 340.0;
    let icons_only = pane_width - HEADER_EDGES - buttons;
    let label = icons_only - NEW_FOLDER_LABEL >= BEFORE_LABEL;
    let room = if label { icons_only - NEW_FOLDER_LABEL } else { icons_only };
    let source = (room - GOOD_PATH).max((room - LEAST_PATH).min(120.0)).max(40.0);
    HeaderRoom { label, source }
}

/// The rows of `pane` that are drawn: those that fit, and the one cut by
/// the bottom edge.
pub fn rows_in_sight(pane: &Pane, row_height: f32) -> std::ops::Range<usize> {
    let count = pane.state.shown().len();
    let fit = (pane.body_height.get() / row_height).floor() as usize;
    let top = top_for(pane.top, None, fit, count);
    top..(top + fit.max(1) + 1).min(count)
}

/// The password a node logs in with, for the credentials dialog to
/// start from. Never shown but in its hidden field.
pub fn stored_password(target: &NodeTarget) -> String {
    match target.endpoint().map(|e| &e.auth) {
        Some(SshAuth::Password(password)) | Some(SshAuth::Key { password, .. }) => password.clone(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_tab_and_a_source_are_named_after_their_node() {
        let lab = NodeTarget::custom("10.0.0.5", None, "", "", Path::new("h"));
        assert_eq!(tab_label(&NodeTarget::Local), "Local Explorer");
        assert_eq!(tab_label(&lab), "SFTP: SSH (10.0.0.5)");
        assert_eq!(source_label(&lab, "/home"), "SFTP: SSH (10.0.0.5)");
        assert_eq!(source_label(&NodeTarget::Local, r"c:\Users"), "Local Drive (C)");
        assert_eq!(source_label(&NodeTarget::Local, r"D:\"), "Local Drive (D)");
        assert_eq!(source_label(&NodeTarget::Local, "/home/me"), "Local");
        assert_eq!(source_label(&NodeTarget::Local, r"\\server\share"), "Local");
    }

    #[test]
    fn the_wheel_moves_a_row_for_every_80_px_begun_and_five_at_most() {
        assert_eq!(wheel_rows(0.0), 0);
        assert_eq!(wheel_rows(1.0), 1);
        assert_eq!(wheel_rows(80.0), 1);
        assert_eq!(wheel_rows(81.0), 2);
        assert_eq!(wheel_rows(100_000.0), 5);
        assert_eq!(wheel_rows(-1.0), -1);
        assert_eq!(wheel_rows(-80.0), -1);
        assert_eq!(wheel_rows(-81.0), -2);
        assert_eq!(wheel_rows(-100_000.0), -5);
    }

    #[test]
    fn two_panes_share_the_width_less_the_handle_and_keep_a_least_width() {
        // 1205 wide: 1200 to share, at least 420 each.
        assert_eq!(dual_widths(1205.0, 0.5), (1200.0, 420.0, 600.0));
        assert_eq!(dual_widths(1205.0, 0.1), (1200.0, 420.0, 420.0));
        assert_eq!(dual_widths(1205.0, 0.9), (1200.0, 420.0, 780.0));
        // Too narrow for two times 420: half each, whatever the share.
        assert_eq!(dual_widths(605.0, 0.9), (600.0, 300.0, 300.0));
        assert_eq!(dual_widths(0.0, 0.5), (0.0, 0.0, 0.0));
        // The drag: not clamped while it runs, clamped when it is read.
        assert_eq!(share_after_drag(700.0, 1200.0, 420.0), 700.0 / 1200.0);
        assert_eq!(share_after_drag(100.0, 1200.0, 420.0), 0.35);
        assert_eq!(share_after_drag(5000.0, 1200.0, 420.0), 0.65);
        assert_eq!(share_after_drag(10.0, 0.0, 0.0), 0.5);
    }

    #[test]
    fn the_list_moves_only_as_far_as_the_cursor_needs() {
        // 10 rows fit, 100 entries.
        assert_eq!(top_for(0, Some(5), 10, 100), 0);
        assert_eq!(top_for(0, Some(10), 10, 100), 1);
        assert_eq!(top_for(20, Some(3), 10, 100), 3);
        assert_eq!(top_for(20, Some(25), 10, 100), 20);
        assert_eq!(top_for(20, Some(99), 10, 100), 90);
        assert_eq!(top_for(20, None, 10, 100), 20);
        // The list got shorter: no empty space below the last row.
        assert_eq!(top_for(95, None, 10, 30), 20);
        assert_eq!(top_for(5, Some(2), 10, 4), 0);
        assert_eq!(top_for(0, Some(3), 0, 10), 3);
    }

    #[test]
    fn the_columns_are_wider_at_the_large_density() {
        let widths = |density| {
            let c = columns(density, 1000.0);
            (c.size, c.modified)
        };
        assert_eq!(widths(Density::Compact), (68.0, 110.0));
        assert_eq!(widths(Density::Standard), (68.0, 110.0));
        assert_eq!(widths(Density::Large), (80.0, 130.0));
    }

    #[test]
    fn the_type_goes_when_the_name_would_have_too_little_room() {
        let kind = |width| columns(Density::Standard, width).kind.map(f32::round);
        // Two panes in a window 1166 wide, and in one that fills a screen:
        // there "Application extension" fits in the monospace font (159).
        assert_eq!(kind(567.0), Some(125.0));
        assert_eq!(kind(760.0), Some(167.0));
        assert_eq!(kind(2000.0), Some(180.0), "no wider than the longest names need");
        // The least a pane may have.
        assert_eq!(kind(420.0), None);
        assert_eq!(kind(0.0), None);
        // The name has 150 px at least wherever there is a type.
        for width in 0..1500 {
            let c = columns(Density::Large, width as f32);
            if let Some(kind) = c.kind {
                assert!(width as f32 - kind - c.modified - c.size - 52.0 >= 150.0, "{width}");
            }
        }
    }

    #[test]
    fn new_folder_is_written_out_only_where_the_path_keeps_its_room() {
        // Five buttons, as while no terminal is shown.
        let room = |width| header_room(width, 160.0);
        // Two panes in a window that fills a screen, and one pane alone.
        assert!(room(760.0).label && room(1500.0).label);
        // Two panes in a window 1166 wide, and in the smallest window.
        assert!(!room(567.0).label && !room(390.0).label);
        // `Local (C:)` can be read in the smallest window too.
        assert_eq!(room(390.0).source, 120.0);
        // The path has 84 px at least, wherever a pane can be that narrow.
        for width in 370..2000 {
            let HeaderRoom { label, source } = room(width as f32);
            let path = width as f32 - HEADER_EDGES - 160.0 - if label { NEW_FOLDER_LABEL } else { 0.0 } - source;
            assert!(path >= 84.0, "{width}: {path}");
            assert!(source >= 40.0, "{width}: {source}");
        }
    }
}
