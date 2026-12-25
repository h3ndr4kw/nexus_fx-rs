//! The runbook sidebar of the Nexus page, read as a person reads it: the keys
//! that open it, the folder tree, a document opened to read.

use std::path::PathBuf;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use nexus_core::settings::SettingsStore;

use crate::runbook::RunbookSidebar;
use crate::runbook::name_dialog::NameDialog;
use crate::shell::root::Root;
use crate::shell::root::test_support::{modal_count, root_window_with, top_modal};

/// A window whose runbook folder holds a folder, an empty `images` folder
/// and two notebooks; the folder is returned.
fn window(cx: &mut TestAppContext) -> (Entity<Root>, PathBuf, &mut VisualTestContext) {
    let (root, cx) = root_window_with(cx, |paths| {
        let dir = paths.default_runbook_dir();
        std::fs::create_dir_all(dir.join("ops")).unwrap();
        std::fs::create_dir_all(dir.join("images")).unwrap();
        std::fs::write(dir.join("alpha.md"), "# Alpha\n\nSome **text** here.\n\n```bash\nls -la\nwhoami\n```\n").unwrap();
        std::fs::write(dir.join("beta.md"), "# Beta\n").unwrap();
        std::fs::write(dir.join("ops").join("inner.md"), "# Inner\n").unwrap();
    });
    let dir = root.read_with(cx, |r, _| r.workspace().paths().default_runbook_dir());
    (root, dir, cx)
}

fn show(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("ctrl-shift-b");
    cx.run_until_parked();
}

fn keys(cx: &mut VisualTestContext, keys: &'static str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn sidebar(root: &Entity<Root>, cx: &mut VisualTestContext) -> Entity<RunbookSidebar> {
    root.read_with(cx, |r, cx| r.nexus().read(cx).runbook().cloned().expect("the sidebar was made"))
}

fn names(side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext) -> Vec<String> {
    side.read_with(cx, |s, _| s.nodes.iter().map(|n| n.name.clone()).collect())
}

fn drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn node(name: &str) -> &'static str {
    Box::leak(format!("file_tree_node_{name}").into_boxed_str())
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

/// Showing the sidebar selects the first row (`ops`, a folder): one step down is `alpha.md`.
fn select_alpha(cx: &mut VisualTestContext) {
    keys(cx, "j");
}

#[gpui::test]
fn ctrl_shift_b_shows_and_hides_the_sidebar_and_the_keyboard_goes_in(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    assert!(!drawn("runbook-sidebar", cx));
    show(cx);
    assert!(drawn("runbook-sidebar", cx));
    let nexus = root.read_with(cx, |r, _| r.nexus().clone());
    assert!(cx.update(|window, cx| nexus.read(cx).runbook_focused(window, cx)), "it takes the keyboard");
    show(cx);
    assert!(!drawn("runbook-sidebar", cx));
}

/// The owner, 2026-12-26: like the left sidebar it lies on the window. The
/// frame of the page ends before it, and the handle is the gap between them.
#[gpui::test]
fn the_sidebar_lies_beside_the_frame_of_the_page(cx: &mut TestAppContext) {
    let (_root, _dir, cx) = window(cx);
    assert!(!drawn("page-sheet", cx), "without the sidebar the frame of the window's page is the only one");
    show(cx);
    let at = |s: &'static str, cx: &mut VisualTestContext| cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
    let [page, sheet, handle, side] = ["body", "page-sheet", "runbook_sidebar_drag_handle", "runbook-sidebar"].map(|s| at(s, cx));
    assert_eq!((sheet.left(), sheet.top(), sheet.bottom()), (page.left(), page.top(), page.bottom()));
    assert_eq!((handle.left(), handle.right()), (sheet.right(), side.left()));
    assert_eq!((side.top(), side.bottom(), side.right()), (page.top(), page.bottom(), page.right()));
    show(cx);
    assert!(!drawn("page-sheet", cx));
}

/// The line of the handle is thin; what the pointer can catch is not.
#[gpui::test]
fn the_handle_has_a_thin_line_in_its_middle(cx: &mut TestAppContext) {
    let (_root, _dir, cx) = window(cx);
    show(cx);
    let handle = cx.debug_bounds("runbook_sidebar_drag_handle").expect("the handle");
    let line = cx.debug_bounds("runbook-handle-line").expect("its line");
    assert_eq!((f32::from(handle.size.width), f32::from(line.size.width)), (5.0, 2.0));
    assert_eq!((line.center().x, line.top(), line.bottom()), (handle.center().x, handle.top(), handle.bottom()));
}

