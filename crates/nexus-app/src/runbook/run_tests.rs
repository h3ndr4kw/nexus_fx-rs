//! Running a script cell, against a real shell of this computer.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use nexus_core::connection::ConnectionStatus;
use nexus_core::settings::SettingsStore;
use nexus_core::workspace::SessionId;

use crate::runbook::RunbookSidebar;
use crate::runbook::progress::{ProgressDialog, RunState};
use crate::runbook::target_picker::TargetPicker;
use crate::shell::root::Root;
use crate::shell::root::test_support::{modal_count, root_window_with, top_modal};

const LOCAL: &str = "sess_local_default";

fn keys(cx: &mut VisualTestContext, keys: &'static str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn wait_until(cx: &mut VisualTestContext, what: &str, mut f: impl FnMut(&mut VisualTestContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if f(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("timed out waiting for {what}");
}

/// A notebook of one cell with `lines` echo lines, open in the sidebar, and
/// a local terminal tab when `terminal`.
fn open(cx: &mut TestAppContext, lines: usize, terminal: bool) -> (Entity<Root>, Entity<RunbookSidebar>, Option<SessionId>, &mut VisualTestContext) {
    // A real shell answers on its own threads.
    cx.executor().allow_parking();
    let (root, cx) = root_window_with(cx, move |paths| {
        let dir: PathBuf = paths.default_runbook_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let code: String = (0..lines).map(|i| format!("echo runbook-{i}\n")).collect();
        std::fs::write(dir.join("run.md"), format!("```sh\n{code}```\n")).unwrap();
    });
    let nexus = root.read_with(cx, |r, _| r.nexus().clone());
    let id = terminal.then(|| nexus.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap());
    if let Some(id) = id {
        let ws = root.read_with(cx, |r, _| r.workspace().clone());
        wait_until(cx, "the shell", |_| matches!(ws.status(id), Some(ConnectionStatus::Connected { .. })));
    }
    keys(cx, "ctrl-shift-b");
    keys(cx, "enter");
    let side = root.read_with(cx, |r, cx| r.nexus().read(cx).runbook().cloned().unwrap());
    (root, side, id, cx)
}

fn sent_to(side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext) -> Option<String> {
    side.read_with(cx, |s, _| s.tabs[0].doc.as_ref().unwrap().blocks[0].last_executed_target.clone())
}

fn running(side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext) -> bool {
    side.read_with(cx, |s, _| s.running.is_some())
}

#[gpui::test]
fn the_send_button_sends_the_cell_to_the_active_tab_and_notes_when(cx: &mut TestAppContext) {
    let (root, side, id, cx) = open(cx, 2, true);
    let ws = root.read_with(cx, |r, _| r.workspace().clone());
    let mut output = ws.subscribe_output(id.unwrap()).unwrap();
    click("runbook_send_0", cx);
    wait_until(cx, "the run", |cx| !running(&side, cx));
    assert!(sent_to(&side, cx).is_some());
    let mut said = String::new();
    wait_until(cx, "the echo", |_| {
        while let Ok(chunk) = output.try_recv() {
            said.push_str(&chunk);
        }
        said.contains("runbook-1")
    });
    assert!(cx.debug_bounds("runbook_last_run_0").is_some());
}

#[gpui::test]
fn ctrl_enter_sends_while_typing_and_makes_no_line(cx: &mut TestAppContext) {
    let (_root, side, _id, cx) = open(cx, 1, true);
    click("runbook_body_0", cx);
    keys(cx, "ctrl-enter");
    wait_until(cx, "the run", |cx| !running(&side, cx));
    assert!(sent_to(&side, cx).is_some());
    let content = side.read_with(cx, |s, _| s.tabs[0].doc.as_ref().unwrap().blocks[0].content.clone());
    assert_eq!(content, "echo runbook-0");
}

