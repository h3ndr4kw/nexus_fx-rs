//! The table of the Keyboard Shortcuts dialog (`keyboard_shortcuts_dialog.dart`,
//! commit eec7d17). Dart's table is fixed text, not built from the bindings.
//! Only the rows whose key does what the row says in this app are here; the
//! words, key names, `when` and `source` of each are Dart's. The rows left
//! out, and why, are in the plan (`2026-12-19-keyboard-shortcuts-f1.md`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub command: &'static str,
    pub keys: &'static [&'static str],
    pub when: &'static str,
    pub source: &'static str,
}

pub const SHORTCUTS: [ShortcutEntry; 77] = [
    ShortcutEntry { command: "Command Palette", keys: &["Ctrl", "Shift", "P"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Quick Search Nodes", keys: &["Ctrl", "Space"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Toggle Sidebar", keys: &["Ctrl", "B"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Open File Explorer", keys: &["Ctrl", "Shift", "E"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Open Nexus", keys: &["Ctrl", "Shift", "X"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Sidebar: Shrink Left Sidebar", keys: &["Alt", "LeftArrow"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Sidebar: Enlarge Left Sidebar", keys: &["Alt", "RightArrow"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Focus Left Sidebar", keys: &["Ctrl", "0"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Sidebar: Select Previous Item", keys: &["↑", "or", "k"], when: "sidebarFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Sidebar: Select Next Item", keys: &["↓", "or", "j"], when: "sidebarFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Toggle Command Pane", keys: &["Ctrl", "Shift", "Space"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Toggle Runbook Sidebar", keys: &["Ctrl", "Shift", "B"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Enlarge Right Sidebar", keys: &["Alt", "Shift", "LeftArrow", "or", "h"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Shrink Right Sidebar", keys: &["Alt", "Shift", "RightArrow", "or", "l"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Reset Right Sidebar Width", keys: &["Alt", "="], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Close Active SSH Tab", keys: &["Ctrl", "W"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Next SSH Tab", keys: &["Ctrl", "Tab", "or", "Ctrl", "T"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Previous SSH Tab", keys: &["Ctrl", "Shift", "Tab", "or", "Ctrl", "Shift", "T"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Nexus: Switch to SSH Tab 1-9", keys: &["Alt", "1-9"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook: Focus Sidebar", keys: &["Alt", "L"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook: Focus Terminal", keys: &["Alt", "H"], when: "runbookSidebarFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook: Next Sidebar Tab", keys: &["Ctrl", "Tab"], when: "runbookSidebarFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook: Previous Sidebar Tab", keys: &["Ctrl", "Shift", "Tab"], when: "runbookSidebarFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook: Close Active Tab", keys: &["Ctrl", "W", "or", ":", "q"], when: "runbookSidebarFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Files: Navigate Up/Down", keys: &["j", "/", "k", "or", "↓", "/", "↑"], when: "runbookFilesFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Files: Expand/Open File", keys: &["l", "or", "Enter"], when: "runbookFilesFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Files: Collapse/Parent", keys: &["h", "or", "←"], when: "runbookFilesFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Cell: Execute Script", keys: &["Ctrl", "Enter", "or", "Shift", "Enter"], when: "runbookCellFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Zoom In", keys: &["Ctrl", "="], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Zoom Out", keys: &["Ctrl", "-"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Add Script Cell Above", keys: &["a", "or", "Ctrl", "Alt", "A"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Add Script Cell Below", keys: &["b", "or", "Ctrl", "Alt", "B"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Add Text Box Above", keys: &["Shift", "A", "or", "Ctrl", "Alt", "Shift", "A"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Add Text Box Below", keys: &["Shift", "B", "or", "Ctrl", "Alt", "Shift", "B"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Navigate Cells", keys: &["j", "/", "k", "or", "↓", "/", "↑"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Edit Selected Cell", keys: &["Enter"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Set Notebook Target", keys: &["Shift", "T"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Set Target for Selected Cell", keys: &["t"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Exit Edit Mode", keys: &["Escape"], when: "runbookCellFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Delete Selected Cell", keys: &["d", "or", "Ctrl", "Alt", "D"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Yank (Copy) Block", keys: &["y"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Paste Block Below", keys: &["p"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Paste Block Above", keys: &["Shift", "P"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Undo Delete Block", keys: &["u", "or", "Ctrl", "Z"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Duplicate Block", keys: &["Ctrl", "D"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Move Block Up", keys: &["Alt", "↑", "or", "Shift", "K"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Move Block Down", keys: &["Alt", "↓", "or", "Shift", "J"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Jump to First Block", keys: &["g", "g"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Jump to Last Block", keys: &["Shift", "G"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Save Document", keys: &["Ctrl", "S", "or", ":", "w"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Save to New File", keys: &[":", "w", " ", "<filename>"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook Doc: Close Document", keys: &["Ctrl", "W", "or", ":", "q"], when: "runbookDocFocused", source: "Smart-E HE" },
    ShortcutEntry { command: "Runbook: Save Document", keys: &["Ctrl", "S"], when: "runbookDocumentOpen", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Find in Document", keys: &["Ctrl", "F"], when: "runbookDocumentOpen", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Open Selected File", keys: &["Enter"], when: "runbookFilesFocus", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Rename File / Folder", keys: &["F2"], when: "runbookFilesFocus", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Delete File / Folder", keys: &["Del"], when: "runbookFilesFocus", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Cut Selection", keys: &["Ctrl", "X"], when: "runbookFilesFocus", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Copy Selection", keys: &["Ctrl", "C"], when: "runbookFilesFocus", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Runbook: Paste Selection", keys: &["Ctrl", "V"], when: "runbookFilesFocus", source: "Runbook Sidebar" },
    ShortcutEntry { command: "Toggle Full Screen", keys: &["F11"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "Toggle Session Fullscreen", keys: &["Ctrl", "Shift", "Enter"], when: "nexusTabActive", source: "Smart-E HE" },
    ShortcutEntry { command: "Exit Application", keys: &["Ctrl", "Q"], when: "global", source: "Smart-E HE" },
    ShortcutEntry { command: "File Explorer: Help / Shortcuts", keys: &["F1"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Switch Active Pane", keys: &["Tab"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Select / Unselect Item", keys: &["Space"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Copy Selected Files", keys: &["C"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Copy to System Clipboard", keys: &["Ctrl", "C"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Paste from System Clipboard", keys: &["Ctrl", "V"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Move Selected Files", keys: &["M"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "File Explorer: Delete Item", keys: &["Del"], when: "fileExplorerFocus", source: "File Explorer" },
    ShortcutEntry { command: "Terminal: Copy Selection", keys: &["Ctrl", "Shift", "C"], when: "terminalFocus", source: "Nexus Terminal" },
    ShortcutEntry { command: "Terminal: Paste Clipboard", keys: &["Ctrl", "Shift", "V"], when: "terminalFocus", source: "Nexus Terminal" },
    ShortcutEntry { command: "Terminal: Paste the Selection", keys: &["Alt", "Insert"], when: "terminalFocus", source: "Nexus Terminal" },
    ShortcutEntry { command: "Terminal: Zoom In", keys: &["Ctrl", "Shift", "+ / Scroll Up"], when: "terminalFocus", source: "Nexus Terminal" },
    ShortcutEntry { command: "Terminal: Zoom Out", keys: &["Ctrl", "Shift", "- / Scroll Down"], when: "terminalFocus", source: "Nexus Terminal" },
    ShortcutEntry { command: "Terminal: Reset Zoom", keys: &["Ctrl", "Shift", "0"], when: "terminalFocus", source: "Nexus Terminal" },
];

/// `_filteredShortcuts`: an empty (or blank) query shows every row; otherwise
/// the rows whose command, any key, `when` or source holds the lower-cased
/// query.
pub fn filter(query: &str) -> Vec<&'static ShortcutEntry> {
    if query.trim().is_empty() {
        return SHORTCUTS.iter().collect();
    }
    let query = query.to_lowercase();
    SHORTCUTS
        .iter()
        .filter(|item| {
            item.command.to_lowercase().contains(&query)
                || item.keys.iter().any(|key| key.to_lowercase().contains(&query))
                || item.when.to_lowercase().contains(&query)
                || item.source.to_lowercase().contains(&query)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::root::Page;
    use crate::shortcuts::{GlobalAction, RouteContext, route_global};
    use crate::terminal::gestures::{ClipboardKey, clipboard_key};
    use crate::terminal::view::{KeyAction, terminal_key_action};
    use nexus_core::terminal::input::Mods;

    fn mods(ctrl: bool, shift: bool, alt: bool) -> Mods {
        Mods { ctrl, shift, alt, meta: false }
    }

    #[test]
    fn the_table_has_the_rows_of_dart_this_app_can_do_and_none_of_what_it_lacks() {
        assert_eq!(SHORTCUTS.len(), 77);
        for row in &SHORTCUTS {
            assert!(["Smart-E HE", "File Explorer", "Nexus Terminal", "Runbook Sidebar"].contains(&row.source), "{row:?}");
            assert!(!row.keys.is_empty() && !row.command.is_empty() && !row.when.is_empty(), "{row:?}");
        }
        for absent in [
            "Inline",
            "Browser:",
            "Antigravity",
            "New NexusFX Window",
        ] {
            assert!(SHORTCUTS.iter().all(|row| !row.command.contains(absent)), "{absent}");
        }
        // Dart's words, in Dart's order, for the first and the last row.
        assert_eq!(
            (SHORTCUTS[0].command, SHORTCUTS[0].keys, SHORTCUTS[0].when, SHORTCUTS[0].source),
            ("Command Palette", &["Ctrl", "Shift", "P"][..], "global", "Smart-E HE")
        );
        assert_eq!(SHORTCUTS[76].command, "Terminal: Reset Zoom");
        assert_eq!(SHORTCUTS[76].keys, ["Ctrl", "Shift", "0"]);
    }

    #[test]
    fn an_empty_or_blank_query_shows_every_row() {
        assert_eq!(filter("").len(), 77);
        assert_eq!(filter("   ").len(), 77);
    }

    #[test]
    fn the_query_matches_command_keys_when_and_source_without_case() {
        let commands = |q: &str| filter(q).iter().map(|row| row.command).collect::<Vec<_>>();
        assert_eq!(commands("palette"), ["Command Palette"]);
        assert_eq!(commands("PALETTE"), ["Command Palette"]);
        assert_eq!(commands("f11"), ["Toggle Full Screen"]);
        // `runbookSidebarFocused` holds the word too, as in Dart.
        assert_eq!(
            commands("sidebarfocused"),
            [
                "Sidebar: Select Previous Item",
                "Sidebar: Select Next Item",
                "Runbook: Focus Terminal",
                "Runbook: Next Sidebar Tab",
                "Runbook: Previous Sidebar Tab",
                "Runbook: Close Active Tab"
            ]
        );
        assert_eq!(commands("nexus terminal").len(), 6);
        assert_eq!(filter("file explorer").len(), 9, "eight rows of the source, and Open File Explorer");
        assert!(filter("no such shortcut").is_empty());
        assert!(filter("  palette  ").is_empty(), "the query is not trimmed, only a blank one shows all");
    }

    fn row(command: &str) -> &'static ShortcutEntry {
        SHORTCUTS.iter().find(|row| row.command == command).unwrap_or_else(|| panic!("{command}"))
    }

    fn global(key: &str, ctrl: bool, shift: bool, alt: bool, page: Page, sidebar_focused: bool) -> Option<GlobalAction> {
        route_global(key, mods(ctrl, shift, alt), RouteContext { modal_open: false, sidebar_focused, page, runbook_open: false, runbook_focused: false })
    }

    fn runbook_global(key: &str, ctrl: bool, shift: bool, alt: bool, open: bool, focused: bool) -> Option<GlobalAction> {
        route_global(
            key,
            mods(ctrl, shift, alt),
            RouteContext { modal_open: false, sidebar_focused: false, page: Page::Nexus, runbook_open: open, runbook_focused: focused },
        )
    }

    #[test]
    fn the_runbook_rows_are_keys_that_do_what_they_say() {
        use GlobalAction::*;
        assert_eq!(row("Toggle Runbook Sidebar").keys, ["Ctrl", "Shift", "B"]);
        assert_eq!(runbook_global("b", true, true, false, false, false), Some(ToggleRunbook));
        assert_eq!(row("Nexus: Enlarge Right Sidebar").keys, ["Alt", "Shift", "LeftArrow", "or", "h"]);
        assert_eq!(runbook_global("left", false, true, true, true, false), Some(GrowRunbook));
        assert_eq!(runbook_global("h", false, true, true, true, false), Some(GrowRunbook));
        assert_eq!(row("Nexus: Shrink Right Sidebar").keys, ["Alt", "Shift", "RightArrow", "or", "l"]);
        assert_eq!(runbook_global("right", false, true, true, true, false), Some(ShrinkRunbook));
        assert_eq!(runbook_global("l", false, true, true, true, false), Some(ShrinkRunbook));
        assert_eq!(row("Nexus: Reset Right Sidebar Width").keys, ["Alt", "="]);
        assert_eq!(runbook_global("=", false, false, true, true, false), Some(ResetRunbook));
        // The width keys need the sidebar open.
        for key in ["left", "h", "right", "l"] {
            assert_eq!(runbook_global(key, false, true, true, false, false), None, "{key}");
        }
        assert_eq!(runbook_global("=", false, false, true, false, false), None);
        assert_eq!(row("Runbook: Focus Sidebar").keys, ["Alt", "L"]);
        assert_eq!(runbook_global("l", false, false, true, false, false), Some(FocusRunbook));
        assert_eq!(row("Runbook: Focus Terminal").keys, ["Alt", "H"]);
        assert_eq!(runbook_global("h", false, false, true, true, true), Some(FocusTerminal));
        // The sidebar's tabs keep the tab keys while it has the keyboard.
        assert_eq!(row("Runbook: Next Sidebar Tab").keys, ["Ctrl", "Tab"]);
        assert_eq!(runbook_global("tab", true, false, false, true, false), Some(NextTab));
        assert_eq!(runbook_global("tab", true, false, false, true, true), None);
        assert_eq!(row("Runbook: Previous Sidebar Tab").keys, ["Ctrl", "Shift", "Tab"]);
        assert_eq!(runbook_global("tab", true, true, false, true, true), None);
        assert_eq!(row("Runbook: Close Active Tab").keys, ["Ctrl", "W", "or", ":", "q"]);
        assert_eq!(runbook_global("w", true, false, false, true, false), Some(CloseTab));
        assert_eq!(runbook_global("w", true, false, false, true, true), None);
        // Ctrl+Shift+B is the Nexus page's: not on the File Explorer.
        assert_eq!(
            route_global("b", mods(true, true, false), RouteContext { modal_open: false, sidebar_focused: false, page: Page::FileExplorer, runbook_open: false, runbook_focused: false }),
            None
        );
    }

    #[test]
    fn the_global_rows_are_keys_that_do_what_they_say() {
        use GlobalAction::*;
        let n = Page::Nexus;
        assert_eq!(row("Command Palette").keys, ["Ctrl", "Shift", "P"]);
        assert_eq!(global("p", true, true, false, n, false), Some(CommandPalette));
        assert_eq!(row("Quick Search Nodes").keys, ["Ctrl", "Space"]);
        assert_eq!(global("space", true, false, false, n, false), Some(QuickConnect));
        assert_eq!(row("Toggle Sidebar").keys, ["Ctrl", "B"]);
        assert_eq!(global("b", true, false, false, n, false), Some(ToggleSidebar));
        assert_eq!(row("Open File Explorer").keys, ["Ctrl", "Shift", "E"]);
        assert_eq!(global("e", true, true, false, n, false), Some(ShowPage(Page::FileExplorer)));
        assert_eq!(row("Open Nexus").keys, ["Ctrl", "Shift", "X"]);
        assert_eq!(global("x", true, true, false, Page::FileExplorer, false), Some(ShowPage(Page::Nexus)));
        assert_eq!(row("Sidebar: Shrink Left Sidebar").keys, ["Alt", "LeftArrow"]);
        assert_eq!(global("left", false, false, true, n, false), Some(ShrinkSidebar));
        assert_eq!(row("Sidebar: Enlarge Left Sidebar").keys, ["Alt", "RightArrow"]);
        assert_eq!(global("right", false, false, true, n, false), Some(GrowSidebar));
        assert_eq!(row("Focus Left Sidebar").keys, ["Ctrl", "0"]);
        assert_eq!(global("0", true, false, false, n, false), Some(FocusSidebar));
        assert_eq!(row("Sidebar: Select Previous Item").keys, ["\u{2191}", "or", "k"]);
        assert_eq!(global("up", false, false, false, n, true), Some(SidebarUp));
        assert_eq!(global("k", false, false, false, n, true), Some(SidebarUp));
        assert_eq!(row("Sidebar: Select Next Item").keys, ["\u{2193}", "or", "j"]);
        assert_eq!(global("down", false, false, false, n, true), Some(SidebarDown));
        assert_eq!(global("j", false, false, false, n, true), Some(SidebarDown));
        assert_eq!(row("Nexus: Close Active SSH Tab").keys, ["Ctrl", "W"]);
        assert_eq!(global("w", true, false, false, n, false), Some(CloseTab));
        assert_eq!(row("Nexus: Next SSH Tab").keys, ["Ctrl", "Tab", "or", "Ctrl", "T"]);
        assert_eq!(global("tab", true, false, false, n, false), Some(NextTab));
        assert_eq!(global("t", true, false, false, n, false), Some(NextTab));
        assert_eq!(row("Nexus: Previous SSH Tab").keys, ["Ctrl", "Shift", "Tab", "or", "Ctrl", "Shift", "T"]);
        assert_eq!(global("tab", true, true, false, n, false), Some(PrevTab));
        assert_eq!(global("t", true, true, false, n, false), Some(PrevTab));
        assert_eq!(row("Nexus: Switch to SSH Tab 1-9").keys, ["Alt", "1-9"]);
        assert_eq!(global("5", false, false, true, n, false), Some(SelectTab(5)));
        // As in Dart, Alt+1..4 are taken first by the app (sessions, Nexus, Explorer, Settings); with Shift they select a tab.
        assert_eq!(global("2", false, false, true, n, false), Some(ShowPage(Page::Nexus)));
        assert_eq!(global("2", false, true, true, n, false), Some(SelectTab(2)));
        assert_eq!(row("Toggle Full Screen").keys, ["F11"]);
        assert_eq!(global("f11", false, false, false, n, false), Some(ToggleFullscreen));
        assert_eq!(row("Exit Application").keys, ["Ctrl", "Q"]);
        assert_eq!(global("q", true, false, false, n, false), Some(Quit));
    }

    #[test]
    fn the_terminal_rows_are_keys_the_terminal_takes() {
        assert_eq!(row("Terminal: Copy Selection").keys, ["Ctrl", "Shift", "C"]);
        assert_eq!(clipboard_key("c", mods(true, true, false), false), ClipboardKey::CopyAlways);
        assert_eq!(row("Terminal: Paste Clipboard").keys, ["Ctrl", "Shift", "V"]);
        assert_eq!(clipboard_key("v", mods(true, true, false), false), ClipboardKey::Paste);
        assert_eq!(row("Terminal: Paste the Selection").keys, ["Alt", "Insert"]);
        assert_eq!(clipboard_key("insert", mods(false, false, true), true), ClipboardKey::PasteSelection);
        assert_eq!(row("Terminal: Zoom In").keys, ["Ctrl", "Shift", "+ / Scroll Up"]);
        assert_eq!(terminal_key_action("=", mods(true, true, false)), KeyAction::ZoomIn);
        assert_eq!(row("Terminal: Zoom Out").keys, ["Ctrl", "Shift", "- / Scroll Down"]);
        assert_eq!(terminal_key_action("-", mods(true, true, false)), KeyAction::ZoomOut);
        assert_eq!(row("Terminal: Reset Zoom").keys, ["Ctrl", "Shift", "0"]);
        assert_eq!(terminal_key_action("0", mods(true, true, false)), KeyAction::ZoomReset);
    }
}