#[gpui::test]
fn the_close_button_hides_it(cx: &mut TestAppContext) {
    let (_root, _dir, cx) = window(cx);
    show(cx);
    click("runbook-close", cx);
    assert!(!drawn("runbook-sidebar", cx));
}

#[gpui::test]
fn the_files_tab_lists_folders_first_and_hides_an_empty_images_folder(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    assert_eq!(names(&side, cx), ["ops", "alpha.md", "beta.md"]);
    assert!(drawn(node("ops"), cx) && drawn(node("alpha.md"), cx));
    assert!(!drawn(node("images"), cx));
    assert!(!drawn(node("inner.md"), cx), "a folder starts closed");
}

#[gpui::test]
fn j_l_and_h_walk_the_tree_like_dart(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    assert_eq!(side.read_with(cx, |s, _| s.selected_index()), Some(0), "showing it selects the first row");
    keys(cx, "l");
    assert_eq!(names(&side, cx), ["ops", "inner.md", "alpha.md", "beta.md"], "l opens a folder");
    keys(cx, "l");
    assert_eq!(side.read_with(cx, |s, _| s.selected_index()), Some(1), "l again goes into it");
    keys(cx, "h");
    assert_eq!(side.read_with(cx, |s, _| s.selected_index()), Some(0), "h goes to the parent");
    keys(cx, "h");
    assert_eq!(names(&side, cx), ["ops", "alpha.md", "beta.md"], "h closes an open folder");
    keys(cx, "k");
    assert_eq!(side.read_with(cx, |s, _| s.selected_index()), Some(0), "k at the top stays");
}

#[gpui::test]
fn enter_opens_a_file_to_read_and_ctrl_w_closes_its_tab(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    select_alpha(cx);
    keys(cx, "enter");
    assert_eq!(side.read_with(cx, |s, _| s.open_paths().len()), 1);
    assert_eq!(side.read_with(cx, |s, _| s.active), 1);
    assert!(drawn("runbook_block_0", cx), "the heading");
    assert!(drawn("script_cell_container", cx), "the script cell");
    keys(cx, "ctrl-w");
    assert_eq!(side.read_with(cx, |s, _| (s.open_paths().len(), s.active)), (0, 0));
    assert!(drawn(node("alpha.md"), cx), "back on the Files tab");
}

#[gpui::test]
fn j_and_k_move_the_block_selection_and_gg_and_capital_g_jump(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    select_alpha(cx);
    keys(cx, "enter");
    let selected = |cx: &mut VisualTestContext| side.read_with(cx, |s, _| s.sel_block.clone());
    assert_eq!(selected(cx), None);
    // With nothing selected the first step goes to the first script cell (the last block here).
    keys(cx, "j");
    assert_eq!(selected(cx).as_deref(), Some("block_2"));
    keys(cx, "j");
    assert_eq!(selected(cx).as_deref(), Some("block_2"), "j at the end stays");
    keys(cx, "k");
    assert_eq!(selected(cx).as_deref(), Some("block_1"));
    keys(cx, "up");
    assert_eq!(selected(cx).as_deref(), Some("block_0"));
    keys(cx, "shift-g");
    assert_eq!(selected(cx).as_deref(), Some("block_2"));
    keys(cx, "g");
    assert_eq!(selected(cx).as_deref(), Some("block_2"), "one g waits for the second");
    keys(cx, "g");
    assert_eq!(selected(cx).as_deref(), Some("block_0"));
    keys(cx, "escape");
    assert_eq!(selected(cx), None);
}

#[gpui::test]
fn ctrl_equals_zooms_and_the_chip_resets(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    select_alpha(cx);
    keys(cx, "enter");
    assert!(!drawn("runbook_zoom_chip", cx), "no chip at 100%");
    keys(cx, "ctrl-=");
    keys(cx, "ctrl-=");
    assert_eq!(side.read_with(cx, |s, _| (s.zoom * 10.0).round() as i32), 12);
    assert!(drawn("runbook_zoom_chip", cx));
    click("runbook_zoom_chip", cx);
    assert_eq!(side.read_with(cx, |s, _| s.zoom), 1.0);
    keys(cx, "ctrl--");
    assert_eq!(side.read_with(cx, |s, _| (s.zoom * 10.0).round() as i32), 9);
}