#[gpui::test]
fn with_no_terminal_nothing_is_sent(cx: &mut TestAppContext) {
    let (_root, side, _id, cx) = open(cx, 1, false);
    keys(cx, "shift-enter");
    assert!(!running(&side, cx));
    assert_eq!(sent_to(&side, cx), None);
}

#[gpui::test]
fn while_sending_only_esc_does_something_and_it_cancels(cx: &mut TestAppContext) {
    let (root, _side, _id, cx) = open(cx, 1, false);
    let stopped = Rc::new(Cell::new(0));
    let count = stopped.clone();
    cx.update(|window, cx| ProgressDialog::open(window, cx, "web01".into(), 3, None, move |_, _| count.set(count.get() + 1)));
    cx.run_until_parked();
    keys(cx, "x");
    keys(cx, "enter");
    assert_eq!((modal_count(&root, cx), stopped.get()), (1, 0));
    keys(cx, "escape");
    assert_eq!((modal_count(&root, cx), stopped.get()), (0, 1));
}

#[gpui::test]
fn a_finished_run_stays_in_the_dialog_until_a_key(cx: &mut TestAppContext) {
    let (root, _side, _id, cx) = open(cx, 1, true);
    let store = root.read_with(cx, |r, _| r.workspace().settings());
    SettingsStore::update_blocking(&store, |s| {
        s.nexus_runbook_show_send_progress = true;
        s.nexus_runbook_auto_close = false;
    })
    .unwrap();
    click("runbook_send_0", cx);
    let dialog = top_modal::<ProgressDialog>(&root, cx).expect("the dialog");
    wait_until(cx, "the end", |cx| dialog.read_with(cx, |d, _| matches!(d.state, RunState::Done)));
    keys(cx, "x");
    assert_eq!(modal_count(&root, cx), 0);
}

#[gpui::test]
fn t_and_shift_t_pick_where_cells_run(cx: &mut TestAppContext) {
    let (root, side, _id, cx) = open(cx, 1, true);
    let target = |side: &Entity<RunbookSidebar>, cx: &mut VisualTestContext| {
        side.read_with(cx, |s, _| {
            let doc = s.tabs[0].doc.as_ref().unwrap();
            (s.notebook_target(doc), s.cell_target(doc, &doc.blocks[0]))
        })
    };
    keys(cx, "shift-t");
    assert!(top_modal::<TargetPicker>(&root, cx).is_some());
    // Active Tab, then the local tab.
    keys(cx, "down enter");
    let (notebook, cell) = target(&side, cx);
    assert_ne!(notebook, "Active Tab");
    assert_eq!(cell, notebook);
    keys(cx, "t");
    // The notebook's, Active Tab, the local tab.
    keys(cx, "up up up down down enter");
    assert_eq!(target(&side, cx), (notebook.clone(), "Active Tab".to_string()));
    assert!(cx.debug_bounds("runbook_override_0").is_some());
    click("runbook_target_0", cx);
    keys(cx, "up up enter");
    assert_eq!(target(&side, cx).1, notebook, "back to the notebook's");
}

/// A second local shell, and the notebook set to the Command Pane's targets.
fn broadcast_notebook(root: &Entity<Root>, cx: &mut VisualTestContext) -> SessionId {
    let nexus = root.read_with(cx, |r, _| r.nexus().clone());
    let second = nexus.update(cx, |v, cx| v.open_profile(LOCAL, cx)).unwrap();
    let ws = root.read_with(cx, |r, _| r.workspace().clone());
    wait_until(cx, "the second shell", |_| matches!(ws.status(second), Some(ConnectionStatus::Connected { .. })));
    keys(cx, "alt-l");
    keys(cx, "shift-t");
    assert!(top_modal::<TargetPicker>(root, cx).is_some(), "the picker is open");
    // The Command Pane's row is above Active Tab.
    keys(cx, "up enter");
    second
}

