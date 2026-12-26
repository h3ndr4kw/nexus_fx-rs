//! The File Explorer page in a test window, on folders of a temp home.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use nexus_core::files::{Density, NodeTarget, SortKey, TYPED_PATH_POSIX, TYPED_PATH_WINDOWS};

use crate::explorer::clipboard::FILES_CUT;
use crate::explorer::dialogs::{AppearanceDialog, CredentialsDialog, CustomSshDialog, HelpDialog, PromptDialog};
use crate::explorer::model::{Body, Prefs, Side, stored_password};
use crate::explorer::page::ExplorerPage;
use crate::explorer::picker::NodePicker;
use crate::shell::resize_handle::PANEL_GAP;
use crate::shell::root::test_support::{modal_count, press_and_release, root_window_with, top_modal};
use crate::shell::root::{Page, Root};

/// `home/work`: a folder, two files.
fn work(home: &Path) {
    let work = home.join("work");
    std::fs::create_dir_all(work.join("alpha")).unwrap();
    std::fs::write(work.join("beta.txt"), b"12345").unwrap();
    std::fs::write(work.join("gamma.log"), vec![0u8; 3000]).unwrap();
}

fn wait(cx: &mut VisualTestContext, page: &Entity<ExplorerPage>, what: &str, f: impl Fn(&ExplorerPage) -> bool) {
    for _ in 0..1200 {
        cx.run_until_parked();
        if page.read_with(cx, |p, _| f(p)) {
            cx.run_until_parked();
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let now = page.read_with(cx, |p, _| p.status.as_ref().map(|(t, _)| t.to_string()));
    panic!("timed out waiting for {what} (status {now:?})");
}

fn loaded(page: &ExplorerPage) -> bool {
    page.tab().panes.iter().all(|p| !p.loading)
}

/// The page shown, with both panes of its first tab listed.
fn open(
    cx: &mut TestAppContext,
    prepare: impl FnOnce(&Path),
) -> (Entity<Root>, Entity<ExplorerPage>, PathBuf, &mut VisualTestContext) {
    let mut home = PathBuf::new();
    let (root, cx) = root_window_with(cx, |paths| {
        home = paths.home().to_path_buf();
        std::fs::create_dir_all(&home).unwrap();
        prepare(&home);
    });
    // Folders are listed on the workspace's own threads.
    cx.executor().allow_parking();
    root.update(cx, |r, cx| r.select_page(Page::FileExplorer, cx));
    let page = root.read_with(cx, |r, _| r.file_explorer_page().clone());
    wait(cx, &page, "the first listing", loaded);
    (root, page, home, cx)
}

/// The left pane on `home/work`.
fn in_work(page: &Entity<ExplorerPage>, home: &Path, cx: &mut VisualTestContext) {
    let dir = home.join("work").to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Left, dir, cx));
    wait(cx, page, "work", loaded);
}

fn cursor(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> Option<usize> {
    page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.cursor())
}

fn names(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> Vec<String> {
    page.read_with(cx, |p, _| p.names(Side::Left))
}

fn path(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> String {
    page.read_with(cx, |p, _| p.tab().pane(Side::Left).path.clone())
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn the_page_starts_with_one_local_tab_of_two_panes(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let home = home.to_string_lossy().into_owned();
    page.read_with(cx, |p, _| {
        assert_eq!(p.tabs.len(), 1);
        let tab = p.tab();
        assert!(tab.dual);
        assert_eq!(tab.active, Side::Left);
        assert!(tab.named_for.is_local());
        assert_eq!((tab.pane(Side::Left).path.as_str(), tab.pane(Side::Right).path.as_str()), (home.as_str(), home.as_str()));
        assert_eq!(tab.pane(Side::Left).body(), Body::List);
        assert!(p.names(Side::Left).contains(&"work".to_string()));
    });
    let (left, divider, right, area) = (
        cx.debug_bounds("fe-pane-left").unwrap(),
        cx.debug_bounds("fe-divider").unwrap(),
        cx.debug_bounds("fe-pane-right").unwrap(),
        cx.debug_bounds("fe-panes").unwrap(),
    );
    assert_eq!(divider.size.width, px(5.0));
    assert_eq!(left.size.width, right.size.width);
    assert_eq!(left.size.width + divider.size.width + right.size.width, area.size.width);
    // One tab: no Close All; the strip is 38 high.
    assert!(cx.debug_bounds("fe-close-all").is_none());
    assert_eq!(cx.debug_bounds("fe-new-tab").unwrap().size, gpui::size(px(34.0), px(38.0)));
    assert_eq!(cx.debug_bounds("fe-new-tab-box").unwrap().size, gpui::size(px(24.0), px(24.0)));
    assert_eq!(cx.debug_bounds("fe-status-text").map(|b| b.size.height > px(0.0)), Some(true));
}

#[gpui::test]
fn keys_move_the_cursor_and_go_in_and_out_of_folders(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    assert_eq!(names(&page, cx), ["..", "alpha", "beta.txt", "gamma.log"]);
    assert_eq!(cursor(&page, cx), Some(0));
    cx.simulate_keystrokes("j");
    cx.simulate_keystrokes("down");
    assert_eq!(cursor(&page, cx), Some(2));
    cx.simulate_keystrokes("k");
    assert_eq!(cursor(&page, cx), Some(1));
    cx.simulate_keystrokes("end");
    assert_eq!(cursor(&page, cx), Some(3));
    cx.simulate_keystrokes("home");
    assert_eq!(cursor(&page, cx), Some(0));
    // A file asks which program opens it; the folder stays.
    cx.simulate_keystrokes("end enter");
    assert_eq!(path(&page, cx), home.join("work").to_string_lossy());
    cx.simulate_keystrokes("escape");
    // Into the folder, and back with Backspace: the cursor is on the
    // first row, not on the folder left.
    cx.simulate_keystrokes("home j enter");
    wait(cx, &page, "alpha", loaded);
    assert_eq!(path(&page, cx), home.join("work").join("alpha").to_string_lossy());
    assert_eq!(names(&page, cx), [".."]);
    cx.simulate_keystrokes("backspace");
    wait(cx, &page, "work again", loaded);
    assert_eq!(path(&page, cx), home.join("work").to_string_lossy());
    assert_eq!(cursor(&page, cx), Some(0));
    // Enter on `..` goes up too.
    cx.simulate_keystrokes("enter");
    wait(cx, &page, "home", loaded);
    assert_eq!(path(&page, cx), home.to_string_lossy());
}

#[gpui::test]
fn keys_choose_the_pane_and_the_number_of_panes(cx: &mut TestAppContext) {
    let (_root, page, _home, cx) = open(cx, work);
    let active = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.tab().active);
    cx.simulate_keystrokes("tab");
    assert_eq!(active(cx), Side::Right);
    cx.simulate_keystrokes("tab");
    assert_eq!(active(cx), Side::Left);
    cx.simulate_keystrokes("ctrl-l");
    assert_eq!(active(cx), Side::Right);
    cx.simulate_keystrokes("ctrl-h");
    assert_eq!(active(cx), Side::Left);
    cx.simulate_keystrokes("ctrl-d");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-pane-right").is_none());
    assert!(cx.debug_bounds("fe-divider").is_none());
    assert_eq!(cx.debug_bounds("fe-pane-left").unwrap().size.width, cx.debug_bounds("fe-panes").unwrap().size.width);
    click(cx, "fe-toggle-dual");
    assert!(cx.debug_bounds("fe-pane-right").is_some());
    // A click in a pane makes it the active one.
    click(cx, "fe-pane-right");
    assert_eq!(active(cx), Side::Right);
}

/// In Dart it is always the left one, and the keys go on working on the pane
/// that is not to be seen.
#[gpui::test]
fn one_pane_is_the_active_one(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let shown = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        ["fe-pane-left", "fe-pane-right"].map(|pane| cx.debug_bounds(pane).map(|b| b.size.width))
    };
    cx.simulate_keystrokes("ctrl-l ctrl-d");
    let all = cx.debug_bounds("fe-panes").unwrap().size.width;
    assert_eq!(shown(cx), [None, Some(all)]);
    // The other pane takes its place with the keys that pick a pane.
    cx.simulate_keystrokes("tab");
    assert_eq!(shown(cx), [Some(all), None]);
    cx.simulate_keystrokes("ctrl-l");
    assert_eq!(shown(cx), [None, Some(all)]);
    cx.simulate_keystrokes("ctrl-d");
    assert!(shown(cx).iter().all(|width| width.is_some_and(|w| w < all)));
}

#[gpui::test]
fn keys_mark_rows_and_escape_lets_go(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let marked = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.selected_count());
    cx.simulate_keystrokes("j space");
    assert_eq!((marked(cx), cursor(&page, cx)), (1, Some(1)));
    cx.simulate_keystrokes("space");
    assert_eq!(marked(cx), 0);
    cx.simulate_keystrokes("shift-down shift-down");
    assert_eq!((marked(cx), cursor(&page, cx)), (3, Some(3)));
    cx.simulate_keystrokes("escape");
    assert_eq!((marked(cx), cursor(&page, cx)), (0, None));
    cx.simulate_keystrokes("ctrl-a");
    assert_eq!(marked(cx), 3);
    cx.simulate_keystrokes("ctrl-a");
    assert_eq!(marked(cx), 0);
    // `..` cannot be marked.
    cx.simulate_keystrokes("home space");
    assert_eq!(marked(cx), 0);
}

#[gpui::test]
fn the_filter_narrows_the_list_and_escape_closes_it(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    assert!(cx.debug_bounds("fe-filter-left").is_none());
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-filter-left").is_some());
    assert!(page.update_in(cx, |p, window, cx| p.holds_focus(window, cx)));
    cx.simulate_input("A.");
    cx.run_until_parked();
    assert_eq!(names(&page, cx), ["beta.txt", "gamma.log"]);
    // In the field, the arrows and Enter are the list's.
    cx.simulate_keystrokes("down");
    assert_eq!(cursor(&page, cx), Some(1));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-filter-left").is_none());
    assert_eq!(names(&page, cx), ["..", "alpha", "beta.txt", "gamma.log"]);
    assert!(!page.update_in(cx, |p, window, cx| p.holds_focus(window, cx)));
    // Keys are the list's again.
    cx.simulate_keystrokes("home j");
    assert_eq!(cursor(&page, cx), Some(1));
}

#[gpui::test]
fn entering_a_folder_from_the_filter_closes_it(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    cx.simulate_input("alp");
    cx.run_until_parked();
    assert_eq!(names(&page, cx), ["alpha"]);
    cx.simulate_keystrokes("enter");
    wait(cx, &page, "alpha", loaded);
    assert_eq!(path(&page, cx), home.join("work").join("alpha").to_string_lossy());
    page.read_with(cx, |p, cx| {
        let pane = p.tab().pane(Side::Left);
        assert!(!pane.state.filtering());
        assert_eq!(pane.filter_input.read(cx).value().as_ref(), "");
    });
}

#[gpui::test]
fn a_column_head_sorts_every_pane_and_the_choice_is_saved(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    click(cx, "fe-sort-left-size");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().sort), (SortKey::Size, false));
    assert_eq!(page.read_with(cx, |p, _| p.status_text()), Some("Sorted by size, ascending.".to_string()));
    assert_eq!(names(&page, cx), ["..", "alpha", "beta.txt", "gamma.log"]);
    click(cx, "fe-sort-left-size");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().sort), (SortKey::Size, true));
    assert_eq!(names(&page, cx), ["..", "alpha", "gamma.log", "beta.txt"]);
    // The other column starts ascending.
    click(cx, "fe-sort-left-name");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().sort), (SortKey::Name, false));
    let stored = |cx: &mut VisualTestContext| {
        root.read_with(cx, |r, _| {
            let settings = r.workspace().settings();
            let settings = settings.lock().unwrap();
            Prefs::read(settings.get()).sort
        })
    };
    click(cx, "fe-sort-left-modified");
    for _ in 0..400 {
        cx.run_until_parked();
        if stored(cx) == (SortKey::Modified, false) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("the sort was not saved: {:?}", stored(cx));
}

#[gpui::test]
fn a_folder_that_cannot_be_listed_shows_its_error_and_retry(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let missing = home.join("nope");
    page.update(cx, |p, cx| p.go_to(Side::Left, missing.to_string_lossy().into_owned(), cx));
    wait(cx, &page, "the error", loaded);
    page.read_with(cx, |p, _| {
        let pane = p.tab().pane(Side::Left);
        assert_eq!(pane.body(), Body::Error);
        // The path is the one asked for.
        assert_eq!(pane.path, missing.to_string_lossy());
        assert!(p.status_text().unwrap().starts_with("Error loading path: Cannot open "), "{:?}", p.status_text());
    });
    assert!(cx.debug_bounds("fe-error-left").is_some());
    assert!(cx.debug_bounds("fe-list-left").is_none());
    // This computer has no credentials to edit.
    assert!(cx.debug_bounds("fe-credentials-left").is_none());
    std::fs::create_dir_all(&missing).unwrap();
    click(cx, "fe-retry-left");
    wait(cx, &page, "the retry", loaded);
    assert_eq!(page.read_with(cx, |p, _| p.tab().pane(Side::Left).body()), Body::List);
    assert!(cx.debug_bounds("fe-list-left").is_some());
}

#[gpui::test]
fn the_mouse_picks_marks_and_opens_rows(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let marked = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.selected_count());
    let row2 = cx.debug_bounds("fe-row-left-2").unwrap().center();
    let row3 = cx.debug_bounds("fe-row-left-3").unwrap().center();
    cx.simulate_mouse_down(row2, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!((cursor(&page, cx), marked(cx)), (Some(2), 0));
    // Ctrl+click marks the clicked row with the cursor row.
    cx.simulate_mouse_down(row3, MouseButton::Left, Modifiers::control());
    cx.run_until_parked();
    assert_eq!(marked(cx), 2);
    // The mark cell toggles its row alone.
    let mark = cx.debug_bounds("fe-mark-left-3").unwrap().center();
    cx.simulate_mouse_down(mark, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(marked(cx), 1);
    // Below the last row: nothing marked, no cursor.
    let list = cx.debug_bounds("fe-list-left").unwrap();
    cx.simulate_mouse_down(point(list.center().x, list.bottom() - px(4.0)), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!((cursor(&page, cx), marked(cx)), (None, 0));
    // Two presses on a folder open it.
    let row1 = cx.debug_bounds("fe-row-left-1").unwrap().center();
    cx.simulate_mouse_down(row1, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(row1, MouseButton::Left, Modifiers::default());
    wait(cx, &page, "alpha", loaded);
    assert_eq!(path(&page, cx), home.join("work").join("alpha").to_string_lossy());
}

#[gpui::test]
fn the_wheel_moves_the_cursor(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    page.update(cx, |p, cx| p.wheel(Side::Left, 100.0, false, cx));
    assert_eq!(cursor(&page, cx), Some(2));
    page.update(cx, |p, cx| p.wheel(Side::Left, -20.0, false, cx));
    assert_eq!(cursor(&page, cx), Some(1));
    page.update(cx, |p, cx| p.wheel(Side::Left, 20.0, true, cx));
    assert_eq!(page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.selected_count()), 2);
}

#[gpui::test]
fn only_the_rows_in_sight_are_drawn(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, |home| {
        let many = home.join("many");
        std::fs::create_dir_all(&many).unwrap();
        for i in 0..400 {
            std::fs::write(many.join(format!("f{i:03}.txt")), b"").unwrap();
        }
    });
    let dir = home.join("many").to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Left, dir, cx));
    wait(cx, &page, "many", loaded);
    cx.run_until_parked();
    assert_eq!(names(&page, cx).len(), 401);
    assert!(cx.debug_bounds("fe-row-left-0").is_some());
    assert!(cx.debug_bounds("fe-row-left-399").is_none());
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-row-left-0").is_none());
    let last = cx.debug_bounds("fe-row-left-400").expect("the cursor row is drawn");
    let list = cx.debug_bounds("fe-list-left").unwrap();
    assert!(last.bottom() <= list.bottom(), "{last:?} in {list:?}");
    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("fe-row-left-0").unwrap().top(), list.top());
}

