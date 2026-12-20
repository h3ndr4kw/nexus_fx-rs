//! Global shortcuts: which key press means which app-level action
//! (`main_screen.dart` `_handleKeyEvent`, commit 313ba7f).
//!
//! Dart runs this as a `HardwareKeyboard` handler, ahead of the focus tree,
//! and returns true for every shortcut it takes, so a key bound here never
//! reaches the focused widget. Root does the same with a capture-phase key
//! listener.

use nexus_core::terminal::input::Mods;

use crate::shell::root::Page;

/// What a global shortcut asks the root view to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalAction {
    /// Ctrl+B.
    ToggleSidebar,
    /// Alt+1.
    OpenSessionsManager,
    /// Ctrl+Space.
    QuickConnect,
    /// Ctrl+Shift+P.
    CommandPalette,
    /// Ctrl+Shift+X, Ctrl+Shift+E, Alt+2, Alt+3. Alt+4 is `ToggleSettings`.
    ShowPage(Page),
    /// Alt+4 (`_toggleSettings`).
    ToggleSettings,
    /// Alt+S and Ctrl+0 (`_focusSidebar`).
    FocusSidebar,
    /// Alt+Left or Alt+[ : shrink the sidebar a step.
    ShrinkSidebar,
    /// Alt+Right or Alt+] : widen the sidebar a step.
    GrowSidebar,
    /// F11.
    ToggleFullscreen,
    /// Nexus page: Ctrl+Shift+Enter fills the screen with the active session.
    ToggleSessionFullscreen,
    /// Ctrl+Q.
    Quit,
    /// Up or K while the sidebar has focus.
    SidebarUp,
    /// Down or J while the sidebar has focus.
    SidebarDown,
    /// Enter, Space, Right or L while the sidebar has focus.
    SidebarActivate,
    /// Escape while the sidebar has focus.
    SidebarBlur,
    /// Nexus page: Ctrl+Tab, Ctrl+T, Ctrl+PageDown.
    NextTab,
    /// Nexus page: Ctrl+Shift+Tab, Ctrl+Shift+T, Ctrl+PageUp.
    PrevTab,
    /// Nexus page: Ctrl+W.
    CloseTab,
    /// Nexus page: Alt+1..9 (Alt+1..4 only with Shift, see `route_global`).
    SelectTab(usize),
    /// Nexus page: Alt+H focuses the active terminal.
    FocusTerminal,
    /// F1 (any modifiers) and Ctrl+/ : the Keyboard Shortcuts dialog.
    ShowShortcuts,
    /// Nexus page: Ctrl+Shift+B shows or hides the runbook sidebar.
    ToggleRunbook,
    /// Nexus page: Ctrl+Shift+Space shows or hides the Command Pane.
    ToggleCommandPane,
    /// Nexus page: Alt+L opens the runbook sidebar and gives it the keyboard.
    FocusRunbook,
    /// Nexus page, sidebar open: Alt+Shift+Left or Alt+Shift+H widen it.
    GrowRunbook,
    /// Nexus page, sidebar open: Alt+Shift+Right or Alt+Shift+L narrow it.
    ShrinkRunbook,
    /// Nexus page, sidebar open: Alt+= back to the default width.
    ResetRunbook,
}

/// What the router needs to know about the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteContext {
    /// A dialog, menu or palette is open: no global shortcut applies.
    pub modal_open: bool,
    pub sidebar_focused: bool,
    pub page: Page,
    /// The runbook sidebar of the Nexus page is shown.
    pub runbook_open: bool,
    /// The keyboard is in the runbook sidebar: it keeps the tab keys.
    pub runbook_focused: bool,
}