#[gpui::test]
fn a_makes_a_notebook_with_the_name_typed_and_opens_it(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    keys(cx, "a");
    let dialog = top_modal::<NameDialog>(&root, cx).expect("the name dialog");
    dialog.update_in(cx, |d, window, cx| {
        d.type_value("gamma", window, cx);
        d.submit_for_test(window, cx);
    });
    cx.run_until_parked();
    // The first row, the folder `ops`, is selected: the file is made in it.
    assert!(dir.join("ops").join("gamma.nxnb").is_file());
    assert_eq!(modal_count(&root, cx), 0);
    assert_eq!(side.read_with(cx, |s, _| s.open_paths().len()), 1);
}

#[gpui::test]
fn d_asks_before_it_deletes(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    select_alpha(cx);
    keys(cx, "d");
    assert_eq!(modal_count(&root, cx), 1, "the question");
    assert!(dir.join("alpha.md").is_file(), "nothing is deleted before the answer");
    keys(cx, "escape");
    assert_eq!(modal_count(&root, cx), 0);
    assert!(dir.join("alpha.md").is_file(), "no is the answer of Escape");
}

#[gpui::test]
fn deleting_a_file_closes_its_open_tab(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    select_alpha(cx);
    keys(cx, "enter");
    assert_eq!(side.read_with(cx, |s, _| s.open_paths().len()), 1);
    let alpha = dir.join("alpha.md");
    side.update(cx, |s, cx| s.delete_confirmed(&alpha, true, cx));
    cx.run_until_parked();
    assert!(!alpha.exists());
    assert_eq!(side.read_with(cx, |s, _| (s.open_paths().len(), s.active)), (0, 0));
}

#[gpui::test]
fn cut_and_paste_moves_a_file_into_the_selected_folder_and_its_tab_follows(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    select_alpha(cx);
    keys(cx, "enter");
    // Back to the Files tab with alpha still selected.
    keys(cx, "ctrl-tab");
    assert_eq!(side.read_with(cx, |s, _| s.active), 0);
    keys(cx, "ctrl-x");
    assert!(side.read_with(cx, |s, _| s.clip.is_some()));
    keys(cx, "k");
    keys(cx, "ctrl-v");
    assert!(!dir.join("alpha.md").exists());
    assert!(dir.join("ops").join("alpha.md").is_file());
    assert_eq!(side.read_with(cx, |s, _| s.open_paths()), [dir.join("ops").join("alpha.md")], "the open tab follows the file");
    assert!(side.read_with(cx, |s, _| s.clip.is_none()), "a cut is pasted once");
}

#[gpui::test]
fn pasting_onto_a_name_that_is_there_refuses_and_keeps_both(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    std::fs::write(dir.join("ops").join("alpha.md"), "# Other\n").unwrap();
    select_alpha(cx);
    keys(cx, "ctrl-x");
    keys(cx, "k");
    keys(cx, "ctrl-v");
    assert!(dir.join("alpha.md").is_file(), "the source stays");
    assert_eq!(std::fs::read_to_string(dir.join("ops").join("alpha.md")).unwrap(), "# Other\n", "the file there is not replaced");
    assert!(side.read_with(cx, |s, _| s.clip.is_some()));
}

#[gpui::test]
fn alt_shift_arrows_and_alt_equals_set_the_width_while_it_is_open(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    let nexus = root.read_with(cx, |r, _| r.nexus().clone());
    let width = |cx: &mut VisualTestContext| nexus.read_with(cx, |n, _| n.runbook_width());
    keys(cx, "alt-shift-left");
    show(cx);
    assert_eq!(width(cx), 440.0, "the keys do nothing while it is hidden");
    keys(cx, "alt-shift-left");
    assert_eq!(width(cx), 480.0);
    keys(cx, "alt-shift-right");
    keys(cx, "alt-shift-right");
    assert_eq!(width(cx), 400.0);
    keys(cx, "alt-=");
    assert_eq!(width(cx), 440.0);
    for _ in 0..4 {
        keys(cx, "alt-shift-right");
    }
    keys(cx, "alt-shift-right");
    assert_eq!(width(cx), 320.0, "never narrower than 320");
}