#[gpui::test]
fn tabs_are_opened_stepped_through_and_closed(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    cx.simulate_keystrokes("ctrl-t");
    cx.run_until_parked();
    assert!(top_modal::<NodePicker>(&root, cx).is_some());
    // Escape: no new tab.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!((modal_count(&root, cx), page.read_with(cx, |p, _| p.tabs.len())), (0, 1));
    click(cx, "fe-new-tab");
    assert!(top_modal::<NodePicker>(&root, cx).is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 0);
    page.read_with(cx, |p, _| assert_eq!((p.tabs.len(), p.active), (2, 1)));
    assert!(cx.debug_bounds("fe-close-all").is_some());
    cx.simulate_keystrokes("ctrl-tab");
    assert_eq!(page.read_with(cx, |p, _| p.active), 0);
    cx.simulate_keystrokes("ctrl-shift-tab");
    assert_eq!(page.read_with(cx, |p, _| p.active), 1);
    click(cx, "fe-tab-0");
    assert_eq!(page.read_with(cx, |p, _| p.active), 0);
    let first = page.read_with(cx, |p, _| p.tabs[0].id);
    cx.simulate_keystrokes("ctrl-w");
    page.read_with(cx, |p, _| {
        assert_eq!(p.tabs.len(), 1);
        assert_ne!(p.tabs[0].id, first);
    });
    // The last tab closed is replaced by a new local one.
    let last = page.read_with(cx, |p, _| p.tabs[0].id);
    cx.simulate_keystrokes("ctrl-w");
    cx.run_until_parked();
    page.read_with(cx, |p, _| {
        assert_eq!(p.tabs.len(), 1);
        assert_ne!(p.tabs[0].id, last);
        assert!(p.tabs[0].named_for.is_local());
    });
}

#[gpui::test]
fn q_leaves_the_tab_or_the_page_once_nothing_is_picked(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    // The cursor goes first.
    cx.simulate_keystrokes("q");
    cx.run_until_parked();
    assert_eq!(cursor(&page, cx), None);
    assert_eq!(root.read_with(cx, |r, _| r.shown_page()), Page::FileExplorer);
    page.update_in(cx, |p, window, cx| p.add_tab(NodeTarget::Local, window, cx));
    wait(cx, &page, "the second tab", loaded);
    cx.simulate_keystrokes("escape q");
    cx.run_until_parked();
    assert_eq!(page.read_with(cx, |p, _| p.tabs.len()), 1);
    assert_eq!(root.read_with(cx, |r, _| r.shown_page()), Page::FileExplorer);
    cx.simulate_keystrokes("escape q");
    cx.run_until_parked();
    assert_eq!(root.read_with(cx, |r, _| r.shown_page()), Page::Nexus);
    // On another page the keys are not the explorer's.
    cx.simulate_keystrokes("ctrl-d");
    assert!(page.read_with(cx, |p, _| p.tab().dual));
}

#[gpui::test]
fn f1_is_the_apps_shortcuts_and_the_question_mark_is_the_explorers_help(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("f1");
    cx.run_until_parked();
    assert!(top_modal::<HelpDialog>(&root, cx).is_none(), "F1 is not the Explorer's help any more");
    assert!(cx.debug_bounds("shortcuts_dialog").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 0);
    cx.simulate_keystrokes("shift-/");
    cx.run_until_parked();
    assert!(top_modal::<HelpDialog>(&root, cx).is_some());
}

#[gpui::test]
fn the_dialogs_open_and_a_dialog_keeps_the_keys(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("shift-/");
    cx.run_until_parked();
    assert!(top_modal::<HelpDialog>(&root, cx).is_some());
    // The list does not move under a dialog.
    cx.simulate_keystrokes("j");
    assert_eq!(cursor(&page, cx), Some(0));
    cx.simulate_keystrokes("q");
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 0);
    click(cx, "fe-help");
    assert!(top_modal::<HelpDialog>(&root, cx).is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 0);

    cx.simulate_keystrokes("ctrl-shift-s");
    cx.run_until_parked();
    assert!(top_modal::<AppearanceDialog>(&root, cx).is_some());
    click(cx, "fe-density-large");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().density), Density::Large);
    assert_eq!(cx.debug_bounds("fe-row-left-0").unwrap().size.height, px(34.0));
    click(cx, "fe-appearance-close");
    assert_eq!(modal_count(&root, cx), 0);

    // Ctrl with - and = steps the density and stops at its ends.
    cx.simulate_keystrokes("ctrl-- ctrl-- ctrl--");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().density), Density::Compact);
    assert_eq!(cx.debug_bounds("fe-row-left-0").unwrap().size.height, px(22.0));
    cx.simulate_keystrokes("ctrl-=");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().density), Density::Standard);

    // Ctrl+Space is the node picker here, not quick connect.
    cx.simulate_keystrokes("ctrl-space");
    cx.run_until_parked();
    assert!(top_modal::<NodePicker>(&root, cx).is_some());
}

/// The picker's row of the drive Windows is on: under this computer's.
#[cfg(windows)]
fn system_drive_row() -> (&'static str, String) {
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let i = nexus_core::files::local_drives().iter().position(|d| d.holds(&system)).unwrap();
    (Box::leak(format!("fe-node-{}", i + 1).into_boxed_str()), format!("{system}\\"))
}

#[cfg(windows)]
#[gpui::test]
fn a_drive_is_picked_for_a_pane_and_for_a_new_tab(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    // The whole disk of this computer is not for a test to count.
    page.update(cx, |p, _| p.sizes.at_once = 0);
    let (row, drive) = system_drive_row();
    click(cx, "fe-source-left");
    click(cx, row);
    assert_eq!(modal_count(&root, cx), 0);
    wait(cx, &page, "the drive", loaded);
    assert_eq!(path(&page, cx), drive);
    assert!(!names(&page, cx).is_empty());
    // This computer's own row still goes to the user's folder.
    click(cx, "fe-source-left");
    click(cx, "fe-node-0");
    wait(cx, &page, "home", loaded);
    assert_eq!(path(&page, cx), home.to_string_lossy());

    cx.simulate_keystrokes("ctrl-t");
    cx.run_until_parked();
    click(cx, row);
    wait(cx, &page, "the new tab", loaded);
    page.read_with(cx, |p, _| {
        assert_eq!((p.tabs.len(), p.tab().active), (2, Side::Right));
        assert_eq!(p.tab().pane(Side::Left).path, home.to_string_lossy());
        assert_eq!(p.tab().pane(Side::Right).path, drive);
    });
}

#[gpui::test]
fn a_typed_path_must_be_absolute(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    click(cx, "fe-type-path-left");
    let dialog = top_modal::<PromptDialog>(&root, cx).expect("the path dialog");
    dialog.update_in(cx, |d, window, cx| d.type_value("work", window, cx));
    let refusal = if cfg!(windows) { TYPED_PATH_WINDOWS } else { TYPED_PATH_POSIX };
    assert_eq!(dialog.update_in(cx, |d, window, cx| d.submit_for_test(window, cx)), Some(refusal));
    assert_eq!(modal_count(&root, cx), 1);
    assert!(cx.debug_bounds("fe-dialog-error").is_some());
    let dir = home.join("work").to_string_lossy().into_owned();
    dialog.update_in(cx, |d, window, cx| d.type_value(&format!("  {dir} "), window, cx));
    assert_eq!(dialog.update_in(cx, |d, window, cx| d.submit_for_test(window, cx)), None);
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 0);
    wait(cx, &page, "work", loaded);
    assert_eq!(path(&page, cx), dir);
    assert_eq!(names(&page, cx), ["..", "alpha", "beta.txt", "gamma.log"]);
}

#[gpui::test]
fn a_node_that_cannot_be_reached_names_the_tab_and_offers_other_credentials(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    // A port nothing listens on.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let node = root.read_with(cx, |r, _| r.workspace().custom_node("127.0.0.1", Some(port), "tester", "made-up"));
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Right, node, window, cx));
    page.read_with(cx, |p, _| {
        assert_eq!(p.tab().pane(Side::Right).path, "/home");
        assert_eq!(p.tab().pane(Side::Right).body(), Body::Loading);
        assert_eq!(p.status_text(), Some("Connecting to SSH (127.0.0.1)...".to_string()));
    });
    wait(cx, &page, "the refusal", loaded);
    page.read_with(cx, |p, _| {
        assert_eq!(p.tab().pane(Side::Right).body(), Body::Error);
        let status = p.status_text().unwrap();
        assert!(status.starts_with("Error loading path: "), "{status}");
        assert!(!status.contains("made-up"), "{status}");
    });
    assert!(cx.debug_bounds("fe-retry-right").is_some());
    assert!(cx.debug_bounds("fe-credentials-right").is_some());
    // The tab is named after the node.
    assert!(page.read_with(cx, |p, _| !p.tab().named_for.is_local()));
}

#[gpui::test]
fn the_handle_between_the_panes_is_dragged_and_reset(cx: &mut TestAppContext) {
    let (_root, page, _home, cx) = open(cx, work);
    let handle = cx.debug_bounds("fe-divider").unwrap().center();
    let before = cx.debug_bounds("fe-pane-left").unwrap().size.width;
    cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(handle.x + px(60.0), handle.y), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("fe-pane-left").unwrap().size.width, before + px(60.0));
    // Far past the least width of the other pane, and back: the handle
    // meets the pointer again.
    cx.simulate_mouse_move(point(handle.x + px(5000.0), handle.y), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(handle.x + px(20.0), handle.y), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(point(handle.x + px(20.0), handle.y), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("fe-pane-left").unwrap().size.width, before + px(20.0));
    assert!(page.read_with(cx, |p, _| p.drag.is_none()));
    // Moving without the button does nothing.
    cx.simulate_mouse_move(point(handle.x + px(200.0), handle.y), None, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("fe-pane-left").unwrap().size.width, before + px(20.0));
    // Two presses: half each again.
    let handle = cx.debug_bounds("fe-divider").unwrap().center();
    cx.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: handle,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("fe-pane-left").unwrap().size.width, before);
}

#[gpui::test]
fn a_custom_node_needs_a_host(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    cx.simulate_keystrokes("ctrl-t");
    cx.run_until_parked();
    click(cx, "fe-node-custom");
    let dialog = top_modal::<CustomSshDialog>(&root, cx).expect("the custom SSH dialog");
    assert_eq!(dialog.update_in(cx, |d, window, cx| d.submit_for_test(window, cx)), Some("Enter a host or IP address."));
    dialog.update_in(cx, |d, window, cx| d.type_host("   ", window, cx));
    assert_eq!(dialog.update_in(cx, |d, window, cx| d.submit_for_test(window, cx)), Some("Enter a host or IP address."));
    cx.run_until_parked();
    assert!(top_modal::<CustomSshDialog>(&root, cx).is_some());
    // Nothing was opened.
    assert_eq!(page.read_with(cx, |p, _| p.tabs.len()), 1);
}

#[gpui::test]
fn the_credentials_dialog_starts_from_the_password_in_use(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let node = root.read_with(cx, |r, _| r.workspace().custom_node("127.0.0.1", Some(port), "tester", "made-up"));
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Right, node, window, cx));
    wait(cx, &page, "the refusal", loaded);
    click(cx, "fe-credentials-right");
    let dialog = top_modal::<CredentialsDialog>(&root, cx).expect("the credentials dialog");
    assert_eq!(dialog.read_with(cx, |d, cx| d.typed(cx)), ("tester".to_string(), "made-up".to_string()));
    // Connect with nothing changed: the same user and password again.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 0);
    let target = page.read_with(cx, |p, _| p.tab().pane(Side::Right).target.clone());
    assert_eq!(stored_password(&target), "made-up");
    assert_eq!(target.endpoint().unwrap().username, "tester");
}

#[gpui::test]
fn a_pick_of_this_computer_is_told_too(cx: &mut TestAppContext) {
    let (_root, page, _home, cx) = open(cx, work);
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Right, NodeTarget::Local, window, cx));
    assert_eq!(page.read_with(cx, |p, _| p.status_text()), Some("Connecting to Local...".to_string()));
    wait(cx, &page, "the listing", loaded);
    assert_eq!(page.read_with(cx, |p, _| p.status_text()), Some("Connected to Local".to_string()));
}

#[gpui::test]
fn the_appearance_dialog_steps_the_density_with_ctrl(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    cx.simulate_keystrokes("ctrl-shift-s");
    cx.run_until_parked();
    assert!(top_modal::<AppearanceDialog>(&root, cx).is_some());
    cx.simulate_keystrokes("ctrl-=");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().density), Density::Large);
    cx.simulate_keystrokes("ctrl-- ctrl--");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().density), Density::Compact);
    assert_eq!(modal_count(&root, cx), 1);
}

#[gpui::test]
fn a_node_picked_from_the_filter_field_gives_the_keys_back(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    assert!(page.update_in(cx, |p, window, cx| p.holds_focus(window, cx)));
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Left, NodeTarget::Local, window, cx));
    wait(cx, &page, "the listing", loaded);
    assert!(!page.update_in(cx, |p, window, cx| p.holds_focus(window, cx)));
    cx.simulate_keystrokes("j");
    assert_eq!(cursor(&page, cx), Some(1));
}

#[gpui::test]
fn a_crumb_or_a_typed_path_starts_the_folder_afresh(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("end shift-up");
    assert_eq!(page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.selected_count()), 2);
    let up = home.to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.crumb_clicked(Side::Left, up.clone(), cx));
    wait(cx, &page, "home", loaded);
    assert_eq!(path(&page, cx), up);
    page.read_with(cx, |p, _| {
        let pane = p.tab().pane(Side::Left);
        assert_eq!((pane.state.cursor(), pane.state.selected_count(), pane.top), (Some(0), 0, 0));
    });
    cx.simulate_keystrokes("end shift-up");
    let tab = page.read_with(cx, |p, _| p.tab().id);
    let dir = home.join("work").to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.path_typed(tab, Side::Left, dir, cx));
    wait(cx, &page, "work", loaded);
    page.read_with(cx, |p, _| {
        let pane = p.tab().pane(Side::Left);
        assert_eq!((pane.state.cursor(), pane.state.selected_count()), (Some(0), 0));
    });
}

#[gpui::test]
fn the_rows_of_the_folder_before_are_gone_under_an_error(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let missing = home.join("nope").to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Left, missing.clone(), cx));
    wait(cx, &page, "the error", loaded);
    assert_eq!(names(&page, cx), Vec::<String>::new());
    // Enter opens nothing of the folder before.
    cx.simulate_keystrokes("j enter ctrl-a");
    cx.run_until_parked();
    assert_eq!(path(&page, cx), missing);
    assert_eq!(page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.selected_count()), 0);
}

#[gpui::test]
fn a_typed_remote_path_loses_the_slash_at_its_end(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let node = root.read_with(cx, |r, _| r.workspace().custom_node("127.0.0.1", Some(port), "tester", "made-up"));
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Right, node, window, cx));
    page.update(cx, |p, cx| p.path_typed(tab, Side::Right, "/var/log/".into(), cx));
    assert_eq!(page.read_with(cx, |p, _| p.tab().pane(Side::Right).path.clone()), "/var/log");
    wait(cx, &page, "the refusal", loaded);
}

// ---- operations on files ----

/// Types `text` into the prompt and confirms it; the error it shows, if any.
fn answer(root: &Entity<Root>, cx: &mut VisualTestContext, text: &str) -> Option<&'static str> {
    let prompt = top_modal::<PromptDialog>(root, cx).expect("a prompt is open");
    let error = cx.update(|window, cx| {
        prompt.update(cx, |p, cx| {
            p.type_value(text, window, cx);
            p.submit_for_test(window, cx)
        })
    });
    cx.run_until_parked();
    error
}