/// The action bound to `key` (a gpui key name such as "b", "space", "left",
/// "f11") with `mods`, or `None` when the key is not a global shortcut.
///
/// Dart counts Meta as Ctrl. Ctrl+Shift+N belongs to a later stage and is
/// not routed; it falls through to the focused view as before.
pub fn route_global(key: &str, mods: Mods, ctx: RouteContext) -> Option<GlobalAction> {
    if ctx.modal_open {
        return None;
    }
    let ctrl = mods.ctrl || mods.meta;
    let (shift, alt) = (mods.shift, mods.alt);

    if ctrl && !shift && !alt {
        match key {
            "b" => return Some(GlobalAction::ToggleSidebar),
            // Skipped on File Explorer: there Ctrl+Space is the view's own
            // node picker.
            "space" if ctx.page != Page::FileExplorer => return Some(GlobalAction::QuickConnect),
            "0" => return Some(GlobalAction::FocusSidebar),
            "q" => return Some(GlobalAction::Quit),
            // Not Shift+/ (`?`), not Alt: the Explorer's help keeps that.
            "/" => return Some(GlobalAction::ShowShortcuts),
            _ => {}
        }
    }
    if ctrl && shift && !alt {
        match key {
            "e" => return Some(GlobalAction::ShowPage(Page::FileExplorer)),
            "x" => return Some(GlobalAction::ShowPage(Page::Nexus)),
            "p" => return Some(GlobalAction::CommandPalette),
            "b" if ctx.page == Page::Nexus => return Some(GlobalAction::ToggleRunbook),
            "space" if ctx.page == Page::Nexus => return Some(GlobalAction::ToggleCommandPane),
            _ => {}
        }
    }
    // The runbook sidebar's own keys (`_handleGlobalKeyEvent`): the width steps
    // need it open, Alt+L opens it.
    if ctx.page == Page::Nexus && alt && !ctrl {
        match (key, shift) {
            ("l", false) => return Some(GlobalAction::FocusRunbook),
            ("left" | "h", true) if ctx.runbook_open => return Some(GlobalAction::GrowRunbook),
            ("right" | "l", true) if ctx.runbook_open => return Some(GlobalAction::ShrinkRunbook),
            ("=", false) if ctx.runbook_open => return Some(GlobalAction::ResetRunbook),
            _ => {}
        }
    }
    if alt && !ctrl && !shift {
        match key {
            "s" => return Some(GlobalAction::FocusSidebar),
            "1" => return Some(GlobalAction::OpenSessionsManager),
            "2" => return Some(GlobalAction::ShowPage(Page::Nexus)),
            "3" => return Some(GlobalAction::ShowPage(Page::FileExplorer)),
            "4" => return Some(GlobalAction::ToggleSettings),
            "left" | "[" => return Some(GlobalAction::ShrinkSidebar),
            "right" | "]" => return Some(GlobalAction::GrowSidebar),
            _ => {}
        }
    }
    if ctx.page == Page::Nexus && key == "enter" && ctrl && shift && !alt {
        return Some(GlobalAction::ToggleSessionFullscreen);
    }
    if ctx.page == Page::Nexus
        && let Some(action) = route_nexus(key, ctrl, shift, alt, ctx.runbook_focused)
    {
        return Some(action);
    }
    // F11 takes any modifiers, as in Dart.
    if key == "f11" {
        return Some(GlobalAction::ToggleFullscreen);
    }
    // F1 too takes any modifiers, and comes before the sidebar's keys.
    if key == "f1" {
        return Some(GlobalAction::ShowShortcuts);
    }
    if ctx.sidebar_focused {
        if !ctrl && !shift && !alt {
            match key {
                "up" | "k" => return Some(GlobalAction::SidebarUp),
                "down" | "j" => return Some(GlobalAction::SidebarDown),
                "enter" | "space" | "right" | "l" => return Some(GlobalAction::SidebarActivate),
                _ => {}
            }
        }
        // Escape too is taken whatever the modifiers.
        if key == "escape" {
            return Some(GlobalAction::SidebarBlur);
        }
    }
    None
}

/// `nexus_screen.dart` `_handleGlobalKeyEvent` (tab keys). It runs after
/// main_screen's handler, so Alt+1..4 without Shift never get here.
fn route_nexus(key: &str, ctrl: bool, shift: bool, alt: bool, runbook_focused: bool) -> Option<GlobalAction> {
    // The runbook sidebar has the keyboard: its own tabs take these keys.
    if ctrl && !alt && !runbook_focused {
        match (key, shift) {
            ("tab" | "t" | "pagedown", false) => return Some(GlobalAction::NextTab),
            ("tab" | "t", true) => return Some(GlobalAction::PrevTab),
            ("pageup", _) => return Some(GlobalAction::PrevTab),
            ("w", false) => return Some(GlobalAction::CloseTab),
            _ => {}
        }
    }
    if alt && !ctrl && !shift && key == "h" {
        return Some(GlobalAction::FocusTerminal);
    }
    if alt && !ctrl
        && let Ok(n @ 1..=9) = key.parse::<usize>()
    {
        return Some(GlobalAction::SelectTab(n));
    }
    None
}