#[gpui::test]
fn the_files_tab_follows_the_folder_in_settings(cx: &mut TestAppContext) {
    let (root, _dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    let other = std::env::temp_dir().join(format!("nexus-runbook-other-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&other);
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("zeta.md"), "# Zeta\n").unwrap();
    let store = root.read_with(cx, |r, _| r.workspace().settings());
    let text = other.display().to_string();
    SettingsStore::update_blocking(&store, move |s| s.runbook_folder = text.clone()).unwrap();
    side.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(names(&side, cx), ["zeta.md"]);
    let _ = std::fs::remove_dir_all(&other);
}

#[gpui::test]
fn the_default_folder_is_made_when_it_is_missing(cx: &mut TestAppContext) {
    let (root, cx) = root_window_with(cx, |_| {});
    let dir = root.read_with(cx, |r, _| r.workspace().paths().default_runbook_dir());
    assert!(!dir.exists());
    show(cx);
    assert!(dir.is_dir(), "created as the sidebar is first shown");
}

#[gpui::test]
fn markdown_text_draws_callouts_tables_and_a_missing_image(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    std::fs::write(
        dir.join("rich.md"),
        "> [!NOTE]\n> Remember this.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n![pic](images/none.png)\n\n- [x] done\n- [ ] open\n",
    )
    .unwrap();
    show(cx);
    let side = sidebar(&root, cx);
    keys(cx, "j");
    keys(cx, "j");
    keys(cx, "j");
    keys(cx, "enter");
    assert_eq!(side.read_with(cx, |s, _| s.open_paths()), [dir.join("rich.md")]);
    assert!(drawn("notebook_callout_note", cx), "the callout");
    assert!(drawn("notebook_table", cx), "the table");
    assert!(drawn("notebook_image_missing_images/none.png", cx), "the image that is not there");
}

#[test]
fn only_web_and_mail_links_are_opened() {
    use crate::runbook::doc_tab::openable_link;
    for ok in ["https://example.com", "HTTP://example.com/x", " mailto:a@b.c"] {
        assert!(openable_link(ok), "{ok}");
    }
    for bad in [r"C:\Windows\System32\calc.exe", "file:///C:/x.exe", r"\\host\share\a", "//host/share", "calc", "javascript:alert(1)", ""] {
        assert!(!openable_link(bad), "{bad}");
    }
}

#[gpui::test]
fn deleting_a_folder_keeps_the_tab_that_was_shown_shown(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    let side = sidebar(&root, cx);
    side.update_in(cx, |s, window, cx| {
        s.open_file(&dir.join("ops").join("inner.md"), window, cx);
        s.open_file(&dir.join("alpha.md"), window, cx);
        s.open_file(&dir.join("beta.md"), window, cx);
        // Show alpha, the middle one; the folder's tab is before it.
        s.active = 2;
    });
    let ops = dir.join("ops");
    side.update(cx, |s, cx| s.delete_confirmed(&ops, false, cx));
    cx.run_until_parked();
    assert_eq!(side.read_with(cx, |s, _| s.open_paths()), [dir.join("alpha.md"), dir.join("beta.md")]);
    assert_eq!(side.read_with(cx, |s, _| s.active), 1, "alpha is still the tab shown");
}

#[gpui::test]
fn a_file_that_cannot_be_read_opens_a_tab_that_says_so(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    // Not UTF-8: reading it as text fails.
    std::fs::write(dir.join("bad.md"), [0xff_u8, 0xfe, 0xfd]).unwrap();
    show(cx);
    let side = sidebar(&root, cx);
    side.update_in(cx, |s, window, cx| {
        s.reload();
        s.open_file(&dir.join("bad.md"), window, cx);
    });
    cx.run_until_parked();
    let message = side.read_with(cx, |s, _| s.tabs[0].error.clone()).expect("an error tab");
    assert!(message.starts_with("Failed to load bad.md"), "{message}");
}

// ---- editing ----

/// The sidebar with `alpha.md` open: a heading, a text block and a `bash` cell.
fn open_alpha(cx: &mut TestAppContext) -> (Entity<RunbookSidebar>, PathBuf, &mut VisualTestContext) {
    let (root, dir, cx) = window(cx);
    show(cx);
    keys(cx, "j enter");
    let side = sidebar(&root, cx);
    (side, dir, cx)
}

fn contents(side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext) -> Vec<String> {
    side.read_with(cx, |s, _| s.tabs[s.active - 1].doc.as_ref().unwrap().blocks.iter().map(|b| b.content.clone()).collect())
}

fn modified(side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext) -> bool {
    side.read_with(cx, |s, _| s.tabs[s.active - 1].doc.as_ref().unwrap().is_modified)
}

fn editing(side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext) -> bool {
    side.read_with(cx, |s, _| s.editing.editor.is_some())
}

const ALPHA: [&str; 3] = ["Alpha", "Some **text** here.", "ls -la\nwhoami"];

#[gpui::test]
fn a_click_types_in_a_block_and_the_letters_are_not_block_keys(cx: &mut TestAppContext) {
    let (side, dir, cx) = open_alpha(cx);
    click("runbook_body_1", cx);
    assert!(editing(&side, cx));
    keys(cx, "d");
    keys(cx, "j");
    assert_eq!(contents(&side, cx)[1], "Some **text** here.dj", "typed at the end, nothing deleted");
    assert!(modified(&side, cx));
    keys(cx, "escape");
    assert!(!editing(&side, cx), "escape ends the typing");
    keys(cx, "ctrl-s");
    let saved = std::fs::read_to_string(dir.join("alpha.md")).unwrap();
    assert_eq!(saved, "# Alpha\n\nSome **text** here.dj\n\n```bash\nls -la\nwhoami\n```");
    assert!(!modified(&side, cx));
}

#[gpui::test]
fn ctrl_s_saves_while_still_typing(cx: &mut TestAppContext) {
    let (side, dir, cx) = open_alpha(cx);
    click("runbook_body_2", cx);
    keys(cx, "x ctrl-s");
    assert!(std::fs::read_to_string(dir.join("alpha.md")).unwrap().contains("```bash\nls -la\nwhoamix\n```"));
    assert!(editing(&side, cx));
}

#[gpui::test]
fn the_block_keys_add_delete_undo_copy_paste_and_move(cx: &mut TestAppContext) {
    let (side, _dir, cx) = open_alpha(cx);
    keys(cx, "g g j");
    keys(cx, "b");
    assert_eq!(contents(&side, cx), [ALPHA[0], ALPHA[1], "", ALPHA[2]], "a script cell below");
    keys(cx, "d");
    assert_eq!(contents(&side, cx), ALPHA);
    keys(cx, "u");
    assert_eq!(contents(&side, cx).len(), 4);
    keys(cx, "ctrl-z");
    assert_eq!(contents(&side, cx).len(), 4, "nothing more to undo");
    keys(cx, "ctrl-alt-d");
    keys(cx, "g g y shift-g p");
    assert_eq!(contents(&side, cx), [ALPHA[0], ALPHA[1], ALPHA[2], ALPHA[0]]);
    keys(cx, "shift-k");
    assert_eq!(contents(&side, cx), [ALPHA[0], ALPHA[1], ALPHA[0], ALPHA[2]]);
    keys(cx, "alt-down ctrl-d");
    assert_eq!(contents(&side, cx), [ALPHA[0], ALPHA[1], ALPHA[2], ALPHA[0], ALPHA[0]]);
    keys(cx, "ctrl-alt-shift-a");
    assert!(editing(&side, cx), "with ctrl+alt the new block is typed in");
    assert_eq!(contents(&side, cx).len(), 6);
}

#[gpui::test]
fn the_insert_and_delete_buttons_work_with_the_mouse(cx: &mut TestAppContext) {
    let (side, _dir, cx) = open_alpha(cx);
    click("runbook_top_add_text", cx);
    assert!(!drawn("runbook_top_add_text", cx) || contents(&side, cx).len() == 4);
    assert_eq!(contents(&side, cx)[1], "", "after the first block, as Dart");
    click("runbook_delete_1", cx);
    assert_eq!(contents(&side, cx), ALPHA);
    click("add_below_1_script", cx);
    assert_eq!(contents(&side, cx), [ALPHA[0], ALPHA[1], "", ALPHA[2]]);
    assert!(!editing(&side, cx));
}

#[gpui::test]
fn colon_w_saves_colon_w_name_makes_a_copy_and_colon_q_closes(cx: &mut TestAppContext) {
    let (side, dir, cx) = open_alpha(cx);
    keys(cx, "g g b");
    keys(cx, ": w");
    assert!(!modified(&side, cx), "saved at once");
    keys(cx, "space c o p y enter");
    assert!(dir.join("copy.nxnb").is_file());
    assert_eq!(side.read_with(cx, |s, _| s.open_paths().len()), 2);
    keys(cx, ": q");
    assert_eq!(side.read_with(cx, |s, _| s.open_paths().len()), 1);
}

#[gpui::test]
fn a_file_changed_on_disk_is_written_over_only_when_asked_again(cx: &mut TestAppContext) {
    let (side, dir, cx) = open_alpha(cx);
    std::fs::write(dir.join("alpha.md"), "someone else wrote this, and it is longer than before\n").unwrap();
    keys(cx, "g g b ctrl-s");
    assert!(std::fs::read_to_string(dir.join("alpha.md")).unwrap().starts_with("someone else"));
    assert!(modified(&side, cx));
    keys(cx, "ctrl-s");
    assert!(std::fs::read_to_string(dir.join("alpha.md")).unwrap().starts_with("# Alpha"));
}

#[gpui::test]
fn find_counts_steps_and_closes(cx: &mut TestAppContext) {
    let (side, _dir, cx) = open_alpha(cx);
    keys(cx, "ctrl-f");
    assert!(drawn("runbook_find_bar", cx));
    keys(cx, "a");
    let found = side.read_with(cx, |s, _| s.editing.find.as_ref().map(|f| (f.matches.len(), f.current)));
    assert_eq!(found, Some((4, 0)), "Alpha twice, ls -la, whoami");
    keys(cx, "enter enter");
    assert_eq!(side.read_with(cx, |s, _| s.editing.find.as_ref().unwrap().current), 2);
    keys(cx, "escape");
    assert!(!drawn("runbook_find_bar", cx));
}

#[gpui::test]
fn a_task_box_is_ticked_with_a_click(cx: &mut TestAppContext) {
    let (root, dir, cx) = window(cx);
    std::fs::write(dir.join("0tasks.md"), "- [ ] first\n- [x] second\n").unwrap();
    show(cx);
    keys(cx, "j enter");
    let side = sidebar(&root, cx);
    click("notebook_task_0", cx);
    assert_eq!(contents(&side, cx), ["- [x] first\n- [x] second"]);
    assert!(!editing(&side, cx));
}

#[gpui::test]
fn a_picture_on_the_clipboard_is_saved_beside_the_notebook(cx: &mut TestAppContext) {
    let (side, dir, cx) = open_alpha(cx);
    click("runbook_body_1", cx);
    let picture = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]);
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&picture));
    keys(cx, "ctrl-v");
    let text = contents(&side, cx)[1].clone();
    let reference = text.strip_prefix("Some **text** here.\n![](").and_then(|t| t.strip_suffix(')')).unwrap_or_else(|| panic!("{text}"));
    assert_eq!(std::fs::read(dir.join(reference)).unwrap(), [1, 2, 3]);
    assert!(modified(&side, cx));
}

