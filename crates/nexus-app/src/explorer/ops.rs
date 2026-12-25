//! What changes a folder: delete, rename, a new file or folder, and the
//! paths put on the clipboard (`file_explorer_view.dart` 1158-1300 and
//! 2292, commit eec7d17). The work itself is the workspace's.

use gpui::{ClipboardItem, Context, Window};
use nexus_core::files::external::merged_name;
use nexus_core::files::{FileEntry, FilesError, NodeTarget, validate_new_name};

use crate::assets::IconName;
use crate::explorer::dialogs::{PromptDialog, PromptSpec, display_title};
use crate::explorer::model::Side;
use crate::explorer::page::{ExplorerPage, Tone};
use crate::widgets::app_dialog::{ConfirmSpec, app_confirm};

/// Where an operation was asked for. The pane may have moved on by the
/// time it ends.
#[derive(Clone)]
pub(super) struct Place {
    pub(super) tab: u64,
    pub(super) side: Side,
    pub(super) target: NodeTarget,
    pub(super) dir: String,
}

/// The name of what is at `path`: the name a row shows may carry more (a
/// link on a node read with `ls`).
pub(super) fn leaf(path: &str, local: bool) -> &str {
    let name = if local { path.rsplit(['\\', '/']).next() } else { path.rsplit('/').next() };
    name.unwrap_or(path)
}

/// Whether two paths name one folder.
pub(super) fn same_dir(a: &str, b: &str, local: bool) -> bool {
    let trim = |s: &str| {
        let s = if local { s.trim_end_matches(['/', '\\']) } else { s.trim_end_matches('/') };
        if local && cfg!(windows) { s.to_lowercase().replace('/', "\\") } else { s.to_string() }
    };
    trim(a) == trim(b)
}

impl ExplorerPage {
    /// What an operation acts on in the pane: the marked rows in sight,
    /// or the cursor row when nothing is marked. `..` is never one.
    pub(super) fn targets(&self, side: Side) -> Vec<FileEntry> {
        let state = &self.tab().pane(side).state;
        if state.selected_count() > 0 {
            return state.shown().iter().filter(|e| !e.is_parent() && state.is_selected(e)).cloned().collect();
        }
        state.cursor_entry().filter(|e| !e.is_parent()).cloned().into_iter().collect()
    }

    pub(super) fn place(&self, side: Side) -> Place {
        let tab = self.tab();
        let pane = tab.pane(side);
        Place { tab: tab.id, side, target: pane.target.clone(), dir: pane.path.clone() }
    }

    /// Whether the pane can take an operation now; if not, it says why.
    /// While it loads, its rows are still those of the folder before.
    pub(super) fn may_change(&mut self, side: Side, cx: &mut Context<Self>) -> bool {
        let pane = self.tab().pane(side);
        let refusal = if pane.busy {
            "Another operation is still running in this pane."
        } else if pane.loading {
            "This folder is still loading."
        } else {
            return true;
        };
        self.set_status(refusal, Tone::Info, cx);
        false
    }

    pub(super) fn ask_delete(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_change(side, cx) {
            return;
        }
        let targets = self.targets(side);
        let question = match targets.as_slice() {
            [] => return self.set_status("No item selected to delete.", Tone::Info, cx),
            [one] => format!("Are you sure you want to delete '{}'?", one.name),
            many => format!("Are you sure you want to delete {} items?", many.len()),
        };
        let spec = ConfirmSpec::new(display_title("DELETE CONFIRMATION"), question)
            .detail("This operation is permanent and cannot be undone.")
            .confirm_label("Delete")
            .danger()
            .letters()
            .icon(IconName::DeleteOutline);
        let (place, this) = (self.place(side), cx.entity().downgrade());
        window.defer(cx, move |window, cx| {
            app_confirm(window, cx, spec, move |ok, _, cx| {
                if ok {
                    let _ = this.update(cx, |this, cx| this.delete(place.clone(), targets.clone(), cx));
                }
            });
        });
    }

    pub(super) fn ask_rename(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_change(side, cx) {
            return;
        }
        let targets = self.targets(side);
        let entry = match targets.as_slice() {
            [] => return self.set_status("No item selected to rename.", Tone::Info, cx),
            [one] => one.clone(),
            _ => return self.set_status("Select one item to rename.", Tone::Info, cx),
        };
        let (place, this) = (self.place(side), cx.entity().downgrade());
        let name = leaf(&entry.path, place.target.is_local()).to_string();
        let spec = PromptSpec { title: "RENAME", icon: IconName::EditOutlined, label: "Rename to:".into(), value: name };
        window.defer(cx, move |window, cx| {
            PromptDialog::open(window, cx, spec, validate_new_name, move |name, _, cx| {
                let _ = this.update(cx, |this, cx| this.rename(place.clone(), entry.path.clone(), name, cx));
            });
        });
    }