fn status(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> String {
    page.read_with(cx, |p, _| p.status.as_ref().map(|(text, _)| text.to_string()).unwrap_or_default())
}

fn finished(cx: &mut VisualTestContext, page: &Entity<ExplorerPage>, said: &str) {
    wait(cx, page, said, |p| p.status.as_ref().is_some_and(|(text, _)| text.as_ref() == said) && loaded(p));
}

#[gpui::test]
fn keys_make_rename_and_delete(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dir = home.join("work");

    cx.simulate_keystrokes("shift-n");
    assert_eq!(answer(&root, cx, "a/b"), Some("A name cannot contain / or \\."));
    assert_eq!(modal_count(&root, cx), 1);
    assert_eq!(answer(&root, cx, "delta"), None);
    finished(cx, &page, "Created directory 'delta'.");
    assert!(dir.join("delta").is_dir());
    assert_eq!(names(&page, cx), ["..", "alpha", "delta", "beta.txt", "gamma.log"]);
    assert_eq!(cursor(&page, cx), Some(2));

    cx.simulate_keystrokes("n");
    assert_eq!(answer(&root, cx, "new.txt"), None);
    finished(cx, &page, "Created file 'new.txt'.");
    assert!(dir.join("new.txt").is_file());

    cx.simulate_keystrokes("r");
    assert_eq!(answer(&root, cx, "zeta.txt"), None);
    finished(cx, &page, "Renamed to 'zeta.txt'.");
    assert!(dir.join("zeta.txt").is_file() && !dir.join("new.txt").exists());
    assert_eq!(cursor(&page, cx), Some(5));

    // A taken name is refused and nothing is changed.
    cx.simulate_keystrokes("r");
    assert_eq!(answer(&root, cx, "beta.txt"), None);
    finished(cx, &page, "Rename failed: 'beta.txt' already exists.");
    assert!(dir.join("zeta.txt").is_file());
}

#[gpui::test]
fn delete_asks_first_and_takes_the_marked_rows(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dir = home.join("work");

    // On `..` there is nothing to delete or rename.
    cx.simulate_keystrokes("d");
    assert_eq!(status(&page, cx), "No item selected to delete.");
    cx.simulate_keystrokes("r");
    assert_eq!(status(&page, cx), "No item selected to rename.");
    assert_eq!(modal_count(&root, cx), 0);

    // Cancel has the focus, so Enter keeps everything; so does `n`.
    cx.simulate_keystrokes("j delete");
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("enter");
    assert_eq!(modal_count(&root, cx), 0);
    cx.simulate_keystrokes("delete");
    assert_eq!(modal_count(&root, cx), 1, "keys reach the page after a dialog");
    cx.simulate_keystrokes("n");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(dir.join("alpha").is_dir());

    // Two marked: the cursor row is not the third.
    cx.simulate_keystrokes("j shift-down");
    cx.simulate_keystrokes("r");
    assert_eq!(status(&page, cx), "Select one item to rename.");
    cx.simulate_keystrokes("d y");
    finished(cx, &page, "Successfully deleted 2 item(s).");
    assert!(dir.join("alpha").is_dir());
    assert!(!dir.join("beta.txt").exists() && !dir.join("gamma.log").exists());
    assert_eq!(names(&page, cx), ["..", "alpha"]);
    page.read_with(cx, |p, _| assert_eq!(p.tab().pane(Side::Left).state.selected_count(), 0));
}

#[gpui::test]
fn a_change_is_seen_by_every_pane_on_that_folder(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    let dir = home.join("work").to_string_lossy().into_owned();
    in_work(&page, &home, cx);
    page.update(cx, |p, cx| p.go_to(Side::Right, dir.clone(), cx));
    wait(cx, &page, "work on the right", loaded);
    cx.simulate_keystrokes("shift-n");
    assert_eq!(answer(&root, cx, "both"), None);
    finished(cx, &page, "Created directory 'both'.");
    page.read_with(cx, |p, _| assert!(p.names(Side::Right).contains(&"both".to_string())));
}

#[gpui::test]
fn the_menus_offer_the_operations(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let at = point(px(200.0), px(200.0));
    cx.update(|window, cx| page.update(cx, |p, cx| p.row_menu(Side::Left, 2, at, window, cx)));
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| page.update(cx, |p, cx| p.blank_menu(Side::Left, at, window, cx)));
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("escape");
    // The paths of what is marked, one to a line.
    cx.simulate_keystrokes("home j j shift-down");
    let paths: Vec<String> = page.read_with(cx, |p, _| p.targets(Side::Left).into_iter().map(|e| e.path).collect());
    page.update(cx, |p, cx| p.copy_paths(paths, cx));
    assert_eq!(status(&page, cx), "2 paths copied to clipboard.");
    let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap();
    let dir = home.join("work");
    assert_eq!(text, [dir.join("beta.txt"), dir.join("gamma.log")].map(|p| p.to_string_lossy().into_owned()).join("\n"));
}

// ---- copy and move to the other pane ----

#[gpui::test]
fn c_and_m_carry_the_rows_to_the_folder_of_the_other_pane(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let (dir, dest) = (home.join("work"), home.join("dest"));
    std::fs::create_dir_all(&dest).unwrap();
    let to = dest.to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Right, to.clone(), cx));
    wait(cx, &page, "dest on the right", loaded);

    // On `..` there is nothing to carry.
    cx.simulate_keystrokes("c");
    assert_eq!(status(&page, cx), "No item selected to copy.");
    cx.simulate_keystrokes("m");
    assert_eq!(status(&page, cx), "No item selected to move.");
    assert_eq!(modal_count(&root, cx), 0);

    // Asked first; no starts it.
    cx.simulate_keystrokes("j j c");
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("n");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(!dest.join("beta.txt").exists());

    cx.simulate_keystrokes("c y");
    finished(cx, &page, &format!("Copied 1 item(s) to {to}"));
    assert_eq!(std::fs::read(dest.join("beta.txt")).unwrap(), b"12345");
    assert!(dir.join("beta.txt").exists(), "a copy leaves the source");
    page.read_with(cx, |p, _| assert!(p.names(Side::Right).contains(&"beta.txt".to_string())));

    cx.simulate_keystrokes("j m y");
    finished(cx, &page, &format!("Moved 1 item(s) to {to}"));
    assert_eq!(std::fs::read(dest.join("gamma.log")).unwrap().len(), 3000);
    assert!(!dir.join("gamma.log").exists(), "a move takes the source");
    assert_eq!(names(&page, cx), ["..", "alpha", "beta.txt"]);
}

// ---- the system clipboard ----

#[gpui::test]
fn ctrl_c_and_ctrl_v_carry_files_through_the_clipboard(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let (dir, dest) = (home.join("work"), home.join("dest"));
    std::fs::create_dir_all(&dest).unwrap();
    let to = dest.to_string_lossy().into_owned();

    cx.simulate_keystrokes("ctrl-c");
    assert_eq!(status(&page, cx), "No item selected to copy.");
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(status(&page, cx), "Clipboard has no files or image to paste.");

    cx.simulate_keystrokes("j j ctrl-c");
    assert_eq!(status(&page, cx), "Copied 1 item(s) to clipboard");
    let held = cx.read_from_clipboard().expect("the clipboard has the file");
    let paths: Vec<_> = held
        .entries()
        .iter()
        .filter_map(|e| match e {
            gpui::ClipboardEntry::ExternalPaths(p) => Some(p.paths().to_vec()),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(paths, [dir.join("beta.txt")]);

    // Pasted into the folder of the pane that has the keys.
    page.update(cx, |p, cx| p.go_to(Side::Left, to.clone(), cx));
    wait(cx, &page, "dest on the left", loaded);
    cx.simulate_keystrokes("ctrl-v");
    finished(cx, &page, &format!("Copied 1 item(s) to {to}"));
    assert_eq!(std::fs::read(dest.join("beta.txt")).unwrap(), b"12345");
    assert!(dir.join("beta.txt").exists());
}

/// The files on the clipboard, and whether they were cut.
fn clipboard_files(cx: &mut VisualTestContext) -> (Vec<PathBuf>, bool) {
    let mut held = (Vec::new(), false);
    for entry in cx.read_from_clipboard().iter().flat_map(|item| item.entries()) {
        match entry {
            gpui::ClipboardEntry::ExternalPaths(paths) => held.0.extend(paths.paths().iter().cloned()),
            gpui::ClipboardEntry::String(text) => held.1 |= text.metadata.as_deref() == Some(FILES_CUT),
            _ => {}
        }
    }
    held
}

/// The left pane on `home/<name>`, made if it is not there.
fn left_at(page: &Entity<ExplorerPage>, home: &Path, name: &str, cx: &mut VisualTestContext) -> PathBuf {
    let dir = home.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Left, to, cx));
    wait(cx, page, name, loaded);
    dir
}

#[gpui::test]
fn ctrl_x_and_ctrl_v_move_the_files_once(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dir = home.join("work");
    cx.simulate_keystrokes("ctrl-x");
    assert_eq!(status(&page, cx), "No item selected to cut.");

    cx.simulate_keystrokes("j j shift-down ctrl-x");
    assert_eq!(status(&page, cx), "Cut 2 item(s). Ctrl+V moves them.");
    assert_eq!(clipboard_files(cx), (vec![dir.join("beta.txt"), dir.join("gamma.log")], true));
    assert!(dir.join("beta.txt").exists(), "nothing moves before it is pasted");

    let dest = left_at(&page, &home, "dest", cx);
    cx.simulate_keystrokes("ctrl-v");
    finished(cx, &page, &format!("Moved 2 item(s) to {}", dest.display()));
    assert_eq!(std::fs::read(dest.join("beta.txt")).unwrap(), b"12345");
    assert!(dest.join("gamma.log").exists());
    assert!(!dir.join("beta.txt").exists() && !dir.join("gamma.log").exists());

    // A cut is pasted once.
    assert!(clipboard_files(cx).0.is_empty());
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(status(&page, cx), "Clipboard has no files or image to paste.");
}

#[gpui::test]
fn a_cut_pasted_where_it_is_does_nothing_and_stays_cut(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("j j ctrl-x ctrl-v");
    assert_eq!(status(&page, cx), "The cut items are already in this folder.");
    assert!(root.read_with(cx, |r, _| r.workspace().transfers()).is_empty());
    assert_eq!(clipboard_files(cx), (vec![home.join("work").join("beta.txt")], true));
}

#[gpui::test]
fn files_copied_after_a_cut_are_copied(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("j j ctrl-x ctrl-c");
    let dest = left_at(&page, &home, "dest", cx);
    cx.simulate_keystrokes("ctrl-v");
    finished(cx, &page, &format!("Copied 1 item(s) to {}", dest.display()));
    assert!(home.join("work").join("beta.txt").exists());
}

/// The left pane on a node nothing answers for, with the two files
/// `/srv/a.txt` and `/srv/b.txt` as if they had been listed.
fn on_a_node(root: &Entity<Root>, page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> NodeTarget {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let node = root.read_with(cx, |r, _| r.workspace().custom_node("127.0.0.1", Some(port), "tester", "made-up"));
    let (tab, target) = (page.read_with(cx, |p, _| p.tab().id), node.clone());
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Left, target, window, cx));
    wait(cx, page, "the refusal", loaded);
    page.update(cx, |p, cx| {
        let pane = p.tab_mut().pane_mut(Side::Left);
        pane.error = None;
        pane.path = "/srv".to_string();
        let entry = |name: &str| nexus_core::files::FileEntry {
            name: name.to_string(),
            path: format!("/srv/{name}"),
            is_dir: false,
            size: 1,
            modified: None,
            modified_text: None,
        };
        pane.state.set_entries(vec![entry("a.txt"), entry("b.txt")], SortKey::Name, false);
        cx.notify();
    });
    cx.run_until_parked();
    node
}

#[gpui::test]
fn a_cut_on_a_node_is_moved_from_the_node(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    let node = on_a_node(&root, &page, cx);
    page.update(cx, |p, _| p.tab_mut().pane_mut(Side::Left).state.focus_index(1));
    cx.simulate_keystrokes("ctrl-x");
    assert_eq!(status(&page, cx), "Cut 1 item(s). Ctrl+V moves them.");
    assert!(root.read_with(cx, |r, _| r.workspace().transfers()).is_empty(), "nothing is downloaded");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("/srv/b.txt"));
    // In the folder it is in: nothing.
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(status(&page, cx), "The cut items are already in this folder.");

    let here = NodeTarget::Local;
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Left, here, window, cx));
    wait(cx, &page, "this computer", loaded);
    let dest = left_at(&page, &home, "dest", cx);
    cx.simulate_keystrokes("ctrl-v");
    let jobs = root.read_with(cx, |r, _| r.workspace().transfers());
    let request = &jobs.first().expect("a job").request;
    assert!(request.is_move && request.src.same_target(&node) && request.dst.is_local());
    assert_eq!((request.src_dir.as_str(), request.dst_dir.as_str()), ("/srv", dest.to_string_lossy().as_ref()));
    assert_eq!(request.items.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["/srv/b.txt"]);
    // Once.
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(root.read_with(cx, |r, _| r.workspace().transfers()).len(), 1);
}

#[gpui::test]
fn what_is_copied_after_a_cut_on_a_node_is_what_is_pasted(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    on_a_node(&root, &page, cx);
    page.update(cx, |p, _| p.tab_mut().pane_mut(Side::Left).state.focus_index(0));
    cx.simulate_keystrokes("ctrl-x");
    // Another program copies a text, then a file.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("text".into()));
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(status(&page, cx), "Clipboard has no files or image to paste.");
    let file = home.join("work").join("beta.txt");
    let files = gpui::ExternalPaths(vec![file.clone()].into());
    cx.write_to_clipboard(gpui::ClipboardItem { entries: vec![gpui::ClipboardEntry::ExternalPaths(files)] });
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Left, NodeTarget::Local, window, cx));
    wait(cx, &page, "this computer", loaded);
    let dest = left_at(&page, &home, "dest", cx);
    cx.simulate_keystrokes("ctrl-v");
    finished(cx, &page, &format!("Copied 1 item(s) to {}", dest.display()));
    assert!(file.exists());
}

#[gpui::test]
fn a_cut_of_another_window_on_a_node_is_not_guessed_at(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    on_a_node(&root, &page, cx);
    page.update(cx, |p, _| p.tab_mut().pane_mut(Side::Left).state.focus_index(0));
    cx.simulate_keystrokes("ctrl-x");
    page.update(cx, |p, _| p.node_cut = None);
    left_at(&page, &home, "dest", cx);
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(status(&page, cx), "What was cut is not known here any more. Cut it again.");
    assert!(root.read_with(cx, |r, _| r.workspace().transfers()).is_empty());
}

// ---- dragging rows ----

/// Presses on `from`, drags to `to` and lets go.
fn drag_rows(cx: &mut VisualTestContext, from: &'static str, to: &'static str) {
    // A press at the place of the last one, soon after it, is a double click, and a double click starts no drag.
    std::thread::sleep(std::time::Duration::from_millis(600));
    let down = cx.debug_bounds(from).unwrap_or_else(|| panic!("{from} is not drawn")).center();
    let up = cx.debug_bounds(to).unwrap_or_else(|| panic!("{to} is not drawn")).center();
    let held = Some(MouseButton::Left);
    cx.simulate_mouse_down(down, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(point(down.x + px(30.0), down.y), held, Modifiers::default());
    cx.simulate_mouse_move(up, held, Modifiers::default());
    cx.simulate_mouse_up(up, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn rows_dragged_to_the_other_pane_ask_copy_or_move(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let (dir, dest) = (home.join("work"), home.join("dest"));
    std::fs::create_dir_all(&dest).unwrap();
    let to = dest.to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Right, to.clone(), cx));
    wait(cx, &page, "dest on the right", loaded);

    // Esc leaves everything as it was.
    drag_rows(cx, "fe-row-left-2", "fe-pane-right");
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("escape");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(!dest.join("beta.txt").exists());

    drag_rows(cx, "fe-row-left-2", "fe-pane-right");
    cx.simulate_keystrokes("c");
    finished(cx, &page, &format!("Copied 1 item(s) to {to}"));
    assert_eq!(std::fs::read(dest.join("beta.txt")).unwrap(), b"12345");
    assert!(dir.join("beta.txt").exists());

    drag_rows(cx, "fe-row-left-3", "fe-pane-right");
    cx.simulate_keystrokes("m");
    finished(cx, &page, &format!("Moved 1 item(s) to {to}"));
    assert!(dest.join("gamma.log").exists() && !dir.join("gamma.log").exists());
}

#[gpui::test]
fn a_row_dragged_onto_a_folder_of_its_pane_is_moved_into_it(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dir = home.join("work");
    drag_rows(cx, "fe-row-left-3", "fe-row-left-1");
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("n");
    assert!(dir.join("gamma.log").exists());
    drag_rows(cx, "fe-row-left-3", "fe-row-left-1");
    cx.simulate_keystrokes("y");
    let into = dir.join("alpha").to_string_lossy().into_owned();
    finished(cx, &page, &format!("Moved 1 item(s) to {into}"));
    assert!(dir.join("alpha").join("gamma.log").exists() && !dir.join("gamma.log").exists());
    // A folder is not dropped on itself.
    drag_rows(cx, "fe-row-left-1", "fe-row-left-1");
    assert_eq!(modal_count(&root, cx), 0);
}

// ---- closing while files are on their way ----

#[gpui::test]
fn closing_with_a_transfer_under_way_asks_first(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dest = home.join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("beta.txt"), b"mine").unwrap();
    let to = dest.to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Right, to.clone(), cx));
    wait(cx, &page, "dest on the right", loaded);

    // The name is taken: the job waits for a word, so it is under way.
    cx.simulate_keystrokes("j j c y");
    let workspace = root.read_with(cx, |r, _| r.workspace().clone());
    for _ in 0..400 {
        cx.run_until_parked();
        if workspace.transfers().iter().any(|job| job.conflict.is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(workspace.has_active_transfers());
    assert_eq!(workspace.transfer_progress(), Some(0.0));

    root.update_in(cx, |r, window, cx| r.request_close(window, cx));
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 1, "it asks before the window goes");
    // Keep running: nothing is cancelled.
    cx.simulate_keystrokes("enter");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(workspace.has_active_transfers());

    let job = workspace.transfers().remove(0);
    let asked = job.conflict.expect("a name is asked").dest_path;
    // An answer for another name is not taken.
    workspace.resolve_transfer_conflict(job.id, nexus_core::files::transfer::ConflictChoice::Replace, false, "elsewhere");
    assert!(workspace.transfers()[0].conflict.is_some());
    workspace.resolve_transfer_conflict(job.id, nexus_core::files::transfer::ConflictChoice::Skip, false, &asked);
    finished(cx, &page, &format!("Copied 0 item(s), skipped 1 to {to}"));
    assert!(!workspace.has_active_transfers());
    assert_eq!(workspace.transfer_progress(), None);
    assert_eq!(std::fs::read(dest.join("beta.txt")).unwrap(), b"mine");
}