#[gpui::test]
fn another_window_in_front_does_not_end_the_typing(cx: &mut TestAppContext) {
    let (side, _dir, cx) = open_alpha(cx);
    click("runbook_body_1", cx);
    cx.deactivate_window();
    cx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(editing(&side, cx));
    keys(cx, "z");
    assert_eq!(contents(&side, cx)[1], "Some **text** here.z");
}

#[gpui::test]
fn text_with_a_picture_of_it_is_pasted_as_text(cx: &mut TestAppContext) {
    let (side, dir, cx) = open_alpha(cx);
    click("runbook_body_1", cx);
    let picture = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]);
    let mut item = gpui::ClipboardItem::new_string(" CELLS".into());
    item.entries.push(gpui::ClipboardEntry::Image(picture));
    cx.write_to_clipboard(item);
    keys(cx, "ctrl-v");
    assert_eq!(contents(&side, cx)[1], "Some **text** here. CELLS");
    assert!(std::fs::read_dir(dir.join("images")).unwrap().next().is_none());
}

#[gpui::test]
fn the_image_button_keeps_the_keyboard_in_the_block(cx: &mut TestAppContext) {
    let (side, _dir, cx) = open_alpha(cx);
    click("runbook_body_1", cx);
    let at = cx.debug_bounds("notebook_insert_image_button").expect("the button").center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    assert!(editing(&side, cx));
}