#[gpui::test]
fn a_broadcast_notebook_sends_to_every_tab_of_the_command_pane(cx: &mut TestAppContext) {
    let (root, side, first, cx) = open(cx, 1, true);
    let second = broadcast_notebook(&root, cx);
    let ws = root.read_with(cx, |r, _| r.workspace().clone());
    let mut outputs = [first.unwrap(), second].map(|id| (ws.subscribe_output(id).unwrap(), String::new()));
    click("runbook_send_0", cx);
    wait_until(cx, "the run", |cx| !running(&side, cx));
    assert_eq!(sent_to(&side, cx).as_deref(), Some("2 hosts"));
    wait_until(cx, "the echo in both", |_| {
        for (output, said) in &mut outputs {
            while let Ok(chunk) = output.try_recv() {
                said.push_str(&chunk);
            }
        }
        outputs.iter().all(|(_, said)| said.contains("runbook-0"))
    });
}

#[gpui::test]
fn a_broadcast_with_no_node_picked_sends_nothing(cx: &mut TestAppContext) {
    let (root, side, _first, cx) = open(cx, 1, true);
    broadcast_notebook(&root, cx);
    let nexus = root.read_with(cx, |r, _| r.nexus().clone());
    nexus.update(cx, |v, _| v.selection.clear());
    click("runbook_send_0", cx);
    assert!(!running(&side, cx));
    assert_eq!(sent_to(&side, cx), None);
}

/// The notebook's tab is gone: Enter must not turn it into a broadcast.
#[gpui::test]
fn the_picker_of_a_vanished_target_starts_on_the_active_tab(cx: &mut TestAppContext) {
    let (_root, side, _id, cx) = open(cx, 1, true);
    side.update(cx, |s, _| {
        let file = s.tabs[0].doc.as_ref().unwrap().file_path.clone();
        s.notebook_targets.insert(file, "gone".into());
    });
    keys(cx, "shift-t");
    keys(cx, "enter");
    let target = side.read_with(cx, |s, _| s.notebook_target(s.tabs[0].doc.as_ref().unwrap()));
    assert_eq!(target, "Active Tab");
}

#[gpui::test]
fn a_held_or_repeated_enter_sends_once(cx: &mut TestAppContext) {
    let (_root, side, _id, cx) = open(cx, 1, true);
    keys(cx, "ctrl-enter");
    wait_until(cx, "the run", |cx| !running(&side, cx));
    let sent = |cx: &mut VisualTestContext| side.read_with(cx, |s, _| s.tabs[0].doc.as_ref().unwrap().blocks[0].last_executed_time);
    let first = sent(cx);
    assert!(first.is_some());
    keys(cx, "ctrl-enter");
    keys(cx, "shift-enter");
    wait_until(cx, "the run", |cx| !running(&side, cx));
    assert_eq!(sent(cx), first, "the repeats sent nothing");
}

#[gpui::test]
fn a_changed_cell_no_longer_says_it_was_sent(cx: &mut TestAppContext) {
    let (_root, side, _id, cx) = open(cx, 1, true);
    click("runbook_send_0", cx);
    wait_until(cx, "the run", |cx| !running(&side, cx));
    assert!(sent_to(&side, cx).is_some());
    click("runbook_body_0", cx);
    keys(cx, "x");
    assert_eq!(sent_to(&side, cx), None);
}

#[gpui::test]
fn a_zoom_changed_in_settings_reaches_the_open_notebook(cx: &mut TestAppContext) {
    let (_root, side, _id, cx) = open(cx, 1, true);
    let zoom = |cx: &mut VisualTestContext| side.read_with(cx, |s, _| s.zoom);
    side.update(cx, |s, cx| s.step_zoom(2, cx));
    cx.run_until_parked();
    assert_eq!(zoom(cx), 1.2);
    let store = side.read_with(cx, |s, _| s.workspace.settings());
    nexus_core::settings::SettingsStore::update_blocking(&store, |s| s.notebook_zoom = 1.0).unwrap();
    side.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(zoom(cx), 1.0);
}