// ---- opening files (4A) ----

use std::path::Path as StdPath;
use std::sync::{Arc, Mutex};

use nexus_core::files::cloud::CloudSpace;
use nexus_core::files::external::{Editor, Launcher};

use crate::explorer::open::{NoticeDialog, OpenWithDialog};
use crate::explorer::viewer::ViewerDialog;

/// A launcher that starts nothing and writes down what it was asked.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    installed: Vec<Editor>,
    /// Windows cannot show the files.
    blind: bool,
    cloud: CloudSpace,
    /// How many files the cloud cannot be asked for.
    stuck: usize,
}

/// The names of the files, for [`Fake::calls`].
fn leaves(files: &[PathBuf]) -> String {
    files.iter().map(|f| f.file_name().unwrap().to_string_lossy()).collect::<Vec<_>>().join(", ")
}

impl Launcher for Fake {
    fn editor_path(&self, editor: Editor) -> Option<PathBuf> {
        self.installed.contains(&editor).then(|| PathBuf::from("fake"))
    }
    fn wireshark_path(&self) -> Option<PathBuf> {
        None
    }
    fn launch_editor(&self, editor: Editor, file: &StdPath) -> bool {
        self.calls.lock().unwrap().push(format!("{editor:?} {}", file.file_name().unwrap().to_string_lossy()));
        self.installed.contains(&editor)
    }
    fn launch_args(&self, editor: Editor, args: &[String]) -> bool {
        self.calls.lock().unwrap().push(format!("{editor:?} {}", args.join(" ")));
        true
    }
    fn launch_wireshark(&self, _: &StdPath) -> bool {
        false
    }
    fn open_default(&self, file: &StdPath) -> bool {
        self.calls.lock().unwrap().push(format!("default {}", file.file_name().unwrap().to_string_lossy()));
        true
    }
    fn show_in_explorer(&self, files: &[PathBuf]) -> bool {
        self.calls.lock().unwrap().push(format!("show {}", leaves(files)));
        !self.blind
    }
    fn show_properties(&self, files: &[PathBuf]) -> bool {
        self.calls.lock().unwrap().push(format!("properties {}", leaves(files)));
        !self.blind
    }
    fn cloud_space(&self, _: &[nexus_core::files::FileEntry]) -> CloudSpace {
        self.cloud
    }
    fn free_up_space(&self, files: &[PathBuf]) -> usize {
        self.calls.lock().unwrap().push(format!("free {}", leaves(files)));
        self.stuck
    }
}

fn files(home: &Path) {
    work(home);
    let dir = home.join("work");
    std::fs::write(dir.join("notes.md"), "one\r\ntwo\r\n").unwrap();
    std::fs::write(dir.join("bin.md"), [0u8, 159, 146, 150]).unwrap();
    std::fs::write(dir.join("doc.pdf"), b"%PDF").unwrap();
    std::fs::write(dir.join("a.md"), "A").unwrap();
    std::fs::write(dir.join("b.md"), "B").unwrap();
}

fn with_fake(page: &Entity<ExplorerPage>, installed: Vec<Editor>, cx: &mut VisualTestContext) -> Arc<Fake> {
    let fake = Arc::new(Fake { installed, ..Default::default() });
    let launcher = fake.clone();
    page.update(cx, |p, _| p.set_launcher(launcher));
    fake
}

/// Moves the left cursor onto `name` with `j`.
fn goto(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext, name: &str) {
    let at = names(page, cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name}"));
    let now = cursor(page, cx).unwrap_or(0);
    for _ in now..at {
        cx.simulate_keystrokes("j");
    }
}

fn until<T>(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> Option<T>) -> T {
    for _ in 0..400 {
        cx.run_until_parked();
        if let Some(found) = f(cx) {
            return found;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what}");
}

#[gpui::test]
fn enter_on_a_document_opens_it_with_the_default_application(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    let fake = with_fake(&page, vec![], cx);
    goto(&page, cx, "doc.pdf");
    cx.simulate_keystrokes("enter");
    until(cx, "the default app", |_| (!fake.calls.lock().unwrap().is_empty()).then_some(()));
    assert_eq!(fake.calls.lock().unwrap().as_slice(), ["default doc.pdf"]);
}

#[gpui::test]
fn a_log_asks_which_editor_and_the_answer_launches_it(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    let fake = with_fake(&page, vec![Editor::VsCode], cx);
    goto(&page, cx, "gamma.log");
    cx.simulate_keystrokes("o");
    assert!(top_modal::<OpenWithDialog>(&root, cx).is_some());
    // The third row is VS Code.
    cx.simulate_keystrokes("3");
    until(cx, "the launch", |_| (!fake.calls.lock().unwrap().is_empty()).then_some(()));
    assert_eq!(fake.calls.lock().unwrap().as_slice(), ["VsCode gamma.log"]);
    assert_eq!(modal_count(&root, cx), 0);
}

#[gpui::test]
fn an_editor_that_is_not_installed_gets_a_notice(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    let fake = with_fake(&page, vec![], cx);
    goto(&page, cx, "gamma.log");
    cx.simulate_keystrokes("v 3");
    until(cx, "the notice", |cx| top_modal::<NoticeDialog>(&root, cx));
    assert_eq!(fake.calls.lock().unwrap().as_slice(), ["VsCode gamma.log"]);
}

#[gpui::test]
fn the_viewer_edits_a_file_and_saves_it_whole_with_its_line_breaks(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    with_fake(&page, vec![], cx);
    goto(&page, cx, "notes.md");
    cx.simulate_keystrokes("enter");
    let viewer = until(cx, "the viewer", |cx| top_modal::<ViewerDialog>(&root, cx));
    assert_eq!(viewer.read_with(cx, |v, cx| v.area_text(cx)), "one\ntwo\n");
    cx.update(|window, cx| viewer.update(cx, |v, cx| v.type_text("three\n", window, cx)));
    cx.update(|window, cx| viewer.update(cx, |v, cx| v.save_for_test(window, cx)));
    let file = home.join("work").join("notes.md");
    until(cx, "the save", |_| (std::fs::read(&file).unwrap().len() > 10).then_some(()));
    assert_eq!(std::fs::read(&file).unwrap(), b"one\r\ntwo\r\nthree\r\n");
}

#[gpui::test]
fn a_file_that_is_not_text_is_not_opened_in_the_viewer(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    with_fake(&page, vec![], cx);
    goto(&page, cx, "bin.md");
    cx.simulate_keystrokes("enter");
    until(cx, "the notice", |cx| top_modal::<NoticeDialog>(&root, cx));
    assert!(top_modal::<ViewerDialog>(&root, cx).is_none());
}

#[gpui::test]
fn closing_the_viewer_with_unsaved_text_asks_first(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    with_fake(&page, vec![], cx);
    goto(&page, cx, "a.md");
    cx.simulate_keystrokes("enter");
    let viewer = until(cx, "the viewer", |cx| top_modal::<ViewerDialog>(&root, cx));
    cx.update(|window, cx| viewer.update(cx, |v, cx| v.type_text("x", window, cx)));
    cx.update(|window, cx| viewer.update(cx, |v, cx| v.close_for_test(window, cx)));
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 2);
    assert_eq!(std::fs::read(home.join("work").join("a.md")).unwrap(), b"A");
}

#[gpui::test]
fn ctrl_j_merges_the_marked_files_and_refuses_a_name_in_use(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    let dir = home.join("work");
    cx.simulate_keystrokes("ctrl-j");
    assert_eq!(status(&page, cx), "Please select at least 2 files to merge.");
    goto(&page, cx, "a.md");
    cx.simulate_keystrokes("shift-down");
    cx.simulate_keystrokes("ctrl-j");
    assert!(top_modal::<PromptDialog>(&root, cx).is_some());
    assert_eq!(answer(&root, cx, "a.md"), None);
    until(cx, "the refusal", |cx| page.read_with(cx, |p, _| p.status.as_ref().is_some_and(|(t, _)| t.starts_with("Merge failed")).then_some(())));
    assert_eq!(std::fs::read(dir.join("a.md")).unwrap(), b"A");
}

/// `C:out.txt` is a plain file name elsewhere.
#[cfg(windows)]
#[gpui::test]
fn a_merge_name_that_leaves_the_folder_is_refused_here(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, files);
    in_work(&page, &home, cx);
    goto(&page, cx, "a.md");
    cx.simulate_keystrokes("shift-down ctrl-j");
    assert_eq!(answer(&root, cx, "C:out.txt"), None);
    until(cx, "the refusal", |cx| page.read_with(cx, |p, _| p.status.as_ref().is_some_and(|(t, _)| t.starts_with("Merge failed")).then_some(())));
    assert!(!home.join("work").join("C:out.txt").exists());
}

// ---- compare (4B) ----

use crate::explorer::compare_view::CompareDialog;

fn pair(home: &Path) {
    work(home);
    let dir = home.join("work");
    std::fs::write(dir.join("cmp1.txt"), "a\nb\nc\nd\n").unwrap();
    std::fs::write(dir.join("cmp2.txt"), "a\nB\nc\nd\ne\n").unwrap();
    std::fs::write(dir.join("cmp3.txt"), "a\nb\nc\nd\n").unwrap();
    std::fs::write(dir.join("bin1.dat"), [0u8, 1, 2]).unwrap();
    std::fs::write(dir.join("bin2.dat"), [0u8, 1, 3]).unwrap();
}

/// Marks the row `name` and the one below it (a move without Shift lets go of the marks).
fn mark(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext, name: &str) {
    goto(page, cx, name);
    cx.simulate_keystrokes("shift-down");
}

#[gpui::test]
fn equals_with_two_marked_files_opens_the_compare_on_the_first_change(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, pair);
    in_work(&page, &home, cx);
    mark(&page, cx, "cmp1.txt");
    cx.simulate_keystrokes("=");
    let dialog = until(cx, "the compare", |cx| top_modal::<CompareDialog>(&root, cx));
    until(cx, "the diff", |cx| dialog.read_with(cx, |d, _| d.ready().then_some(())));
    // Row 2 changed and a fifth line was added: two changes, one of them current.
    assert_eq!(dialog.read_with(cx, |d, _| (d.hunks(), d.current_hunk(), d.left_name())), (2, Some(0), "cmp1.txt".to_string()));
    cx.update(|_, cx| dialog.update(cx, |d, cx| d.step_for_test(true, cx)));
    assert_eq!(dialog.read_with(cx, |d, _| d.current_hunk()), Some(1));
    cx.update(|_, cx| dialog.update(cx, |d, cx| d.step_for_test(true, cx)));
    assert_eq!(dialog.read_with(cx, |d, _| d.current_hunk()), Some(0), "wraps round");
    cx.update(|_, cx| dialog.update(cx, |d, cx| d.step_for_test(false, cx)));
    assert_eq!(dialog.read_with(cx, |d, _| d.current_hunk()), Some(1), "back from the first goes to the last");
    cx.update(|_, cx| dialog.update(cx, |d, cx| d.swap_for_test(cx)));
    until(cx, "the diff again", |cx| dialog.read_with(cx, |d, _| d.ready().then_some(())));
    assert_eq!(dialog.read_with(cx, |d, _| d.left_name()), "cmp2.txt");
}

#[gpui::test]
fn equals_on_one_file_picks_it_and_then_compares_with_another(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, pair);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("=");
    assert_eq!(status(&page, cx), "No file selected to compare.");
    goto(&page, cx, "cmp1.txt");
    cx.simulate_keystrokes("=");
    assert_eq!(status(&page, cx), "Selected 'cmp1.txt' for compare. Press = on another file to compare.");
    // On the pick itself it is picked again.
    cx.simulate_keystrokes("=");
    assert_eq!(status(&page, cx), "Selected 'cmp1.txt' for compare. Press = on another file to compare.");
    assert!(top_modal::<CompareDialog>(&root, cx).is_none());
    goto(&page, cx, "cmp3.txt");
    cx.simulate_keystrokes("=");
    let dialog = until(cx, "the compare", |cx| top_modal::<CompareDialog>(&root, cx));
    until(cx, "the diff", |cx| dialog.read_with(cx, |d, _| d.ready().then_some(())));
    assert_eq!(dialog.read_with(cx, |d, _| (d.identical(), d.hunks())), (Some(true), 0));
    // Whitespace does not matter by default; the toggle recomputes.
    assert!(dialog.read_with(cx, |d, _| d.ignoring()));
    cx.update(|_, cx| dialog.update(cx, |d, cx| d.toggle_for_test(cx)));
    until(cx, "the diff again", |cx| dialog.read_with(cx, |d, _| d.ready().then_some(())));
    assert!(!dialog.read_with(cx, |d, _| d.ignoring()));
}

#[gpui::test]
fn compare_refuses_what_it_cannot_take(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, pair);
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("shift-down shift-down shift-down =");
    assert_eq!(status(&page, cx), "Compare works on files, not folders.");
    cx.simulate_keystrokes("escape");
    goto(&page, cx, "bin1.dat");
    cx.simulate_keystrokes("shift-down shift-down =");
    assert_eq!(status(&page, cx), "Select exactly two files to compare.");
    assert!(top_modal::<CompareDialog>(&root, cx).is_none());
}

#[gpui::test]
fn binary_files_get_a_notice_not_a_compare(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, pair);
    in_work(&page, &home, cx);
    goto(&page, cx, "bin1.dat");
    cx.simulate_keystrokes("shift-down =");
    until(cx, "the notice", |cx| top_modal::<NoticeDialog>(&root, cx));
    assert_eq!(status(&page, cx), "Binary files differ.");
    assert!(top_modal::<CompareDialog>(&root, cx).is_none());
}

#[gpui::test]
fn a_file_over_twenty_megabytes_is_refused(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, |home| {
        pair(home);
        std::fs::write(home.join("work").join("cmp4.txt"), vec![b'x'; 20 * 1024 * 1024 + 1]).unwrap();
    });
    in_work(&page, &home, cx);
    mark(&page, cx, "cmp3.txt");
    cx.simulate_keystrokes("=");
    assert_eq!(status(&page, cx), "'cmp4.txt' is too large to compare (20.0 MB, limit 20.0 MB).");
    assert!(top_modal::<CompareDialog>(&root, cx).is_none());
}

