//! The Sessions dialog's menus: the three right-click menus and the toolbar
//! `New` button (`sessions_screen.dart` `_showFolderContextMenu`,
//! `_showSessionContextMenu`, `_showEmptyAreaContextMenu`, `_buildToolbar`,
//! commit 313ba7f).

use crate::assets::IconName;
use crate::theme::palette::Rgba8;

/// What was right-clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    Folder,
    Session,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEntryKind {
    OpenFolder,
    NewSessionHere,
    NewSubfolder,
    Connect,
    OpenInFileExplorer,
    Duplicate,
    Cut,
    Copy,
    Paste,
    RenameProperties,
    Properties,
    Delete,
    NewSession,
    NewFolder,
    ImportOpenSsh,
    ImportPutty,
    Divider,
}

impl MenuEntryKind {
    /// The Dart label, shortcut hint included.
    pub fn label(self) -> &'static str {
        match self {
            MenuEntryKind::OpenFolder => "Open Folder",
            MenuEntryKind::NewSessionHere => "New Session Here",
            MenuEntryKind::NewSubfolder => "New Subfolder",
            MenuEntryKind::Connect => "Connect",
            MenuEntryKind::OpenInFileExplorer => "Open in File Explorer",
            MenuEntryKind::Duplicate => "Duplicate (Ctrl+D)",
            MenuEntryKind::Cut => "Cut (Ctrl+X)",
            MenuEntryKind::Copy => "Copy (Ctrl+C)",
            MenuEntryKind::Paste => "Paste (Ctrl+V)",
            MenuEntryKind::RenameProperties => "Rename / Properties",
            MenuEntryKind::Properties => "Properties (Alt+Enter)",
            MenuEntryKind::Delete => "Delete",
            MenuEntryKind::NewSession => "New Session (Ctrl+N)",
            MenuEntryKind::NewFolder => "New Folder (Ctrl+Shift+N)",
            MenuEntryKind::ImportOpenSsh => "Import from OpenSSH config...",
            MenuEntryKind::ImportPutty => "Import from PuTTY...",
            MenuEntryKind::Divider => "---",
        }
    }

    pub fn icon(self) -> Option<IconName> {
        Some(match self {
            MenuEntryKind::OpenFolder => IconName::FolderOpen,
            MenuEntryKind::NewSessionHere | MenuEntryKind::NewSession => IconName::Add,
            MenuEntryKind::NewSubfolder | MenuEntryKind::NewFolder => IconName::CreateNewFolderOutlined,
            MenuEntryKind::Connect => IconName::PlayArrow,
            MenuEntryKind::OpenInFileExplorer => IconName::FolderShared,
            MenuEntryKind::Duplicate => IconName::FileCopyOutlined,
            MenuEntryKind::Cut => IconName::ContentCut,
            MenuEntryKind::Copy => IconName::CopyOutlined,
            MenuEntryKind::Paste => IconName::PasteOutlined,
            MenuEntryKind::RenameProperties => IconName::Edit,
            MenuEntryKind::Properties => IconName::Tune,
            MenuEntryKind::Delete => IconName::DeleteOutline,
            MenuEntryKind::ImportOpenSsh | MenuEntryKind::ImportPutty => IconName::DownloadOutlined,
            MenuEntryKind::Divider => return None,
        })
    }
}

/// `Color(0xFFFFCA28)`, the folder icon colour.
pub const FOLDER_YELLOW: Rgba8 = Rgba8::hex(0xFFCA28);

/// The items of a right-click menu, in Dart's order. The empty-area menu
/// shows Paste only while something is on the clipboard.
pub fn menu_for(target: MenuTarget, has_clipboard: bool) -> Vec<MenuEntryKind> {
    use MenuEntryKind::*;
    match target {
        MenuTarget::Folder => vec![OpenFolder, NewSessionHere, NewSubfolder, Divider, Cut, Copy, Divider, RenameProperties, Delete],
        MenuTarget::Session => vec![Connect, OpenInFileExplorer, Duplicate, Divider, Cut, Copy, Divider, Properties, Delete],
        MenuTarget::Empty => {
            let mut items = vec![NewSession, NewFolder];
            if has_clipboard {
                items.extend([Divider, Paste]);
            }
            items
        }
    }
}

