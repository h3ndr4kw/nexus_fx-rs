//! What only Windows can show of a file: its place in Windows Explorer and
//! its property sheet. Not in Dart (owner, 2026-12-25).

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