// ---- compress and extract (4C) ----

#[gpui::test]
fn z_compresses_the_row_and_x_extracts_it_again(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dir = home.join("work");
    goto(&page, cx, "beta.txt");
    cx.simulate_keystrokes("z");
    assert_eq!(modal_count(&root, cx), 1);
    assert_eq!(answer(&root, cx, "b.tar.gz"), None);
    finished(cx, &page, "Created archive 'b.tar.gz'.");
    assert!(dir.join("b.tar.gz").is_file());
    // The new archive is listed and the cursor is on it.
    assert!(names(&page, cx).contains(&"b.tar.gz".to_string()));
    let at = cursor(&page, cx).unwrap();
    assert_eq!(names(&page, cx)[at], "b.tar.gz");
    assert!(page.read_with(cx, |p, _| p.archive.is_none()));

    cx.simulate_keystrokes("x");
    assert_eq!(answer(&root, cx, "out"), None);
    finished(cx, &page, "Extracted 'b.tar.gz' into 'out'.");
    assert_eq!(std::fs::read(dir.join("out").join("beta.txt")).unwrap(), b"12345");
    let at = cursor(&page, cx).unwrap();
    assert_eq!(names(&page, cx)[at], "out");
}

#[gpui::test]
fn the_format_of_settings_decides_zip_or_tar_gz_and_the_name_proposed(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let store = page.read_with(cx, |p, _| p.workspace.settings());
    nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.file_explorer_archive_format = "zip".into()).unwrap();
    goto(&page, cx, "alpha");
    cx.simulate_keystrokes("z");
    let prompt = top_modal::<PromptDialog>(&root, cx).expect("a prompt");
    assert_eq!(prompt.read_with(cx, |p, cx| p.value_for_test(cx)), "alpha.zip");
    assert_eq!(answer(&root, cx, "alpha.zip"), None);
    finished(cx, &page, "Created archive 'alpha.zip'.");
    assert!(home.join("work").join("alpha.zip").is_file());
    // Several rows: the name of the folder they are in.
    for _ in 0..8 {
        cx.simulate_keystrokes("k");
    }
    goto(&page, cx, "beta.txt");
    cx.simulate_keystrokes("shift-down z");
    let prompt = top_modal::<PromptDialog>(&root, cx).expect("a prompt");
    assert_eq!(prompt.read_with(cx, |p, cx| p.value_for_test(cx)), "work.zip");
    cx.simulate_keystrokes("escape");
}

#[gpui::test]
fn the_refusals_say_what_is_wrong_and_open_no_dialog(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    // The cursor is on `..`: nothing to compress or extract.
    cx.simulate_keystrokes("z");
    assert_eq!(status(&page, cx), "No item selected to compress.");
    cx.simulate_keystrokes("x");
    assert_eq!(status(&page, cx), "No archive selected to extract.");
    goto(&page, cx, "alpha");
    cx.simulate_keystrokes("x");
    assert_eq!(status(&page, cx), "'alpha' is not an archive (tar.gz, tgz, tar, tar.bz2, tar.xz, zip).");
    goto(&page, cx, "beta.txt");
    cx.simulate_keystrokes("x");
    assert_eq!(status(&page, cx), "'beta.txt' is not an archive (tar.gz, tgz, tar, tar.bz2, tar.xz, zip).");
    cx.simulate_keystrokes("shift-down x");
    assert_eq!(status(&page, cx), "Select a single archive to extract.");
    assert_eq!(modal_count(&root, cx), 0);
}

#[gpui::test]
fn a_taken_name_is_refused_and_a_bad_name_stays_in_the_prompt(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    goto(&page, cx, "beta.txt");
    cx.simulate_keystrokes("z");
    assert_eq!(answer(&root, cx, "a/b.zip"), Some("A name cannot contain / or \\."));
    assert_eq!(answer(&root, cx, "gamma.log"), None);
    assert_eq!(status(&page, cx), "Compress failed: 'gamma.log' already exists here.");
    assert!(page.read_with(cx, |p, _| p.archive.is_none()));
    assert_eq!(std::fs::read(home.join("work").join("gamma.log")).unwrap().len(), 3000);
    // An extract into a folder that exists.
    goto(&page, cx, "alpha");
    cx.simulate_keystrokes("z");
    assert_eq!(answer(&root, cx, "a.tar.gz"), None);
    finished(cx, &page, "Created archive 'a.tar.gz'.");
    cx.simulate_keystrokes("x");
    assert_eq!(answer(&root, cx, "alpha"), None);
    assert_eq!(status(&page, cx), "Extract failed: 'alpha' already exists here.");
}

#[gpui::test]
fn a_failed_job_says_why_and_leaves_no_archive(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let dir = home.join("work");
    std::fs::write(dir.join("broken.tar.gz"), b"this is not gzip").unwrap();
    page.update(cx, |p, cx| p.go_to(Side::Left, dir.to_string_lossy().into_owned(), cx));
    wait(cx, &page, "the listing", loaded);
    goto(&page, cx, "broken.tar.gz");
    cx.simulate_keystrokes("x");
    assert_eq!(answer(&root, cx, "fresh"), None);
    until(cx, "the failure", |cx| page.read_with(cx, |p, _| p.status.as_ref().is_some_and(|(t, _)| t.starts_with("Extract failed: ")).then_some(())));
    assert!(!dir.join("fresh").exists());
    assert!(page.read_with(cx, |p, _| p.archive.is_none()));
}

#[gpui::test]
fn a_running_job_shows_its_progress_and_keeps_a_second_one_out(cx: &mut TestAppContext) {
    use nexus_core::files::archive::Progress;
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    assert!(cx.debug_bounds("fe-archive").is_none());
    let sender = page.update(cx, |p, cx| p.begin_archive("Compressing", "x.zip", cx).1);
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-archive").is_some() && cx.debug_bounds("fe-status-text").is_none());
    let empty = cx.debug_bounds("fe-archive-bar").map(|b| f32::from(b.size.width));
    // Half of the bytes: the bar is half as wide as its track.
    sender.send(Progress { entries_done: 1, entries_total: Some(2), bytes_done: 50, bytes_total: Some(100), current: "a.txt".into() }).unwrap();
    until(cx, "the progress", |cx| page.read_with(cx, |p, _| p.archive.as_ref().and_then(|r| r.progress.clone())));
    cx.run_until_parked();
    let half = cx.debug_bounds("fe-archive-bar").map(|b| f32::from(b.size.width));
    assert_eq!(half, Some(60.0), "{empty:?}");
    // One job at a time: both keys refuse, and no dialog opens.
    goto(&page, cx, "beta.txt");
    cx.simulate_keystrokes("z");
    assert_eq!(status(&page, cx), "A compress or extract is still running.");
    assert_eq!(modal_count(&root, cx), 0);
    page.update(cx, |p, cx| {
        p.archive = None;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-archive").is_none());
}

fn menu_labels(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext, name: &str) -> Vec<String> {
    use crate::widgets::menu::MenuItem;
    let index = names(page, cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name}"));
    let items = page.update(cx, |p, cx| p.row_menu_items(Side::Left, index, cx)).expect("a menu");
    items
        .iter()
        .map(|item| match item {
            MenuItem::Action { label, shortcut, .. } => format!("{label}|{}", shortcut.unwrap_or("")),
            MenuItem::Buttons(buttons) => buttons.iter().map(|b| b.label.as_ref()).collect::<Vec<_>>().join(" + "),
            MenuItem::Divider => "-".to_string(),
        })
        .collect()
}

#[gpui::test]
fn the_row_menu_offers_compress_and_extract_where_they_apply(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    // A file: Compress, no Extract; the compare rows follow in their own group.
    let file = menu_labels(&page, cx, "beta.txt");
    let at = |labels: &[String], text: &str| labels.iter().position(|l| l.starts_with(text));
    let compress = at(&file, "Compress...").expect("Compress");
    assert_eq!(file[compress], "Compress...|Z");
    assert_eq!(file[compress - 1], "-");
    assert!(at(&file, "Extract Here").is_none());
    assert!(at(&file, "Select for Compare").unwrap() > compress);
    // A folder has no compare group: a divider and what is new follow.
    let folder = menu_labels(&page, cx, "alpha");
    let compress = at(&folder, "Compress...").unwrap();
    assert_eq!(folder[compress + 1], "-");
    assert_eq!(folder[compress + 2], "New File|N");
    assert!(at(&folder, "Extract Here").is_none());
    // An archive: Extract Here right after Compress.
    std::fs::write(home.join("work").join("a.tar.gz"), b"x").unwrap();
    std::fs::write(home.join("work").join("plain.gz"), b"x").unwrap();
    page.update(cx, |p, cx| p.go_to(Side::Left, home.join("work").to_string_lossy().into_owned(), cx));
    wait(cx, &page, "the listing", loaded);
    let archive = menu_labels(&page, cx, "a.tar.gz");
    let compress = at(&archive, "Compress...").unwrap();
    assert_eq!(archive[compress + 1], "Extract Here|X");
    assert!(at(&menu_labels(&page, cx, "plain.gz"), "Extract Here").is_none());
    // `..` has none of it.
    let parent = menu_labels(&page, cx, "..");
    assert!(at(&parent, "Compress...").is_none() && at(&parent, "Extract Here").is_none());
}

#[gpui::test]
fn the_appearance_dialog_chooses_the_compress_format_and_it_is_stored(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    cx.simulate_keystrokes("ctrl-shift-s");
    until(cx, "the dialog", |cx| top_modal::<AppearanceDialog>(&root, cx));
    assert!(cx.debug_bounds("fe-archive-targz").is_some() && cx.debug_bounds("fe-archive-zip").is_some());
    assert_eq!(page.read_with(cx, |p, _| p.prefs().archive), nexus_core::files::archive::ArchiveFormat::TarGz);
    click(cx, "fe-archive-zip");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().archive), nexus_core::files::archive::ArchiveFormat::Zip);
    let store = page.read_with(cx, |p, _| p.workspace.settings());
    until(cx, "the save", |_| (store.lock().unwrap().get().file_explorer_archive_format == "zip").then_some(()));
    click(cx, "fe-archive-targz");
    until(cx, "the save", |_| (store.lock().unwrap().get().file_explorer_archive_format == "tarGz").then_some(()));
}

#[gpui::test]
fn closing_the_window_with_an_archive_job_asks_first(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let _sender = page.update(cx, |p, cx| p.begin_archive("Compressing", "x.zip", cx).1);
    root.update_in(cx, |r, window, cx| r.request_close(window, cx));
    cx.run_until_parked();
    assert_eq!(modal_count(&root, cx), 1, "it asks before the window goes");
    // Keep running: the job stays and the window stays.
    cx.simulate_keystrokes("enter");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(page.read_with(cx, |p, _| p.archive_running()));
    // Without a job the window goes at once (nothing to ask).
    page.update(cx, |p, cx| {
        p.archive = None;
        cx.notify();
    });
    assert!(!root.read_with(cx, |r, cx| r.archive_running(cx)));
}

#[gpui::test]
fn the_sync_button_opens_this_folder_in_the_other_pane(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let work_dir = home.join("work").to_string_lossy().into_owned();
    // The left pane is on `work`, the right on the home folder.
    assert_ne!(page.read_with(cx, |p, _| p.tab().pane(Side::Right).path.clone()), work_dir);
    assert!(cx.debug_bounds("fe-mirror-left").is_some() && cx.debug_bounds("fe-mirror-right").is_some());
    click(cx, "fe-mirror-left");
    wait(cx, &page, "the other pane", |p| p.tab().pane(Side::Right).body() == Body::List && !p.tab().pane(Side::Right).loading);
    page.read_with(cx, |p, _| {
        assert_eq!(p.tab().pane(Side::Right).path, work_dir);
        assert_eq!(p.names(Side::Right), p.names(Side::Left), "the same folder is listed");
        assert_eq!(p.tab().active, Side::Left, "this pane stays the active one");
        assert!(p.tab().dual);
    });
    // The right pane's button sends its own folder to the left.
    let sub = home.join("work").join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    page.update(cx, |p, cx| p.go_to(Side::Right, sub.to_string_lossy().into_owned(), cx));
    wait(cx, &page, "the sub folder", |p| p.tab().pane(Side::Right).path.ends_with("sub") && !p.tab().pane(Side::Right).loading);
    click(cx, "fe-mirror-right");
    wait(cx, &page, "the left pane", |p| p.tab().pane(Side::Left).path.ends_with("sub") && !p.tab().pane(Side::Left).loading);
    assert_eq!(page.read_with(cx, |p, _| p.tab().active), Side::Right);
}

#[gpui::test]
fn the_up_button_opens_the_folder_above_in_its_pane(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let sub = home.join("work").join("alpha").to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Right, sub, cx));
    wait(cx, &page, "alpha", loaded);
    click(cx, "fe-up-right");
    wait(cx, &page, "work", loaded);
    page.read_with(cx, |p, _| {
        assert_eq!(p.tab().pane(Side::Right).path, home.join("work").to_string_lossy());
        assert_eq!(p.tab().active, Side::Right, "the pane of the button is the active one");
        assert_eq!(p.tab().pane(Side::Left).path, home.to_string_lossy(), "the other pane stays");
    });
    // Once more, on the other side.
    click(cx, "fe-up-left");
    wait(cx, &page, "above home", loaded);
    page.read_with(cx, |p, _| {
        assert_eq!(p.tab().pane(Side::Left).path, home.parent().unwrap().to_string_lossy());
        assert_eq!(p.tab().active, Side::Left);
    });
}

#[gpui::test]
fn above_a_root_there_is_nothing_to_go_up_to(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    on_a_node(&root, &page, cx);
    let parent = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.tab().pane(Side::Left).parent());
    assert_eq!(parent(cx).as_deref(), Some("/"));
    page.update(cx, |p, cx| {
        p.tab_mut().pane_mut(Side::Left).path = "/".to_string();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(parent(cx), None);
    let before = names(&page, cx);
    click(cx, "fe-up-left");
    page.read_with(cx, |p, _| {
        let pane = p.tab().pane(Side::Left);
        assert_eq!(pane.path, "/");
        assert!(!pane.loading, "the folder is not listed again");
    });
    assert_eq!(names(&page, cx), before);
}

#[gpui::test]
fn the_new_folder_button_makes_a_folder_in_its_pane(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    // The left pane is on `work`, the right on the home folder.
    click(cx, "fe-new-folder-right");
    assert_eq!(modal_count(&root, cx), 1);
    assert_eq!(answer(&root, cx, "made"), None);
    finished(cx, &page, "Created directory 'made'.");
    assert!(home.join("made").is_dir());
    assert!(!home.join("work").join("made").exists());
    assert_eq!(page.read_with(cx, |p, _| p.tab().active), Side::Right);
}

#[gpui::test]
fn up_stands_before_the_path_and_new_folder_after_it(cx: &mut TestAppContext) {
    let (_root, _page, _home, cx) = open(cx, work);
    for width in [1600.0, 800.0] {
        cx.simulate_resize(gpui::size(px(width), px(600.0)));
        cx.run_until_parked();
        for (side, wanted) in [
            ("left", ["fe-up-left", "fe-path-left", "fe-new-folder-left", "fe-source-left", "fe-refresh-left"]),
            ("right", ["fe-up-right", "fe-path-right", "fe-new-folder-right", "fe-source-right", "fe-refresh-right"]),
        ] {
            let at = wanted.map(|s| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn at {width}")));
            for (a, b) in at.iter().zip(&at[1..]) {
                assert!(a.right() <= b.left(), "{width}, {side}: {at:?}");
            }
            let pane = cx.debug_bounds(if side == "left" { "fe-pane-left" } else { "fe-pane-right" }).unwrap();
            assert!(at[0].left() >= pane.left() && at[4].right() <= pane.right(), "{width}, {side}: inside the pane");
            assert!(at[1].size.width >= px(84.0), "{width}, {side}: the path keeps its room");
            assert_eq!(at[2].size, at[0].size, "{width}, {side}: New Folder is an icon, as Up is");
        }
    }
}

#[gpui::test]
fn the_sync_button_turns_dual_on_and_a_local_folder_never_goes_to_a_node(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    // One pane shown: the button is the way to the second.
    page.update(cx, |p, cx| p.toggle_dual(cx));
    assert!(!page.read_with(cx, |p, _| p.tab().dual));
    page.update_in(cx, |p, window, cx| p.mirror_to_other_pane(Side::Left, window, cx));
    assert!(page.read_with(cx, |p, _| p.tab().dual));
    // The right pane is on a node (a closed port: it fails to connect, which is not the point here).
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    let node = root.read_with(cx, |r, _| r.workspace().custom_node("127.0.0.1", Some(port), "tester", "made-up"));
    let tab = page.read_with(cx, |p, _| p.tab().id);
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Right, node.clone(), window, cx));
    wait(cx, &page, "the refusal", loaded);
    // Local to a node: the node keeps its own source and gets the path.
    page.update_in(cx, |p, window, cx| p.mirror_to_other_pane(Side::Left, window, cx));
    page.read_with(cx, |p, _| {
        assert!(p.tab().pane(Side::Left).target.is_local());
        assert!(p.tab().pane(Side::Right).target.is_local(), "a local folder means nothing on a node: the pane takes the source");
        assert!(p.tab().named_for.is_local());
    });
    // From the node to the local pane: the other pane takes the node.
    page.update_in(cx, |p, window, cx| p.switch_node(tab, Side::Left, node, window, cx));
    wait(cx, &page, "the refusal", loaded);
    page.update_in(cx, |p, window, cx| p.mirror_to_other_pane(Side::Left, window, cx));
    page.read_with(cx, |p, _| {
        assert!(!p.tab().pane(Side::Right).target.is_local());
        assert!(!p.tab().named_for.is_local(), "the tab is named after the node");
    });
}