/// The toolbar `New` button's menu. Import from PuTTY is Windows only
/// (`PuttySessionsReader.supported`).
pub fn new_menu() -> Vec<MenuEntryKind> {
    use MenuEntryKind::*;
    let mut items = vec![NewSession, NewFolder, Divider, ImportOpenSsh];
    if cfg!(windows) {
        items.push(ImportPutty);
    }
    items
}

/// Whether the entry's action exists yet. The Properties dialog (Task 15)
/// and tabs (Task 18) are not built, and session import is not part of
/// Stage 1B; their entries are left out rather than shown doing nothing.
pub fn is_wired(kind: MenuEntryKind) -> bool {
    use MenuEntryKind::*;
    match kind {
        // TODO(Task 15): New Session and Properties open the Properties dialog.
        NewSession | NewSessionHere | Properties | RenameProperties => false,
        // TODO(Task 18): Connect opens a tab; File Explorer follows the file page.
        Connect | OpenInFileExplorer => false,
        // Session import (OpenSSH config, PuTTY) is outside Stage 1B.
        ImportOpenSsh | ImportPutty => false,
        _ => true,
    }
}

/// `entries` without the unwired ones, and without the dividers that
/// leaves at either end or doubled. Tasks 15 and 18 only widen `is_wired`.
pub fn wired_only(entries: Vec<MenuEntryKind>) -> Vec<MenuEntryKind> {
    let mut out: Vec<MenuEntryKind> = Vec::new();
    for kind in entries.into_iter().filter(|k| is_wired(*k)) {
        if kind == MenuEntryKind::Divider && out.last().is_none_or(|l| *l == MenuEntryKind::Divider) {
            continue;
        }
        out.push(kind);
    }
    if out.last() == Some(&MenuEntryKind::Divider) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[MenuEntryKind]) -> Vec<&'static str> {
        items.iter().map(|k| k.label()).collect()
    }

    #[test]
    fn menu_items_match_dart() {
        assert_eq!(
            labels(&menu_for(MenuTarget::Folder, false)),
            [
                "Open Folder",
                "New Session Here",
                "New Subfolder",
                "---",
                "Cut (Ctrl+X)",
                "Copy (Ctrl+C)",
                "---",
                "Rename / Properties",
                "Delete"
            ]
        );
        assert_eq!(
            labels(&menu_for(MenuTarget::Session, true)),
            [
                "Connect",
                "Open in File Explorer",
                "Duplicate (Ctrl+D)",
                "---",
                "Cut (Ctrl+X)",
                "Copy (Ctrl+C)",
                "---",
                "Properties (Alt+Enter)",
                "Delete"
            ]
        );
        assert_eq!(labels(&menu_for(MenuTarget::Empty, false)), ["New Session (Ctrl+N)", "New Folder (Ctrl+Shift+N)"]);
        assert_eq!(
            labels(&menu_for(MenuTarget::Empty, true)),
            ["New Session (Ctrl+N)", "New Folder (Ctrl+Shift+N)", "---", "Paste (Ctrl+V)"]
        );
        assert_eq!(&labels(&new_menu())[..4], ["New Session (Ctrl+N)", "New Folder (Ctrl+Shift+N)", "---", "Import from OpenSSH config..."]);
    }

    #[test]
    fn unwired_entries_are_left_out_with_their_dividers() {
        use MenuEntryKind::*;
        assert_eq!(
            wired_only(menu_for(MenuTarget::Folder, false)),
            [OpenFolder, NewSubfolder, Divider, Cut, Copy, Divider, Delete]
        );
        assert_eq!(wired_only(menu_for(MenuTarget::Session, false)), [Duplicate, Divider, Cut, Copy, Divider, Delete]);
        assert_eq!(wired_only(menu_for(MenuTarget::Empty, true)), [NewFolder, Divider, Paste]);
        assert_eq!(wired_only(new_menu()), [NewFolder]);
    }
}