    pub(super) fn ask_new(&mut self, side: Side, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_change(side, cx) {
            return;
        }
        let spec = if folder {
            PromptSpec { title: "NEW FOLDER", icon: IconName::CreateNewFolderOutlined, label: "Enter folder name:".into(), value: String::new() }
        } else {
            PromptSpec { title: "NEW FILE", icon: IconName::InsertDriveFileOutlined, label: "Enter file name:".into(), value: String::new() }
        };
        let (place, this) = (self.place(side), cx.entity().downgrade());
        window.defer(cx, move |window, cx| {
            PromptDialog::open(window, cx, spec, validate_new_name, move |name, _, cx| {
                let _ = this.update(cx, |this, cx| this.create(place.clone(), folder, name, cx));
            });
        });
    }

    /// `Ctrl+J`: the marked files, one after the other, as a new file.
    pub(super) fn ask_merge(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_change(side, cx) {
            return;
        }
        let targets = self.targets(side);
        if targets.len() < 2 {
            return self.set_status("Please select at least 2 files to merge.", Tone::Info, cx);
        }
        if targets.iter().any(|e| e.is_dir) {
            return self.set_status("Merge works on files, not folders.", Tone::Info, cx);
        }
        let place = self.place(side);
        let first = leaf(&targets[0].path, place.target.is_local()).to_string();
        let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let spec = PromptSpec {
            title: "MERGE FILES",
            icon: IconName::EditOutlined,
            label: "Enter new filename for merged output:".into(),
            value: merged_name(&first, millis),
        };
        let paths: Vec<String> = targets.iter().map(|e| e.path.clone()).collect();
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            PromptDialog::open(window, cx, spec, validate_new_name, move |name, _, cx| {
                let _ = this.update(cx, |this, cx| this.merge(place.clone(), paths.clone(), name, cx));
            });
        });
    }

    fn merge(&mut self, place: Place, paths: Vec<String>, name: String, cx: &mut Context<Self>) {
        if !self.may_change_at(&place, cx) {
            return;
        }
        self.set_busy(&place, true);
        let count = paths.len();
        self.set_status(format!("Merging {count} files into {name}..."), Tone::Info, cx);
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let result = workspace.merge_files(&place.target, &paths, &place.dir, &name).await;
            let _ = this.update(cx, |this, cx| {
                if result.is_ok()
                    && let Some(tab) = this.tab_by_id(place.tab)
                {
                    for path in &paths {
                        tab.pane_mut(place.side).state.unmark(path);
                    }
                }
                let done = format!("Successfully merged {count} files into '{name}'.");
                this.named(place, name, result, done, "Merge failed", cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// The paths as plain text, one to a line.
    pub(super) fn copy_paths(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let text = match paths.len() {
            0 => return,
            1 => "Path copied to clipboard.".to_string(),
            n => format!("{n} paths copied to clipboard."),
        };
        cx.write_to_clipboard(ClipboardItem::new_string(paths.join("\n")));
        self.set_status(text, Tone::Success, cx);
    }

    fn set_busy(&mut self, place: &Place, busy: bool) {
        if let Some(tab) = self.tab_by_id(place.tab) {
            tab.pane_mut(place.side).busy = busy;
        }
    }

    /// One after another, to the first that fails.
    fn delete(&mut self, place: Place, targets: Vec<FileEntry>, cx: &mut Context<Self>) {
        if !self.may_change_at(&place, cx) {
            return;
        }
        self.set_busy(&place, true);
        let total = targets.len();
        self.set_status(format!("Deleting {total} item(s)..."), Tone::Info, cx);
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let mut gone = Vec::new();
            let mut failed = None;
            for entry in targets {
                match workspace.delete_entry(&place.target, &entry.path, entry.is_dir).await {
                    Ok(()) => gone.push(entry.path),
                    Err(error) => {
                        failed = Some(error);
                        break;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| this.deleted(place, gone, total, failed, cx));
        })
        .detach();
        cx.notify();
    }

    fn deleted(&mut self, place: Place, gone: Vec<String>, total: usize, failed: Option<FilesError>, cx: &mut Context<Self>) {
        self.set_busy(&place, false);
        if let Some(tab) = self.tab_by_id(place.tab) {
            let pane = tab.pane_mut(place.side);
            for path in &gone {
                pane.state.unmark(path);
            }
        }
        match failed {
            None => self.set_status(format!("Successfully deleted {} item(s).", gone.len()), Tone::Success, cx),
            Some(error) => {
                let part = if gone.is_empty() { String::new() } else { format!(" ({} of {total} deleted)", gone.len()) };
                self.set_status(format!("Delete failed: {error}{part}"), Tone::Error, cx);
            }
        }
        self.reload_showing(&place, None, cx);
    }

    fn rename(&mut self, place: Place, path: String, name: String, cx: &mut Context<Self>) {
        if !self.may_change_at(&place, cx) {
            return;
        }
        self.set_busy(&place, true);
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let result = workspace.rename_entry(&place.target, &path, &name).await;
            let _ = this.update(cx, |this, cx| {
                if result.is_ok()
                    && let Some(tab) = this.tab_by_id(place.tab)
                {
                    tab.pane_mut(place.side).state.unmark(&path);
                }
                let done = format!("Renamed to '{name}'.");
                this.named(place, name, result, done, "Rename failed", cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn create(&mut self, place: Place, folder: bool, name: String, cx: &mut Context<Self>) {
        if !self.may_change_at(&place, cx) {
            return;
        }
        self.set_busy(&place, true);
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let result = if folder {
                workspace.create_dir(&place.target, &place.dir, &name).await
            } else {
                workspace.create_file(&place.target, &place.dir, &name).await
            };
            let _ = this.update(cx, |this, cx| {
                let (done, failed) = if folder {
                    (format!("Created directory '{name}'."), "Create directory failed")
                } else {
                    (format!("Created file '{name}'."), "Create file failed")
                };
                this.named(place, name, result, done, failed, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// The end of an operation that leaves something called `name`.
    fn named(&mut self, place: Place, name: String, result: Result<(), FilesError>, done: String, failed: &str, cx: &mut Context<Self>) {
        self.set_busy(&place, false);
        match result {
            Ok(()) => {
                self.set_status(done, Tone::Success, cx);
                self.reload_showing(&place, Some(name), cx);
            }
            Err(error) => {
                self.set_status(format!("{failed}: {error}"), Tone::Error, cx);
                self.reload_showing(&place, None, cx);
            }
        }
    }

    /// The pane of `place` may have begun another operation since the
    /// dialog was opened.
    fn may_change_at(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let busy = self.tab_by_id(place.tab).is_some_and(|tab| tab.pane_mut(place.side).busy);
        if busy {
            self.set_status("Another operation is still running in this pane.", Tone::Info, cx);
        }
        !busy
    }

    /// Lists again every pane, in any tab, that shows the folder of
    /// `place`. The pane of `place` puts its cursor on `focus`.
    pub(super) fn reload_showing(&mut self, place: &Place, focus: Option<String>, cx: &mut Context<Self>) {
        let local = place.target.is_local();
        if local {
            self.sizes.touched(&place.dir);
        }
        let showing: Vec<(u64, Side)> = self
            .tabs
            .iter()
            .flat_map(|tab| [Side::Left, Side::Right].map(|side| (tab, side)))
            .filter(|(tab, side)| {
                let pane = tab.pane(*side);
                pane.target.same_target(&place.target) && same_dir(&pane.path, &place.dir, local)
            })
            .map(|(tab, side)| (tab.id, side))
            .collect();
        for (tab, side) in showing {
            self.load(tab, side, cx);
            if let Some(name) = &focus
                && (tab, side) == (place.tab, place.side)
                && let Some(t) = self.tab_by_id(tab)
            {
                let pane = t.pane_mut(side);
                pane.focus_name = Some((pane.seq, name.clone()));
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaf_is_the_name_at_the_end_of_a_path() {
        assert_eq!(leaf(r"C:\a\b.txt", true), "b.txt");
        assert_eq!(leaf("/a/back\\slash", false), "back\\slash");
    }

    #[test]
    fn one_folder_has_more_than_one_spelling() {
        assert!(same_dir("/a/b/", "/a/b", false));
        assert!(!same_dir("/a/B", "/a/b", false));
        if cfg!(windows) {
            assert!(same_dir(r"C:\Dev\", "c:/dev", true));
        }
        assert!(!same_dir(r"C:\Dev", r"C:\Dev2", true));
    }
}
