//! What only Windows can show or do of a file: its place in Windows Explorer,
//! its property sheet, and freeing the space of a file that is in a cloud. Not
//! in Dart (owner, 2026-12-25).

use std::path::PathBuf;

use gpui::{AppContext, Context};

use crate::explorer::model::Side;
use crate::explorer::page::{ExplorerPage, Tone};

impl ExplorerPage {
    /// The files of this computer an operation acts on, and what a message
    /// calls them; `None`, with a word why, when there are none.
    fn files_for_windows(&mut self, side: Side, cx: &mut Context<Self>) -> Option<(Vec<PathBuf>, String)> {
        let targets = self.targets(side);
        let refusal = if targets.is_empty() {
            "No item selected."
        } else if !self.tab().pane(side).target.is_local() {
            "Windows knows only the files of this computer."
        } else {
            let name = match targets.as_slice() {
                [one] => format!("'{}'", one.name),
                many => format!("{} items", many.len()),
            };
            return Some((targets.into_iter().map(|t| PathBuf::from(t.path)).collect(), name));
        };
        self.set_status(refusal, Tone::Info, cx);
        None
    }

    /// Opens the folder with Windows Explorer, the files picked.
    pub(super) fn show_in_explorer(&mut self, side: Side, cx: &mut Context<Self>) {
        let Some((files, name)) = self.files_for_windows(side, cx) else { return };
        let launcher = self.launcher.clone();
        cx.spawn(async move |this, cx| {
            if !cx.background_spawn(async move { launcher.show_in_explorer(&files) }).await {
                let _ = this.update(cx, |this, cx| {
                    this.set_status(format!("Windows Explorer could not show {name}."), Tone::Error, cx);
                });
            }
        })
        .detach();
    }

    /// `Free up space`: the files stay in the cloud (OneDrive) and leave this
    /// computer. The cloud's program does it after it was asked, so the
    /// message does not say that it is done.
    pub(super) fn free_up_space(&mut self, side: Side, cx: &mut Context<Self>) {
        let Some((files, name)) = self.files_for_windows(side, cx) else { return };
        let launcher = self.launcher.clone();
        cx.spawn(async move |this, cx| {
            let count = files.len();
            let stuck = cx.background_spawn(async move { launcher.free_up_space(&files) }).await;
            let (text, tone) = match (stuck, count) {
                (0, 1) => (format!("Freeing up space: {name}. It is online only when done."), Tone::Success),
                (0, _) => (format!("Freeing up space: {name}. They are online only when done."), Tone::Success),
                (_, 1) => (format!("Could not free up the space of {name}."), Tone::Error),
                _ => (format!("Could not free up the space of {stuck} of {name}."), Tone::Error),
            };
            let _ = this.update(cx, |this, cx| this.set_status(text, tone, cx));
        })
        .detach();
    }

    /// `Alt+Enter`: the property sheet of Windows, one for all the files.
    pub(super) fn show_properties(&mut self, side: Side, cx: &mut Context<Self>) {
        let Some((files, name)) = self.files_for_windows(side, cx) else { return };
        let launcher = self.launcher.clone();
        // On this thread, whose message loop the sheet needs, but in a task:
        // Windows may send messages to the window while it makes the sheet,
        // and inside an update the page could not take them.
        cx.spawn(async move |this, cx| {
            if !launcher.show_properties(&files) {
                let _ = this.update(cx, |this, cx| {
                    this.set_status(format!("Windows could not show the properties of {name}."), Tone::Error, cx);
                });
            }
        })
        .detach();
    }
}