/// The next sidebar width for Alt+Left (`grow` false) or Alt+Right, in
/// 30 px steps: compact (50) below 110, otherwise 110..=350.
pub fn step_sidebar_width(width: f32, grow: bool) -> f32 {
    use crate::shell::sidebar::{MAX_WIDTH, MIN_COMPACT_WIDTH, MIN_EXPANDED_WIDTH};
    const STEP: f32 = 30.0;
    if grow {
        if width < MIN_EXPANDED_WIDTH { MIN_EXPANDED_WIDTH } else { (width + STEP).clamp(MIN_EXPANDED_WIDTH, MAX_WIDTH) }
    } else if width <= MIN_EXPANDED_WIDTH {
        MIN_COMPACT_WIDTH
    } else {
        let next = width - STEP;
        if next < MIN_EXPANDED_WIDTH { MIN_COMPACT_WIDTH } else { next }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GlobalAction::*;

    const CTRL: Mods = Mods { ctrl: true, alt: false, shift: false, meta: false };
    const CTRL_SHIFT: Mods = Mods { ctrl: true, alt: false, shift: true, meta: false };
    const ALT: Mods = Mods { ctrl: false, alt: true, shift: false, meta: false };
    const PLAIN: Mods = Mods { ctrl: false, alt: false, shift: false, meta: false };

    fn ctx(page: Page) -> RouteContext {
        RouteContext { modal_open: false, sidebar_focused: false, page, runbook_open: false, runbook_focused: false }
    }

    fn route(key: &str, mods: Mods) -> Option<GlobalAction> {
        route_global(key, mods, ctx(Page::Nexus))
    }

    fn sidebar(key: &str, mods: Mods) -> Option<GlobalAction> {
        route_global(key, mods, RouteContext { sidebar_focused: true, ..ctx(Page::Nexus) })
    }

    #[test]
    fn ctrl_b_toggles_sidebar() {
        assert_eq!(route("b", CTRL), Some(ToggleSidebar));
    }

    #[test]
    fn ctrl_shift_x_shows_nexus() {
        assert_eq!(route("x", CTRL_SHIFT), Some(ShowPage(Page::Nexus)));
    }

    #[test]
    fn ctrl_shift_e_shows_file_explorer() {
        assert_eq!(route("e", CTRL_SHIFT), Some(ShowPage(Page::FileExplorer)));
    }

    #[test]
    fn ctrl_space_quick_connects_except_on_file_explorer() {
        assert_eq!(route("space", CTRL), Some(QuickConnect));
        assert_eq!(route_global("space", CTRL, ctx(Page::Settings)), Some(QuickConnect));
        assert_eq!(route_global("space", CTRL, ctx(Page::FileExplorer)), None);
    }

    #[test]
    fn ctrl_shift_p_opens_the_command_palette() {
        assert_eq!(route("p", CTRL_SHIFT), Some(CommandPalette));
        assert_eq!(route_global("p", CTRL_SHIFT, ctx(Page::FileExplorer)), Some(CommandPalette));
    }

    #[test]
    fn alt_s_and_ctrl_0_focus_the_sidebar() {
        assert_eq!(route("s", ALT), Some(FocusSidebar));
        assert_eq!(route("0", CTRL), Some(FocusSidebar));
    }

    #[test]
    fn alt_1_to_4_switch_pages() {
        // main_screen.dart: Alt+1 Sessions dialog, Alt+2 Nexus, Alt+3 File
        // Explorer, Alt+4 toggles Settings. Same on the Nexus page: Dart's
        // global handler takes the key before the tab view sees it.
        for page in [Page::Nexus, Page::FileExplorer, Page::Settings] {
            let c = ctx(page);
            assert_eq!(route_global("1", ALT, c), Some(OpenSessionsManager));
            assert_eq!(route_global("2", ALT, c), Some(ShowPage(Page::Nexus)));
            assert_eq!(route_global("3", ALT, c), Some(ShowPage(Page::FileExplorer)));
            assert_eq!(route_global("4", ALT, c), Some(ToggleSettings));
        }
        assert_eq!(route("5", ALT), Some(SelectTab(5)));
    }

    // nexus_screen.dart `_handleGlobalKeyEvent`: runs after main_screen's
    // handler, only while the Nexus page is showing.
    #[test]
    fn tab_keys_route_on_the_nexus_page_only() {
        let ctrl_shift = CTRL_SHIFT;
        for (key, mods, action) in [
            ("tab", CTRL, NextTab),
            ("t", CTRL, NextTab),
            ("pagedown", CTRL, NextTab),
            ("tab", ctrl_shift, PrevTab),
            ("t", ctrl_shift, PrevTab),
            ("pageup", CTRL, PrevTab),
            ("pageup", ctrl_shift, PrevTab),
            ("w", CTRL, CloseTab),
            ("h", ALT, FocusTerminal),
            ("5", ALT, SelectTab(5)),
            ("9", ALT, SelectTab(9)),
            // Main's Alt+1..4 need no Shift; with Shift they reach the tabs.
            ("1", Mods { shift: true, ..ALT }, SelectTab(1)),
        ] {
            assert_eq!(route(key, mods), Some(action), "{key}");
            assert_eq!(route_global(key, mods, ctx(Page::FileExplorer)), None, "{key} on File Explorer");
            assert_eq!(route_global(key, mods, ctx(Page::Settings)), None, "{key} on Settings");
        }
        assert_eq!(route("pagedown", ctrl_shift), None);
        assert_eq!(route("w", ctrl_shift), None);
        assert_eq!(route("0", ALT), None);
        assert_eq!(route("tab", Mods { alt: true, ..CTRL }), None);
    }

    #[test]
    fn alt_arrows_and_brackets_resize_the_sidebar() {
        assert_eq!(route("left", ALT), Some(ShrinkSidebar));
        assert_eq!(route("[", ALT), Some(ShrinkSidebar));
        assert_eq!(route("right", ALT), Some(GrowSidebar));
        assert_eq!(route("]", ALT), Some(GrowSidebar));
    }

    #[test]
    fn f1_and_ctrl_slash_show_the_shortcuts() {
        for page in [Page::Nexus, Page::FileExplorer, Page::Settings] {
            let at = |key: &str, mods: Mods| route_global(key, mods, ctx(page));
            assert_eq!(at("f1", PLAIN), Some(ShowShortcuts), "{page:?}");
            // As F11, F1 takes any modifiers.
            assert_eq!(at("f1", CTRL_SHIFT), Some(ShowShortcuts));
            assert_eq!(at("f1", ALT), Some(ShowShortcuts));
            assert_eq!(at("/", CTRL), Some(ShowShortcuts));
            // Not with Shift (`?`), not with Alt, not plain: those are the pages' keys.
            assert_eq!(at("/", PLAIN), None);
            assert_eq!(at("/", CTRL_SHIFT), None);
            assert_eq!(at("/", ALT), None);
        }
        // Not under a dialog, a menu or the palette.
        let open = RouteContext { modal_open: true, sidebar_focused: false, page: Page::Nexus, runbook_open: false, runbook_focused: false };
        assert_eq!(route_global("f1", PLAIN, open), None);
        assert_eq!(route_global("/", CTRL, open), None);
        // With the sidebar focused it still shows them.
        assert_eq!(sidebar("f1", PLAIN), Some(ShowShortcuts));
    }

    #[test]
    fn f11_toggles_fullscreen() {
        assert_eq!(route("f11", PLAIN), Some(ToggleFullscreen));
    }

    #[test]
    fn ctrl_q_quits() {
        assert_eq!(route("q", CTRL), Some(Quit));
    }

    #[test]
    fn meta_counts_as_ctrl() {
        let meta = Mods { meta: true, ..PLAIN };
        assert_eq!(route("b", meta), Some(ToggleSidebar));
    }

    #[test]
    fn extra_modifiers_do_not_match() {
        // Ctrl+Shift+B is the runbook sidebar's, on the Nexus page only.
        assert_eq!(route("b", CTRL_SHIFT), Some(ToggleRunbook));
        assert_eq!(route_global("b", CTRL_SHIFT, ctx(Page::FileExplorer)), None);
        assert_eq!(route("b", Mods { alt: true, ..CTRL }), None);
        assert_eq!(route("s", CTRL), None);
        assert_eq!(route("p", CTRL), None);
        assert_eq!(route("1", Mods { ctrl: true, ..ALT }), None);
        assert_eq!(route("left", CTRL), None);
        assert_eq!(route("b", PLAIN), None);
    }

    #[test]
    fn sidebar_keys_apply_only_while_the_sidebar_has_focus() {
        for (key, action) in [
            ("up", SidebarUp),
            ("k", SidebarUp),
            ("down", SidebarDown),
            ("j", SidebarDown),
            ("enter", SidebarActivate),
            ("space", SidebarActivate),
            ("right", SidebarActivate),
            ("l", SidebarActivate),
            ("escape", SidebarBlur),
        ] {
            assert_eq!(sidebar(key, PLAIN), Some(action), "{key}");
            assert_eq!(route(key, PLAIN), None, "{key} without sidebar focus");
        }
        assert_eq!(sidebar("up", CTRL), None);
        assert_eq!(sidebar("x", PLAIN), None);
    }

    #[test]
    fn nothing_routes_while_a_modal_is_open() {
        let keys: [(&str, Mods); 22] = [
            ("b", CTRL),
            ("x", CTRL_SHIFT),
            ("e", CTRL_SHIFT),
            ("space", CTRL),
            ("p", CTRL_SHIFT),
            ("s", ALT),
            ("0", CTRL),
            ("1", ALT),
            ("2", ALT),
            ("3", ALT),
            ("4", ALT),
            ("left", ALT),
            ("right", ALT),
            ("f11", PLAIN),
            ("q", CTRL),
            ("up", PLAIN),
            ("down", PLAIN),
            ("enter", PLAIN),
            ("space", PLAIN),
            ("escape", PLAIN),
            ("j", PLAIN),
            ("l", PLAIN),
        ];
        for (key, mods) in keys {
            let open = RouteContext { modal_open: true, sidebar_focused: true, page: Page::Nexus, runbook_open: false, runbook_focused: false };
            assert_eq!(route_global(key, mods, open), None, "{key}");
            let shut = RouteContext { modal_open: false, ..open };
            assert!(route_global(key, mods, shut).is_some(), "{key} routes when no modal is open");
        }
    }

    #[test]
    fn stage2_keys_are_not_bound() {
        let alt = ALT;
        for (key, mods) in [
            ("n", CTRL_SHIFT),
            ("space", CTRL_SHIFT),
        ] {
            assert_eq!(route(key, mods), None, "{key}");
            assert_eq!(sidebar_none(key, mods), None, "{key}");
        }
        // The runbook sidebar's keys are the Nexus page's, not the File Explorer's.
        for (key, mods) in [("b", CTRL_SHIFT), ("l", alt)] {
            assert_eq!(sidebar_none(key, mods), None, "{key}");
        }
        assert_eq!(route("l", alt), Some(FocusRunbook));
    }

    fn sidebar_none(key: &str, mods: Mods) -> Option<GlobalAction> {
        // With the sidebar focused only its own keys may route.
        route_global(key, mods, RouteContext { sidebar_focused: false, ..ctx(Page::FileExplorer) })
    }

    #[test]
    fn sidebar_width_steps_like_dart() {
        // Alt+Left: <=110 -> 50; else -30, below 110 -> 50.
        assert_eq!(step_sidebar_width(170.0, false), 140.0);
        assert_eq!(step_sidebar_width(140.0, false), 110.0);
        assert_eq!(step_sidebar_width(110.0, false), 50.0);
        assert_eq!(step_sidebar_width(120.0, false), 50.0);
        assert_eq!(step_sidebar_width(50.0, false), 50.0);
        // Alt+Right: <110 -> 110; else +30 up to 350.
        assert_eq!(step_sidebar_width(50.0, true), 110.0);
        assert_eq!(step_sidebar_width(110.0, true), 140.0);
        assert_eq!(step_sidebar_width(340.0, true), 350.0);
        assert_eq!(step_sidebar_width(350.0, true), 350.0);
    }
}
