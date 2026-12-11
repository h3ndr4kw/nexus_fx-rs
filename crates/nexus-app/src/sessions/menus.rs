//! The Sessions dialog's menus: the three right-click menus and the toolbar
//! `New` button (`sessions_screen.dart` `_showFolderContextMenu`,
//! `_showSessionContextMenu`, `_showEmptyAreaContextMenu`, `_buildToolbar`,
//! commit b9040a3).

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
    ChangeCredentials,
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
    /// The Dart label of a right-click menu row; the shortcut has its own
    /// column ([`MenuEntryKind::shortcut`]).
    pub fn label(self) -> &'static str {
        match self {
            MenuEntryKind::OpenFolder => "Open Folder",
            MenuEntryKind::NewSessionHere => "New Session Here",
            MenuEntryKind::NewSubfolder => "New Subfolder",
            MenuEntryKind::Connect => "Connect",
            MenuEntryKind::OpenInFileExplorer => "Open in File Explorer",
            MenuEntryKind::Duplicate => "Duplicate",
            MenuEntryKind::Cut => "Cut",
            MenuEntryKind::Copy => "Copy",
            MenuEntryKind::Paste => "Paste",
            MenuEntryKind::ChangeCredentials => "Change Credentials...",
            MenuEntryKind::RenameProperties => "Rename / Properties",
            MenuEntryKind::Properties => "Properties",
            MenuEntryKind::Delete => "Delete",
            MenuEntryKind::NewSession => "New Session",
            MenuEntryKind::NewFolder => "New Folder",
            MenuEntryKind::ImportOpenSsh => "Import from OpenSSH config...",
            MenuEntryKind::ImportPutty => "Import from PuTTY...",
            MenuEntryKind::Divider => "---",
        }
    }

    /// The shortcut shown right-aligned in a right-click menu.
    pub fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            MenuEntryKind::OpenFolder | MenuEntryKind::Connect => "Enter",
            MenuEntryKind::Duplicate => "Ctrl+D",
            MenuEntryKind::Cut => "Ctrl+X",
            MenuEntryKind::Copy => "Ctrl+C",
            MenuEntryKind::Paste => "Ctrl+V",
            MenuEntryKind::RenameProperties | MenuEntryKind::Properties => "Alt+Enter",
            MenuEntryKind::Delete => "Del",
            MenuEntryKind::NewSession => "Ctrl+N",
            MenuEntryKind::NewFolder => "Ctrl+Shift+N",
            _ => return None,
        })
    }

    /// Works on one item only: disabled while several sessions are selected
    /// (`enabled: single`).
    pub fn single_only(self) -> bool {
        matches!(
            self,
            MenuEntryKind::OpenInFileExplorer
                | MenuEntryKind::Duplicate
                | MenuEntryKind::Cut
                | MenuEntryKind::Copy
                | MenuEntryKind::Properties
        )
    }

    /// Destructive: drawn in the error colour (`labelColor: statusError`).
    pub fn is_danger(self) -> bool {
        self == MenuEntryKind::Delete
    }

    /// The label in the toolbar `New` menu, a Material menu that keeps the
    /// shortcut in the text.
    pub fn toolbar_label(self) -> &'static str {
        match self {
            MenuEntryKind::NewSession => "New Session (Ctrl+N)",
            MenuEntryKind::NewFolder => "New Folder (Ctrl+Shift+N)",
            other => other.label(),
        }
    }

    /// The icon in the toolbar `New` menu; right-click menus have none.
    pub fn toolbar_icon(self) -> Option<IconName> {
        Some(match self {
            MenuEntryKind::NewSession => IconName::Add,
            MenuEntryKind::NewFolder => IconName::CreateNewFolderOutlined,
            MenuEntryKind::ImportOpenSsh | MenuEntryKind::ImportPutty => IconName::DownloadOutlined,
            _ => return None,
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
        MenuTarget::Folder => vec![
            OpenFolder,
            NewSessionHere,
            NewSubfolder,
            Divider,
            Cut,
            Copy,
            Divider,
            ChangeCredentials,
            RenameProperties,
            Divider,
            Delete,
        ],
        MenuTarget::Session => {
            vec![Connect, OpenInFileExplorer, Duplicate, Divider, Cut, Copy, Divider, Properties, Divider, Delete]
        }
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

/// Whether the entry's action exists yet. Open in File Explorer waits for the
/// File Explorer page, and session import is not part of Stage 1B; their
/// entries are left out rather than shown doing nothing.
pub fn is_wired(kind: MenuEntryKind) -> bool {
    use MenuEntryKind::*;
    match kind {
        // File Explorer follows the file page.
        OpenInFileExplorer => false,
        // Session import (OpenSSH config, PuTTY) is outside Stage 1B.
        ImportOpenSsh | ImportPutty => false,
        _ => true,
    }
}

/// `entries` without the unwired ones, and without the dividers that
/// leaves at either end or doubled. Later tasks only widen `is_wired`.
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

    // 'the menu of a multi-selection offers Connect and Delete for all, and
    // nothing single'
    #[test]
    fn only_connect_and_delete_work_on_several_sessions() {
        use MenuEntryKind::*;
        for kind in [OpenInFileExplorer, Duplicate, Cut, Copy, Properties] {
            assert!(kind.single_only(), "{kind:?}");
        }
        for kind in [Connect, Delete, Paste, NewSession, NewFolder] {
            assert!(!kind.single_only(), "{kind:?}");
        }
    }

    fn labels(items: &[MenuEntryKind]) -> Vec<&'static str> {
        items.iter().map(|k| k.label()).collect()
    }

    /// Label and shortcut of each row; a divider is `("---", None)`.
    fn rows(items: &[MenuEntryKind]) -> Vec<(&'static str, Option<&'static str>)> {
        items.iter().map(|k| (k.label(), k.shortcut())).collect()
    }

    #[test]
    fn delete_is_a_danger_item() {
        for target in [MenuTarget::Folder, MenuTarget::Session, MenuTarget::Empty] {
            for kind in menu_for(target, true) {
                assert_eq!(kind.is_danger(), kind == MenuEntryKind::Delete, "{kind:?}");
            }
        }
    }

    #[test]
    fn change_credentials_is_offered_on_a_folder() {
        assert!(is_wired(MenuEntryKind::ChangeCredentials));
        assert!(wired_only(menu_for(MenuTarget::Folder, false)).contains(&MenuEntryKind::ChangeCredentials));
        assert!(!MenuEntryKind::ChangeCredentials.single_only());
    }

    #[test]
    fn the_toolbar_new_menu_keeps_the_shortcut_in_the_label_and_its_icons() {
        // `_buildToolbar`'s PopupMenuButton, not a palette menu.
        let items = new_menu();
        let labels: Vec<_> = items.iter().map(|k| k.toolbar_label()).collect();
        assert_eq!(&labels[..4], ["New Session (Ctrl+N)", "New Folder (Ctrl+Shift+N)", "---", "Import from OpenSSH config..."]);
        assert_eq!(items[0].toolbar_icon(), Some(IconName::Add));
        assert_eq!(items[1].toolbar_icon(), Some(IconName::CreateNewFolderOutlined));
        assert_eq!(items[3].toolbar_icon(), Some(IconName::DownloadOutlined));
        assert_eq!(MenuEntryKind::Delete.toolbar_icon(), None);
    }

    #[test]
    fn menu_items_match_dart() {
        // sessions_screen.dart at b9040a3.
        assert_eq!(
            rows(&menu_for(MenuTarget::Folder, false)),
            [
                ("Open Folder", Some("Enter")),
                ("New Session Here", None),
                ("New Subfolder", None),
                ("---", None),
                ("Cut", Some("Ctrl+X")),
                ("Copy", Some("Ctrl+C")),
                ("---", None),
                ("Change Credentials...", None),
                ("Rename / Properties", Some("Alt+Enter")),
                ("---", None),
                ("Delete", Some("Del")),
            ]
        );
        assert_eq!(
            rows(&menu_for(MenuTarget::Session, true)),
            [
                ("Connect", Some("Enter")),
                ("Open in File Explorer", None),
                ("Duplicate", Some("Ctrl+D")),
                ("---", None),
                ("Cut", Some("Ctrl+X")),
                ("Copy", Some("Ctrl+C")),
                ("---", None),
                ("Properties", Some("Alt+Enter")),
                ("---", None),
                ("Delete", Some("Del")),
            ]
        );
        assert_eq!(
            rows(&menu_for(MenuTarget::Empty, false)),
            [("New Session", Some("Ctrl+N")), ("New Folder", Some("Ctrl+Shift+N"))]
        );
        assert_eq!(
            rows(&menu_for(MenuTarget::Empty, true)),
            [("New Session", Some("Ctrl+N")), ("New Folder", Some("Ctrl+Shift+N")), ("---", None), ("Paste", Some("Ctrl+V"))]
        );
        assert_eq!(&labels(&new_menu())[..4], ["New Session", "New Folder", "---", "Import from OpenSSH config..."]);
    }

    #[test]
    fn unwired_entries_are_left_out_with_their_dividers() {
        use MenuEntryKind::*;
        assert_eq!(
            wired_only(menu_for(MenuTarget::Folder, false)),
            [
                OpenFolder,
                NewSessionHere,
                NewSubfolder,
                Divider,
                Cut,
                Copy,
                Divider,
                ChangeCredentials,
                RenameProperties,
                Divider,
                Delete
            ]
        );
        assert_eq!(
            wired_only(menu_for(MenuTarget::Session, false)),
            [Connect, Duplicate, Divider, Cut, Copy, Divider, Properties, Divider, Delete]
        );
        assert_eq!(wired_only(menu_for(MenuTarget::Empty, true)), [NewSession, NewFolder, Divider, Paste]);
        assert_eq!(wired_only(new_menu()), [NewSession, NewFolder]);
    }
}