// ---- the terminal beside a pane ----

fn use_cmd(root: &Entity<Root>, cx: &mut VisualTestContext) {
    let store = root.read_with(cx, |r, _| r.workspace().settings());
    nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.local_shell = "cmd.exe".into()).unwrap();
}

fn shells(root: &Entity<Root>, cx: &mut VisualTestContext) -> usize {
    root.read_with(cx, |r, _| r.workspace().explorer_shells().len())
}

fn cli_tabs(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> usize {
    page.read_with(cx, |p, _| p.tab().cli.tabs.len())
}

fn keyboard_in_terminal(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| page.read(cx).cli_has_keyboard(window, cx))
}

#[gpui::test]
fn the_cli_button_covers_a_pane_with_a_terminal_in_the_folder_of_the_other(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    assert!(cx.debug_bounds("fe-cli-right").is_some() && cx.debug_bounds("fe-cli-left").is_some());
    click(cx, "fe-cli-right");
    page.read_with(cx, |p, _| {
        let cli = &p.tab().cli;
        assert!(cli.shown && cli.side == Side::Right);
        assert_eq!(cli.tabs.len(), 1);
        assert_eq!(cli.tabs[0].dir, home.join("work").to_string_lossy());
        assert_eq!(cli.tabs[0].label, "work");
        assert_eq!(p.tab().active, Side::Left, "the file pane beside stays the active one");
    });
    assert!(cx.debug_bounds("fe-cli").is_some() && cx.debug_bounds("fe-cli-strip").is_some());
    assert!(cx.debug_bounds("fe-pane-right").is_none(), "the pane is covered");
    for gone in ["fe-cli-left", "fe-cli-right", "fe-mirror-left", "fe-mirror-right"] {
        assert!(cx.debug_bounds(gone).is_none(), "{gone} is not drawn while a terminal is shown");
    }
    // The terminal is the explorer's own: not an open session of the Nexus page.
    assert_eq!(shells(&root, cx), 1);
    assert_eq!(root.read_with(cx, |r, _| r.workspace().open_sessions().len()), 0);
    // The keyboard is the terminal's.
    cx.run_until_parked();
    assert!(keyboard_in_terminal(&page, cx));
}

#[gpui::test]
fn files_brings_the_pane_back_and_the_terminal_runs_on(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    click(cx, "fe-cli-files");
    assert!(cx.debug_bounds("fe-pane-right").is_some() && cx.debug_bounds("fe-cli").is_none());
    assert_eq!((cli_tabs(&page, cx), shells(&root, cx)), (1, 1), "hidden, not closed");
    assert!(!keyboard_in_terminal(&page, cx));
    // The same folder brings the same terminal forward; no second one.
    click(cx, "fe-cli-right");
    assert_eq!((cli_tabs(&page, cx), shells(&root, cx)), (1, 1));
    assert!(page.read_with(cx, |p, _| p.tab().cli.shown));
}

#[gpui::test]
fn terminal_tabs_are_added_duplicated_and_closed(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    click(cx, "fe-cli-new");
    assert_eq!(cli_tabs(&page, cx), 2);
    assert!(cx.debug_bounds("fe-cli-tab-0").is_some() && cx.debug_bounds("fe-cli-tab-1").is_some());
    page.update_in(cx, |p, window, cx| p.cli_duplicate(0, window, cx));
    page.read_with(cx, |p, _| {
        let labels: Vec<_> = p.tab().cli.tabs.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["work", "work (3)", "work"], "a copy goes after its source and takes the number");
        assert_eq!(p.tab().cli.active, 1);
    });
    assert_eq!(shells(&root, cx), 3);
    // `x` of a tab closes it and its session; the page stays on the terminal.
    click(cx, "fe-cli-close-0");
    assert_eq!((cli_tabs(&page, cx), shells(&root, cx)), (2, 2));
    assert!(page.read_with(cx, |p, _| p.tab().cli.shown));
    // The last one closed: the files come back.
    click(cx, "fe-cli-close-0");
    click(cx, "fe-cli-close-0");
    assert_eq!((cli_tabs(&page, cx), shells(&root, cx)), (0, 0));
    cx.run_until_parked();
    assert!(!page.read_with(cx, |p, _| p.tab().cli.shown));
    assert!(cx.debug_bounds("fe-pane-right").is_some());
}

#[gpui::test]
fn keys_typed_in_the_terminal_never_reach_the_file_list(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    cx.run_until_parked();
    assert!(keyboard_in_terminal(&page, cx));
    let before = (names(&page, cx), cursor(&page, cx));
    // None of these may act on the list: delete, rename, new, compress, move down.
    cx.simulate_keystrokes("d r n z j delete down");
    assert_eq!(modal_count(&root, cx), 0, "no dialog was asked for");
    assert_eq!((names(&page, cx), cursor(&page, cx)), before);
    // Ctrl+T steps through the terminal tabs, Ctrl+W closes one (not the explorer tab).
    click(cx, "fe-cli-new");
    cx.run_until_parked();
    assert_eq!(page.read_with(cx, |p, _| p.tab().cli.active), 1);
    cx.simulate_keystrokes("ctrl-t");
    assert_eq!(page.read_with(cx, |p, _| p.tab().cli.active), 0);
    cx.simulate_keystrokes("ctrl-shift-tab");
    assert_eq!(page.read_with(cx, |p, _| p.tab().cli.active), 1);
    cx.simulate_keystrokes("ctrl-w");
    assert_eq!(cli_tabs(&page, cx), 1);
    assert_eq!(page.read_with(cx, |p, _| p.tabs.len()), 1, "the File Explorer tab stays");
}

#[gpui::test]
fn what_needs_the_other_pane_is_refused_while_it_is_a_terminal(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    // A click on the file pane gives the keyboard back to the files.
    click(cx, "fe-pane-left");
    assert!(!keyboard_in_terminal(&page, cx));
    cx.simulate_keystrokes("c");
    assert_eq!(page.read_with(cx, |p, _| p.status_text()), Some(crate::explorer::cli::REFUSED.to_string()));
    assert_eq!(modal_count(&root, cx), 0);
    cx.simulate_keystrokes("m");
    assert_eq!(modal_count(&root, cx), 0);
    // Tab has no second file list to go to.
    cx.simulate_keystrokes("tab");
    assert_eq!(page.read_with(cx, |p, _| p.tab().active), Side::Left);
    // Ctrl+D (dual off) takes the terminal away; it runs on.
    cx.simulate_keystrokes("ctrl-d");
    assert!(!page.read_with(cx, |p, _| p.tab().cli.shown));
    assert_eq!(shells(&root, cx), 1);
}

#[gpui::test]
fn closing_a_file_explorer_tab_closes_its_terminals(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    assert_eq!(shells(&root, cx), 1);
    page.update_in(cx, |p, window, cx| p.close_tab(0, window, cx));
    assert_eq!(shells(&root, cx), 0);
    assert!(page.read_with(cx, |p, _| p.tabs.len() == 1 && !p.tab().cli.shown && p.tab().cli.tabs.is_empty()));
}

#[gpui::test]
fn a_shell_that_exits_takes_its_tab_and_the_files_come_back(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    let (workspace, id) = root.read_with(cx, |r, _| (r.workspace().clone(), r.workspace().explorer_shells()[0].id));
    wait(cx, &page, "the shell", |p| matches!(p.workspace.status(id), Some(nexus_core::connection::ConnectionStatus::Connected { .. })));
    workspace.send_bytes(&[id], b"exit\r");
    wait(cx, &page, "the end of the shell", |p| p.tab().cli.tabs.is_empty());
    cx.run_until_parked();
    assert!(!page.read_with(cx, |p, _| p.tab().cli.shown));
    assert!(cx.debug_bounds("fe-pane-right").is_some());
    assert_eq!(shells(&root, cx), 0);
}

#[gpui::test]
fn a_shell_that_exits_with_tabs_left_hands_the_keyboard_to_another_terminal(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    click(cx, "fe-cli-right");
    click(cx, "fe-cli-new");
    cx.run_until_parked();
    assert!(keyboard_in_terminal(&page, cx));
    let (workspace, id) = root.read_with(cx, |r, _| {
        let w = r.workspace().clone();
        let id = w.explorer_shells().iter().map(|s| s.id).max().unwrap();
        (w, id)
    });
    wait(cx, &page, "the shell", |p| matches!(p.workspace.status(id), Some(nexus_core::connection::ConnectionStatus::Connected { .. })));
    workspace.send_bytes(&[id], b"exit\r");
    wait(cx, &page, "one terminal left", |p| p.tab().cli.tabs.len() == 1);
    cx.run_until_parked();
    cx.run_until_parked();
    assert!(page.read_with(cx, |p, _| p.tab().cli.shown), "the terminal is still shown");
    assert!(keyboard_in_terminal(&page, cx), "the keyboard did not fall to the file list");
    // So a key typed now is still the terminal's.
    cx.simulate_keystrokes("d");
    assert_eq!(modal_count(&root, cx), 0);
}

/// The keyboard moves in the dialog: the panes behind it stay as they are.
#[gpui::test]
fn tab_moves_in_the_explorers_dialogs(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    let got: std::rc::Rc<std::cell::RefCell<Vec<(String, String)>>> = Default::default();
    let log = got.clone();
    cx.update(|window, cx| {
        CredentialsDialog::open(window, cx, "Credentials".into(), "Connect", "root".into(), "old".into(), move |user, password, _, _| {
            log.borrow_mut().push((user, password));
        })
    });
    cx.run_until_parked();
    // It opens on the password.
    cx.simulate_keystrokes("shift-tab ctrl-a");
    cx.simulate_input("me");
    cx.simulate_keystrokes("tab ctrl-a");
    cx.simulate_input("new");
    press_and_release(cx, "enter");
    assert_eq!(*got.borrow(), [("me".to_string(), "new".to_string())]);

    cx.update(|window, cx| AppearanceDialog::open(window, cx, page.clone()));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab tab");
    press_and_release(cx, "space");
    assert_eq!(page.read_with(cx, |p, _| p.prefs().density), Density::Large);
    // Backwards from the first tile: Close.
    cx.simulate_keystrokes("shift-tab shift-tab shift-tab");
    press_and_release(cx, "enter");
    assert_eq!(modal_count(&root, cx), 0);
    assert_eq!(page.read_with(cx, |p, _| p.tab().active), Side::Left);
}

#[gpui::test]
fn enter_on_the_cancel_of_a_prompt_cancels(cx: &mut TestAppContext) {
    let (root, _page, _home, cx) = open(cx, work);
    let got: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let log = got.clone();
    cx.update(|window, cx| {
        PromptDialog::open_path(window, cx, "/tmp".into(), false, move |path, _, _| log.borrow_mut().push(path));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    press_and_release(cx, "enter");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(got.borrow().is_empty());
}

// ---- the look (`look.rs`) ----

#[gpui::test]
fn a_marked_row_has_a_tick_and_the_cursor_a_ring(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let ring = |cx: &mut VisualTestContext| cx.debug_bounds("fe-ring-left").map(|b| f32::from(b.center().y));
    let row = |cx: &mut VisualTestContext, selector: &'static str| f32::from(cx.debug_bounds(selector).unwrap().center().y);
    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    assert_eq!(ring(cx), Some(row(cx, "fe-row-left-1")));
    assert!(cx.debug_bounds("fe-ring-right").is_none(), "the cursor shows in the active pane alone");
    assert!(cx.debug_bounds("fe-tick-left-1").is_none());
    // Marked, with the cursor on it: both show.
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-tick-left-1").is_some());
    assert_eq!(ring(cx), Some(row(cx, "fe-row-left-1")));
    // Two marked rows, the cursor on the last.
    cx.simulate_keystrokes("shift-down");
    cx.run_until_parked();
    assert_eq!(ring(cx), Some(row(cx, "fe-row-left-2")));
    assert!(cx.debug_bounds("fe-tick-left-1").is_some() && cx.debug_bounds("fe-tick-left-2").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-tick-left-1").is_none() && ring(cx).is_none());
}

#[gpui::test]
fn the_highlight_leaves_a_gap_and_the_row_keeps_its_height(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let (row, ring) = (cx.debug_bounds("fe-row-left-0").unwrap(), cx.debug_bounds("fe-ring-left").unwrap());
    assert_eq!((row.size.height, ring.size.height), (px(28.0), px(26.0)));
    assert_eq!((ring.top() - row.top(), ring.size.width), (px(1.0), row.size.width));
}

#[gpui::test]
fn a_click_at_the_very_edge_of_a_row_picks_it(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let row = cx.debug_bounds("fe-row-left-2").unwrap();
    // Between two highlights.
    cx.simulate_mouse_down(point(row.center().x, row.bottom() - px(0.5)), MouseButton::Left, Modifiers::default());
    assert_eq!(cursor(&page, cx), Some(2));
    cx.simulate_mouse_down(point(row.center().x, row.bottom() + px(0.5)), MouseButton::Left, Modifiers::default());
    assert_eq!(cursor(&page, cx), Some(3));
}

#[gpui::test]
fn the_panes_are_sheets_with_the_same_gap_around_them(cx: &mut TestAppContext) {
    let (_root, _page, _home, cx) = open(cx, work);
    let [frame, left, right] = ["body", "fe-pane-left", "fe-pane-right"].map(|s| cx.debug_bounds(s).unwrap());
    // Inside the 1 px line of the page's frame.
    assert_eq!(left.left() - frame.left(), px(PANEL_GAP + 1.0));
    assert_eq!(frame.right() - right.right(), px(PANEL_GAP + 1.0));
    assert_eq!(right.left() - left.right(), px(PANEL_GAP));
    let strip_end = cx.debug_bounds("fe-new-tab").unwrap().bottom();
    assert_eq!(left.top() - strip_end, px(PANEL_GAP));
}

#[gpui::test]
fn the_accent_edge_is_where_the_keyboard_is(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    use_cmd(&root, cx);
    in_work(&page, &home, cx);
    let lit = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        page.read_with(cx, |p, _| p.lit_side())
    };
    assert_eq!(lit(cx), Some(Side::Left));
    cx.simulate_keystrokes("tab");
    assert_eq!(lit(cx), Some(Side::Right));
    cx.simulate_keystrokes("tab");
    // A terminal in the other pane has the keyboard, then the files again.
    click(cx, "fe-cli-right");
    assert_eq!(lit(cx), Some(Side::Right));
    click(cx, "fe-list-left");
    assert_eq!(lit(cx), Some(Side::Left));
    click(cx, "fe-cli-files");
    // One pane: nothing to tell apart.
    cx.simulate_keystrokes("ctrl-d");
    assert_eq!(lit(cx), None);
}

// ---- the buttons and the Windows items of the row menu ----

/// The buttons of the menu of the row `name`: name, hint, whether it is on.
fn menu_buttons(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext, name: &str) -> Vec<(String, String, bool)> {
    use crate::widgets::menu::MenuItem;
    let index = names(page, cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name}"));
    let items = page.update(cx, |p, cx| p.row_menu_items(Side::Left, index, cx)).expect("a menu");
    let Some(MenuItem::Buttons(buttons)) = items.first() else { panic!("no buttons") };
    buttons.iter().map(|b| (b.label.to_string(), b.hint.to_string(), b.enabled)).collect()
}

#[gpui::test]
fn the_row_menu_begins_with_buttons_and_ends_with_what_windows_shows(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    for name in ["beta.txt", "alpha"] {
        let menu = menu_labels(&page, cx, name);
        assert_eq!(menu[..2], ["Cut + Copy + Rename + Delete", "-"], "{name}");
        assert!(menu[2].starts_with("Open"), "{name}");
        if cfg!(windows) {
            assert_eq!(menu[menu.len() - 3..], ["-", "Show in Windows File Explorer|", "Properties|Alt+Enter"], "{name}");
        }
        // What is a button is not a row too, and no divider is doubled.
        assert!(!menu[1..].iter().any(|l| ["Copy to Clipboard", "Rename", "Delete"].iter().any(|b| l.starts_with(b))), "{menu:?}");
        assert!(menu.windows(2).all(|w| w != ["-", "-"]), "{menu:?}");
    }
    // The way up is not a file.
    let up = menu_labels(&page, cx, "..");
    assert_eq!((up[0].as_str(), up.last().unwrap().as_str()), ("Open|Enter", "Refresh|"));
}

#[gpui::test]
fn the_buttons_say_how_many_and_rename_takes_one(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let button = |label: &str, hint: &str, on| (label.to_string(), hint.to_string(), on);
    assert_eq!(
        menu_buttons(&page, cx, "beta.txt"),
        [
            button("Cut", "Cut (Ctrl+X)", true),
            button("Copy", "Copy to Clipboard (Ctrl+C)", true),
            button("Rename", "Rename (R)", true),
            button("Delete", "Delete (Del)", true),
        ]
    );
    cx.simulate_keystrokes("home j j shift-down");
    assert_eq!(
        menu_buttons(&page, cx, "beta.txt"),
        [
            button("Cut", "Cut 2 items (Ctrl+X)", true),
            button("Copy", "Copy 2 items to Clipboard (Ctrl+C)", true),
            button("Rename", "Rename takes one item at a time", false),
            button("Delete", "Delete 2 items (Del)", true),
        ]
    );
}

/// Opens the menu of the row `name` and presses its button number `button`.
fn press_button(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext, name: &str, button: &'static str) {
    let index = names(page, cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name}"));
    let at = point(px(200.0), px(120.0));
    cx.update(|window, cx| page.update(cx, |p, cx| p.row_menu(Side::Left, index, at, window, cx)));
    cx.run_until_parked();
    click(cx, button);
    cx.run_until_parked();
}

#[gpui::test]
fn the_buttons_do_what_their_keys_do(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let file = home.join("work").join("beta.txt");
    press_button(&page, cx, "beta.txt", "popup-menu-button-0-0");
    assert_eq!(clipboard_files(cx), (vec![file.clone()], true));
    press_button(&page, cx, "beta.txt", "popup-menu-button-0-1");
    assert_eq!(clipboard_files(cx), (vec![file.clone()], false));
    assert_eq!(modal_count(&root, cx), 0);
    press_button(&page, cx, "beta.txt", "popup-menu-button-0-2");
    assert!(top_modal::<PromptDialog>(&root, cx).is_some(), "the new name is asked for");
    cx.simulate_keystrokes("escape");
    // Delete asks, and No leaves the file.
    press_button(&page, cx, "beta.txt", "popup-menu-button-0-3");
    assert_eq!(modal_count(&root, cx), 1);
    cx.simulate_keystrokes("n");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(file.exists());
}

#[gpui::test]
fn alt_enter_shows_the_properties_of_the_marked_files(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let fake = with_fake(&page, vec![], cx);
    cx.simulate_keystrokes("home alt-enter");
    assert_eq!(status(&page, cx), "No item selected.");
    cx.simulate_keystrokes("j j alt-enter");
    cx.simulate_keystrokes("shift-down alt-enter");
    assert_eq!(*fake.calls.lock().unwrap(), ["properties beta.txt", "properties beta.txt, gamma.log"]);
}

#[gpui::test]
fn show_in_windows_explorer_takes_the_marked_files(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let fake = with_fake(&page, vec![], cx);
    cx.simulate_keystrokes("home j j shift-down");
    page.update(cx, |p, cx| p.show_in_explorer(Side::Left, cx));
    until(cx, "the call", |_| (!fake.calls.lock().unwrap().is_empty()).then_some(()));
    assert_eq!(*fake.calls.lock().unwrap(), ["show beta.txt, gamma.log"]);
}

#[gpui::test]
fn what_windows_cannot_show_is_told(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let fake = Arc::new(Fake { blind: true, ..Default::default() });
    page.update(cx, |p, _| p.set_launcher(fake));
    cx.simulate_keystrokes("home j j alt-enter");
    wait(cx, &page, "the word", |p| p.status_text().as_deref() == Some("Windows could not show the properties of 'beta.txt'."));
    page.update(cx, |p, cx| p.show_in_explorer(Side::Left, cx));
    wait(cx, &page, "the word", |p| p.status_text().as_deref() == Some("Windows Explorer could not show 'beta.txt'."));
}

#[gpui::test]
fn windows_shows_nothing_of_a_node(cx: &mut TestAppContext) {
    let (root, page, _home, cx) = open(cx, work);
    on_a_node(&root, &page, cx);
    let fake = with_fake(&page, vec![], cx);
    let menu = menu_labels(&page, cx, "a.txt");
    assert_eq!(menu[0], "Cut + Copy + Rename + Delete");
    assert_eq!(menu.last().unwrap(), "Refresh|");
    cx.simulate_keystrokes("alt-enter");
    assert_eq!(status(&page, cx), "Windows knows only the files of this computer.");
    assert!(fake.calls.lock().unwrap().is_empty());
}

// ---- files of OneDrive ----

/// Whether the menu of the row `name` has Free up space, and whether it is on.
fn free_up_item(page: &Entity<ExplorerPage>, cx: &mut VisualTestContext, name: &str) -> Option<bool> {
    use crate::widgets::menu::MenuItem;
    let index = names(page, cx).iter().position(|n| n == name).unwrap_or_else(|| panic!("no {name}"));
    let items = page.update(cx, |p, cx| p.row_menu_items(Side::Left, index, cx)).expect("a menu");
    items.iter().find_map(|item| match item {
        MenuItem::Action { label, enabled, .. } if label.starts_with("Free up space") => Some(*enabled),
        _ => None,
    })
}

fn with_cloud(page: &Entity<ExplorerPage>, cloud: CloudSpace, stuck: usize, cx: &mut VisualTestContext) -> Arc<Fake> {
    let fake = Arc::new(Fake { cloud, stuck, ..Default::default() });
    let launcher = fake.clone();
    page.update(cx, |p, _| p.set_launcher(launcher));
    fake
}

#[cfg(windows)]
#[gpui::test]
fn free_up_space_is_offered_for_files_of_a_cloud_only(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    with_cloud(&page, CloudSpace::NotCloud, 0, cx);
    assert_eq!(free_up_item(&page, cx, "beta.txt"), None);
    with_cloud(&page, CloudSpace::OnlineOnly, 0, cx);
    assert_eq!(free_up_item(&page, cx, "beta.txt"), Some(false), "there is nothing to free");
    with_cloud(&page, CloudSpace::OnDisk, 0, cx);
    assert_eq!(free_up_item(&page, cx, "beta.txt"), Some(true));
    assert_eq!(free_up_item(&page, cx, "alpha"), Some(true));
    assert_eq!(free_up_item(&page, cx, ".."), None);
    // Above what Windows shows, in one group with it.
    let menu = menu_labels(&page, cx, "beta.txt");
    assert_eq!(menu[menu.len() - 4..], ["-", "Free up space|", "Show in Windows File Explorer|", "Properties|Alt+Enter"]);
    cx.simulate_keystrokes("home j j shift-down");
    let menu = menu_labels(&page, cx, "beta.txt");
    assert_eq!(menu[menu.len() - 3], "Free up space (2 items)|");
    // Nothing on a node is of a cloud of this computer.
    on_a_node(&root, &page, cx);
    assert_eq!(free_up_item(&page, cx, "a.txt"), None);
}

#[gpui::test]
fn free_up_space_asks_for_the_marked_files(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let fake = with_cloud(&page, CloudSpace::OnDisk, 0, cx);
    cx.simulate_keystrokes("home j j");
    page.update(cx, |p, cx| p.free_up_space(Side::Left, cx));
    let said = |text: &'static str| move |p: &ExplorerPage| p.status_text().as_deref() == Some(text);
    wait(cx, &page, "the word", said("Freeing up space: 'beta.txt'. It is online only when done."));
    cx.simulate_keystrokes("shift-down");
    page.update(cx, |p, cx| p.free_up_space(Side::Left, cx));
    wait(cx, &page, "the word", said("Freeing up space: 2 items. They are online only when done."));
    assert_eq!(*fake.calls.lock().unwrap(), ["free beta.txt", "free beta.txt, gamma.log"]);
}

#[gpui::test]
fn space_that_cannot_be_freed_is_told(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    with_cloud(&page, CloudSpace::OnDisk, 1, cx);
    let said = |text: &'static str| move |p: &ExplorerPage| p.status_text().as_deref() == Some(text);
    cx.simulate_keystrokes("home j j");
    page.update(cx, |p, cx| p.free_up_space(Side::Left, cx));
    wait(cx, &page, "the word", said("Could not free up the space of 'beta.txt'."));
    cx.simulate_keystrokes("shift-down");
    page.update(cx, |p, cx| p.free_up_space(Side::Left, cx));
    wait(cx, &page, "the word", said("Could not free up the space of 1 of 2 items."));
}

// ---- the Type and Size columns ----

/// `work` with something in its folder: `alpha` holds 5000 bytes, a level
/// down, and `zeta` more than that.
fn work_with_sizes(home: &Path) {
    work(home);
    let work = home.join("work");
    std::fs::create_dir_all(work.join("alpha").join("deep")).unwrap();
    std::fs::write(work.join("alpha").join("deep").join("data"), vec![0u8; 5000]).unwrap();
    std::fs::create_dir_all(work.join("mid")).unwrap();
    std::fs::create_dir_all(work.join("zeta")).unwrap();
    std::fs::write(work.join("zeta").join("data"), vec![0u8; 40_000]).unwrap();
}

/// The Type and the Size of the row `name` of the left pane.
fn type_and_size(page: &ExplorerPage, name: &str) -> (String, String) {
    let pane = page.tab().pane(Side::Left);
    let entry = pane.state.shown().iter().find(|e| e.name == name).unwrap_or_else(|| panic!("no {name}"));
    (nexus_core::files::file_type::type_name(entry).to_string(), page.size_text(pane, entry))
}

fn sized(name: &'static str, size: &'static str) -> impl Fn(&ExplorerPage) -> bool {
    move |page| loaded(page) && type_and_size(page, name).1 == size
}

#[gpui::test]
fn the_columns_are_name_modified_type_and_size(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work_with_sizes);
    in_work(&page, &home, cx);
    // One pane, wide enough for all of them.
    cx.simulate_keystrokes("ctrl-d");
    cx.run_until_parked();
    let bounds = |cx: &mut VisualTestContext, name: String| {
        let selector: &'static str = Box::leak(name.into_boxed_str());
        cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector}"))
    };
    let heads = ["name", "modified", "type", "size"].map(|key| bounds(cx, format!("fe-sort-left-{key}")));
    assert!(heads.windows(2).all(|two| two[0].right() <= two[1].left()), "{heads:?}");
    // Every column stands under its head: the texts from the left, the sizes to the right edge.
    let cells = ["modified", "type", "size"].map(|key| bounds(cx, format!("fe-{key}-left-1")));
    assert_eq!(cells[0].left(), heads[1].left());
    assert_eq!(cells[1].left(), heads[2].left());
    assert_eq!(cells[2].right(), heads[3].right());
    let row = bounds(cx, "fe-row-left-1".to_string());
    assert!(row.right() - cells[2].right() <= px(8.0), "the size ends the row");
}

#[gpui::test]
fn a_folder_shows_what_it_holds(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work_with_sizes);
    in_work(&page, &home, cx);
    wait(cx, &page, "the size of alpha", sized("alpha", "4.9 KB"));
    wait(cx, &page, "the size of mid", sized("mid", "0 B"));
    wait(cx, &page, "the size of zeta", sized("zeta", "39 KB"));
    page.read_with(cx, |p, _| {
        assert_eq!(type_and_size(p, "alpha").0, "Folder");
        assert_eq!(type_and_size(p, "gamma.log").1, "2.9 KB");
        assert_eq!(type_and_size(p, "beta.txt").1, "5 B");
        assert_eq!(type_and_size(p, ".."), (String::new(), String::new()));
    });
}

#[gpui::test]
fn a_folder_is_counted_again_when_something_changed_in_it(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work_with_sizes);
    in_work(&page, &home, cx);
    wait(cx, &page, "the size of alpha", sized("alpha", "4.9 KB"));
    // Behind the page's back: seen with Refresh.
    std::fs::write(home.join("work").join("alpha").join("more"), vec![0u8; 5240]).unwrap();
    page.update(cx, |p, cx| p.refresh(Side::Left, cx));
    wait(cx, &page, "the size after Refresh", sized("alpha", "10 KB"));
    // By the page itself, inside of the folder: seen on the way up.
    let index = names(&page, cx).iter().position(|n| n == "gamma.log").unwrap();
    page.update(cx, |p, _| p.tab_mut().pane_mut(Side::Left).state.focus_index(index));
    cx.simulate_keystrokes("ctrl-c");
    let alpha = home.join("work").join("alpha").to_string_lossy().into_owned();
    page.update(cx, |p, cx| p.go_to(Side::Left, alpha, cx));
    wait(cx, &page, "alpha", loaded);
    cx.simulate_keystrokes("ctrl-v");
    wait(cx, &page, "the copy", |p| loaded(p) && p.names(Side::Left).iter().any(|n| n == "gamma.log"));
    in_work(&page, &home, cx);
    wait(cx, &page, "the size after the copy", sized("alpha", "13 KB"));
}

#[gpui::test]
fn sorted_by_size_the_folders_go_by_what_they_hold(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work_with_sizes);
    in_work(&page, &home, cx);
    // On "mid".
    cx.simulate_keystrokes("home j j");
    let on = |page: &Entity<ExplorerPage>, cx: &mut VisualTestContext| {
        page.read_with(cx, |p, _| p.tab().pane(Side::Left).state.cursor_entry().map(|e| e.name.clone()))
    };
    assert_eq!(on(&page, cx).as_deref(), Some("mid"));
    click(cx, "fe-sort-left-size");
    wait(cx, &page, "the order", |p| p.names(Side::Left) == ["..", "mid", "alpha", "zeta", "beta.txt", "gamma.log"]);
    click(cx, "fe-sort-left-size");
    wait(cx, &page, "the other order", |p| p.names(Side::Left) == ["..", "zeta", "alpha", "mid", "gamma.log", "beta.txt"]);
    assert_eq!(on(&page, cx).as_deref(), Some("mid"));
    // A list that comes later is in that order too.
    page.update(cx, |p, cx| p.refresh(Side::Left, cx));
    wait(cx, &page, "the list", loaded);
    assert_eq!(names(&page, cx), ["..", "zeta", "alpha", "mid", "gamma.log", "beta.txt"]);
}

#[gpui::test]
fn sorted_by_type_from_its_head(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, |home| {
        let work = home.join("work");
        std::fs::create_dir_all(work.join("sub")).unwrap();
        for name in ["a.zzqq2", "b.zzqq1", "c.zzqq2"] {
            std::fs::write(work.join(name), b"x").unwrap();
        }
    });
    in_work(&page, &home, cx);
    cx.simulate_keystrokes("ctrl-d");
    cx.run_until_parked();
    click(cx, "fe-sort-left-type");
    assert_eq!(page.read_with(cx, |p, _| p.status_text()), Some("Sorted by type, ascending.".to_string()));
    assert_eq!(names(&page, cx), ["..", "sub", "b.zzqq1", "a.zzqq2", "c.zzqq2"]);
}

#[gpui::test]
fn folders_on_a_node_are_not_counted(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work_with_sizes);
    in_work(&page, &home, cx);
    wait(cx, &page, "the size of alpha", sized("alpha", "4.9 KB"));
    on_a_node(&root, &page, cx);
    page.update(cx, |p, cx| {
        let pane = p.tab_mut().pane_mut(Side::Left);
        let dir = nexus_core::files::FileEntry { name: "lib".into(), path: "/srv/lib".into(), ..nexus_core::files::FileEntry::parent("/") };
        pane.state.set_entries(vec![dir], SortKey::Name, false);
        cx.notify();
    });
    cx.run_until_parked();
    page.read_with(cx, |p, _| assert_eq!(type_and_size(p, "lib"), ("Folder".to_string(), "\u{2013}".to_string())));
}

#[gpui::test]
fn a_count_stops_when_its_folder_is_left(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work_with_sizes);
    in_work(&page, &home, cx);
    wait(cx, &page, "the size of zeta", sized("zeta", "39 KB"));
    let work = home.join("work").to_string_lossy().into_owned();
    page.update(cx, |p, cx| {
        p.sizes.touched(&work);
        p.want_sizes(cx);
        let walking = p.sizes.walking();
        assert_eq!(walking.len(), 3, "{walking:?}");
        assert!(walking.iter().any(|path| path.ends_with("alpha")), "{walking:?}");
        p.go_to(Side::Left, home.join("work").join("mid").to_string_lossy().into_owned(), cx);
        p.want_sizes(cx);
        let walking = p.sizes.walking();
        assert!(!walking.iter().any(|path| path.ends_with("alpha")), "{walking:?}");
    });
}

// ---- the sidebar of places ----

use std::collections::HashMap;

use nexus_core::files::{DriveInfo, DriveKind, DriveSpace, LocalDrive, UserFolder};

use crate::explorer::places::PlacesSource;

const GB: u64 = 1 << 30;

/// A computer with the drives C, D and Z. Z is on another one and says
/// nothing for as long as `dead` is locked.
struct FakePlaces {
    folders: Vec<(UserFolder, String)>,
    clouds: Vec<String>,
    free: Mutex<HashMap<char, u64>>,
    dead: Mutex<()>,
    asked: Mutex<Vec<char>>,
}

impl PlacesSource for FakePlaces {
    fn drives(&self) -> Vec<LocalDrive> {
        let kind = |letter| if letter == 'Z' { DriveKind::Network } else { DriveKind::Disk };
        ['C', 'D', 'Z'].map(|letter| LocalDrive { letter, kind: kind(letter) }).to_vec()
    }
    fn drive_info(&self, drive: LocalDrive) -> DriveInfo {
        self.asked.lock().unwrap().push(drive.letter);
        if drive.letter == 'Z' {
            drop(self.dead.lock().unwrap());
        }
        let free = self.free.lock().unwrap()[&drive.letter];
        DriveInfo { label: String::new(), space: Some(DriveSpace { total: 100 * GB, free }) }
    }
    fn folders(&self) -> Vec<(UserFolder, String)> {
        self.folders.clone()
    }
    fn clouds(&self) -> Vec<String> {
        self.clouds.clone()
    }
}

/// `home/work` is the desktop, `home/cloud` the folder of OneDrive.
fn with_places(page: &Entity<ExplorerPage>, home: &Path, cx: &mut VisualTestContext) -> Arc<FakePlaces> {
    let at = |name: &str| home.join(name).to_string_lossy().into_owned();
    std::fs::create_dir_all(home.join("cloud")).unwrap();
    let fake = Arc::new(FakePlaces {
        folders: vec![(UserFolder::Desktop, at("work"))],
        clouds: vec![at("cloud")],
        free: Mutex::new([('C', 5 * GB), ('D', 75 * GB), ('Z', GB)].into()),
        dead: Mutex::new(()),
        asked: Mutex::default(),
    });
    let source = fake.clone();
    page.update(cx, |p, cx| {
        p.set_places(source);
        cx.notify();
    });
    fake
}

/// What is free on the drive `letter`, once it said so.
fn free(page: &ExplorerPage, letter: char) -> Option<u64> {
    page.places.info.get(&letter)?.space.map(|space| space.free)
}

#[gpui::test]
fn the_sidebar_needs_one_pane_on_this_computer(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    let fake = with_places(&page, &home, cx);
    let side = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        page.read_with(cx, |p, _| p.places_side())
    };
    assert_eq!(side(cx), None);
    assert!(fake.asked.lock().unwrap().is_empty(), "nothing is asked for a sidebar that is not there");
    cx.simulate_keystrokes("ctrl-d");
    assert_eq!(side(cx), Some(Side::Left));
    // The other pane, in its place.
    cx.simulate_keystrokes("tab");
    assert_eq!(side(cx), Some(Side::Right));
    cx.simulate_keystrokes("tab");
    on_a_node(&root, &page, cx);
    assert_eq!(side(cx), None);
    // The other one is on this computer still.
    cx.simulate_keystrokes("tab");
    assert_eq!(side(cx), Some(Side::Right));
}

#[gpui::test]
fn a_drive_that_does_not_answer_holds_nobody_up(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let fake = with_places(&page, &home, cx);
    let dead = fake.dead.lock().unwrap();
    cx.simulate_keystrokes("ctrl-d");
    wait(cx, &page, "C and D", |p| free(p, 'C') == Some(5 * GB) && free(p, 'D') == Some(75 * GB));
    assert_eq!(page.read_with(cx, |p, _| p.places.drives.len()), 3, "Z has its row");
    // Refresh asks again, but not the one that has yet to answer.
    fake.free.lock().unwrap().insert('C', 4 * GB);
    page.update(cx, |p, cx| p.refresh(Side::Left, cx));
    wait(cx, &page, "C anew", |p| free(p, 'C') == Some(4 * GB));
    assert_eq!(page.read_with(cx, |p, _| free(p, 'Z')), None);
    drop(dead);
    wait(cx, &page, "Z", |p| free(p, 'Z') == Some(GB));
    assert_eq!(fake.asked.lock().unwrap().iter().filter(|letter| **letter == 'Z').count(), 1);
}

#[gpui::test]
fn the_drives_are_left_alone_while_another_page_is_in_front(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    let fake = with_places(&page, &home, cx);
    cx.simulate_keystrokes("ctrl-d");
    wait(cx, &page, "the drives", |p| ['C', 'D', 'Z'].iter().all(|letter| free(p, *letter).is_some()));
    let asked = fake.asked.lock().unwrap().len();
    root.update(cx, |r, cx| r.select_page(Page::Nexus, cx));
    cx.run_until_parked();
    // Due again, and drawn, as every page is with the window.
    page.update(cx, |p, cx| {
        p.places.outdated();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(fake.asked.lock().unwrap().len(), asked);
    root.update(cx, |r, cx| r.select_page(Page::FileExplorer, cx));
    cx.run_until_parked();
    assert!(fake.asked.lock().unwrap().len() > asked);
}

/// One pane, in `home`, with every answer there.
fn one_pane(page: &Entity<ExplorerPage>, home: &Path, cx: &mut VisualTestContext) -> Arc<FakePlaces> {
    let fake = with_places(page, home, cx);
    cx.simulate_keystrokes("ctrl-d");
    wait(cx, page, "the places", |p| !p.places.folders.is_empty() && ['C', 'D', 'Z'].iter().all(|l| free(p, *l).is_some()));
    fake
}

/// Nobody touches the page, and the numbers follow all the same. The clock of
/// the test runs ahead of the real one, as a timer that rings a little early.
#[gpui::test]
fn the_drives_are_asked_again_every_ten_seconds(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let fake = one_pane(&page, &home, cx);
    for gb in [4, 3] {
        fake.free.lock().unwrap().insert('C', gb * GB);
        cx.executor().advance_clock(Duration::from_secs(10));
        wait(cx, &page, "C anew", |p| free(p, 'C') == Some(gb * GB));
    }
}

#[gpui::test]
fn a_place_opens_in_the_pane(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let at = |name: &str| home.join(name).to_string_lossy().into_owned();
    cx.simulate_keystrokes("ctrl-l");
    one_pane(&page, &home, cx);
    let right = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.tab().pane(Side::Right).path.clone());
    // What is typed in the filter is for the folder that is left.
    cx.simulate_keystrokes("/");
    cx.run_until_parked();
    cx.simulate_input("wor");
    for (place, dir) in [("fe-place-desktop", at("work")), ("fe-place-cloud-0", at("cloud")), ("fe-place-home", home.to_string_lossy().into_owned())] {
        click(cx, place);
        wait(cx, &page, place, loaded);
        assert_eq!(right(cx), dir);
        assert!(!page.read_with(cx, |p, _| p.tab().pane(Side::Right).state.filtering()));
    }
    // The keyboard is the list's.
    cx.simulate_keystrokes("j");
    assert_eq!(page.read_with(cx, |p, _| p.tab().pane(Side::Right).state.cursor()), Some(1));
    assert_eq!(path(&page, cx), home.to_string_lossy(), "the pane that is not shown stays");
    // Two panes, and a node: no sidebar.
    cx.simulate_keystrokes("ctrl-d");
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-places").is_none());
}

/// Three thirds are a little more than the whole in `f32`, at some widths.
#[gpui::test]
fn the_folders_stand_three_to_a_row_at_every_width(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    one_pane(&page, &home, cx);
    let folders = UserFolder::ALL.map(|folder| (folder, home.join(folder.name()).to_string_lossy().into_owned())).to_vec();
    let free = Mutex::new([('C', GB), ('D', GB), ('Z', GB)].into());
    let fake = FakePlaces { folders, clouds: Vec::new(), free, dead: Mutex::new(()), asked: Mutex::default() };
    page.update(cx, |p, cx| {
        p.set_places(Arc::new(fake));
        cx.notify();
    });
    wait(cx, &page, "the folders", |p| p.places.folders.len() == 6);
    for width in 200..=350 {
        page.update(cx, |p, cx| {
            p.places.width = Some(width as f32);
            cx.notify();
        });
        cx.run_until_parked();
        let mut at = |name: &'static str| cx.debug_bounds(name).unwrap().origin;
        let (desktop, downloads, documents) = (at("fe-place-desktop"), at("fe-place-downloads"), at("fe-place-documents"));
        let (pictures, videos) = (at("fe-place-pictures"), at("fe-place-videos"));
        assert_eq!((desktop.y, desktop.y), (downloads.y, documents.y), "{width} px");
        assert!(pictures.y > desktop.y && pictures.y == videos.y, "{width} px");
        assert_eq!((pictures.x, videos.x), (desktop.x, documents.x), "{width} px");
    }
}

#[gpui::test]
fn the_bar_of_a_drive_is_as_long_as_it_is_full(cx: &mut TestAppContext) {
    let (_root, page, home, cx) = open(cx, work);
    let fake = with_places(&page, &home, cx);
    let dead = fake.dead.lock().unwrap();
    cx.simulate_keystrokes("ctrl-d");
    wait(cx, &page, "C and D", |p| free(p, 'C').is_some() && free(p, 'D').is_some());
    let width = |cx: &mut VisualTestContext, selector: &'static str| cx.debug_bounds(selector).map(|b| f32::from(b.size.width));
    let track = width(cx, "fe-place-track-C").unwrap();
    assert!(track > 100.0, "{track}");
    assert!((width(cx, "fe-place-bar-C").unwrap() - track * 0.95).abs() <= 1.0);
    assert!((width(cx, "fe-place-bar-D").unwrap() - track * 0.25).abs() <= 1.0);
    // The one that says nothing has its row, and no bar.
    assert!(width(cx, "fe-place-drive-Z").is_some());
    assert_eq!(width(cx, "fe-place-track-Z"), None);
    drop(dead);
}

/// The pinned folders, as they are in the settings.
fn pinned(root: &Entity<Root>, cx: &mut VisualTestContext) -> Vec<String> {
    root.read_with(cx, |r, _| r.workspace().settings().lock().unwrap().get().file_explorer_pins.clone())
}

#[gpui::test]
fn a_folder_is_pinned_and_let_go(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    in_work(&page, &home, cx);
    let alpha = home.join("work").join("alpha").to_string_lossy().into_owned();
    // Only a folder, and only one.
    let offers = |cx: &mut VisualTestContext, name: &str| {
        menu_labels(&page, cx, name).into_iter().filter(|label| label.contains("Sidebar")).collect::<Vec<_>>()
    };
    assert_eq!(offers(cx, "alpha"), ["Pin to Sidebar|"]);
    assert!(offers(cx, "beta.txt").is_empty() && offers(cx, "..").is_empty());
    page.update(cx, |p, cx| p.set_pin(alpha.clone(), true, cx));
    until(cx, "the pin", |cx| (!pinned(&root, cx).is_empty()).then_some(()));
    // Pinned once, however often it is.
    page.update(cx, |p, cx| p.set_pin(format!("{alpha}{}", std::path::MAIN_SEPARATOR), true, cx));
    wait(cx, &page, "the word", |p| p.status_text().is_some());
    assert_eq!(pinned(&root, cx).len(), 1);
    assert_eq!(offers(cx, "alpha"), ["Unpin from Sidebar|"]);
    one_pane(&page, &home, cx);
    click(cx, "fe-place-pin-0");
    wait(cx, &page, "alpha", loaded);
    assert_eq!(path(&page, cx).trim_end_matches(std::path::MAIN_SEPARATOR), alpha);
    // Its own menu: Open, and Unpin.
    let at = cx.debug_bounds("fe-place-pin-0").unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    click(cx, "popup-menu-row-1");
    until(cx, "no pin", |cx| pinned(&root, cx).is_empty().then_some(()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("fe-place-pin-0").is_none());
}

#[gpui::test]
fn a_pinned_folder_that_is_gone_can_be_tried_again(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    let gone = home.join("gone");
    page.update(cx, |p, cx| p.set_pin(gone.to_string_lossy().into_owned(), true, cx));
    until(cx, "the pin", |cx| (!pinned(&root, cx).is_empty()).then_some(()));
    one_pane(&page, &home, cx);
    let body = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.tab().pane(Side::Left).body());
    click(cx, "fe-place-pin-0");
    wait(cx, &page, "the error", loaded);
    assert_eq!(body(cx), Body::Error);
    std::fs::create_dir(&gone).unwrap();
    click(cx, "fe-place-pin-0");
    wait(cx, &page, "the folder", loaded);
    assert_eq!(body(cx), Body::List);
}

#[gpui::test]
fn the_sidebar_is_as_wide_as_it_was_dragged(cx: &mut TestAppContext) {
    let (root, page, home, cx) = open(cx, work);
    one_pane(&page, &home, cx);
    let width = |cx: &mut VisualTestContext| f32::from(cx.debug_bounds("fe-places").unwrap().size.width);
    let stored = |cx: &mut VisualTestContext| {
        root.read_with(cx, |r, _| r.workspace().settings().lock().unwrap().get().file_explorer_places_width)
    };
    let drag = |cx: &mut VisualTestContext, by: f32| {
        let from = cx.debug_bounds("fe-places-handle").unwrap().center();
        let to = point(from.x + px(by), from.y);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    };
    assert_eq!(width(cx), 230.0);
    drag(cx, 40.0);
    assert_eq!(width(cx), 270.0);
    until(cx, "the save", |cx| (stored(cx) == 270.0).then_some(()));
    drag(cx, 500.0);
    assert_eq!(width(cx), 350.0);
    drag(cx, -300.0);
    assert_eq!(width(cx), 200.0);
    // Two clicks: as it was at first.
    let at = cx.debug_bounds("fe-places-handle").unwrap().center();
    cx.simulate_event(gpui::MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::default(), click_count: 2, first_mouse: false });
    cx.run_until_parked();
    assert_eq!(width(cx), 230.0);
    until(cx, "the save", |cx| (stored(cx) == 230.0).then_some(()));
}
