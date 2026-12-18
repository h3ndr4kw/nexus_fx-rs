//! Compress (`z`) and Extract (`x`) (`_initiateCompress`, `_initiateExtract`
//! and the status-bar progress of `file_explorer_view.dart`, commit eec7d17).
//! One job at a time on the page; while it runs the status bar shows its
//! progress and the page stays usable. The work itself is the workspace's.

use std::time::Duration;

use gpui::{Context, Task, Window};
use nexus_core::files::archive::{
    ArchiveFormat, ArchiveKind, ArchiveSource, Progress, archive_base_name, archive_kind_of, default_archive_name, unique_name,
};
use nexus_core::files::{FilesError, format_size, validate_new_name};
use tokio::sync::mpsc::UnboundedSender;

use crate::assets::IconName;
use crate::explorer::dialogs::{PromptDialog, PromptSpec};
use crate::explorer::model::Side;
use crate::explorer::ops::{Place, leaf, same_dir};
use crate::explorer::page::{ExplorerPage, Tone};

/// The job that is running: what it is called in the status bar, and how
/// far it has got.
pub(crate) struct ArchiveRun {
    pub id: u64,
    pub verb: &'static str,
    pub name: String,
    pub progress: Option<Progress>,
    /// Hands the progress of the work thread to the page; ends with the job.
    _progress_task: Task<()>,
}

/// `Compressing 'a.tar.gz'  ·  42%  ·  3/7 items  ·  1.2 MB / 3.0 MB`
/// (`_buildArchiveProgress`); `preparing...` before the first report.
pub(crate) fn progress_text(verb: &str, name: &str, progress: Option<&Progress>) -> String {
    let mut parts = vec![format!("{verb} '{name}'")];
    match progress {
        None => parts.push("preparing...".to_string()),
        Some(p) => {
            if let Some(fraction) = p.fraction() {
                parts.push(format!("{}%", (fraction * 100.0).floor() as u32));
            }
            parts.push(match p.entries_total {
                Some(total) => format!("{}/{total} items", p.entries_done),
                None => format!("{} items", p.entries_done),
            });
            if let Some(total) = p.bytes_total.filter(|t| *t > 0) {
                parts.push(format!("{} / {}", format_size(p.bytes_done), format_size(total)));
            }
        }
    }
    parts.join("  ·  ")
}

/// The name of a folder, or empty at a root (`_dirName`).
fn dir_name(path: &str) -> String {
    let last = path.split(['\\', '/']).rfind(|p| !p.is_empty()).unwrap_or("");
    if last.ends_with(':') { String::new() } else { last.to_string() }
}

impl ExplorerPage {
    /// Whether a compress or extract is running (the window asks before it closes).
    pub(crate) fn archive_running(&self) -> bool {
        self.archive.is_some()
    }

    fn archive_format(&self) -> ArchiveFormat {
        let settings = self.workspace.settings();
        let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
        ArchiveFormat::from_name(&settings.get().file_explorer_archive_format)
    }

    /// The names the pane shows, without `..`.
    fn existing_names(&self, side: Side) -> std::collections::HashSet<String> {
        self.tab().pane(side).state.shown().iter().filter(|e| !e.is_parent()).map(|e| e.name.clone()).collect()
    }

    /// Whether the pane that still shows `place` has a row called `name`.
    fn name_is_taken(&self, place: &Place, name: &str) -> bool {
        let local = place.target.is_local();
        let Some(tab) = self.tabs.iter().find(|t| t.id == place.tab) else { return false };
        let pane = tab.pane(place.side);
        if !pane.target.same_target(&place.target) || !same_dir(&pane.path, &place.dir, local) {
            return false;
        }
        pane.state.shown().iter().filter(|e| !e.is_parent()).any(|e| {
            let shown = leaf(&e.path, local);
            if local && cfg!(windows) { shown.eq_ignore_ascii_case(name) } else { shown == name }
        })
    }

    /// `z`: the marked rows, or the cursor row, as a new archive.
    pub(super) fn ask_compress(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets(side);
        if targets.is_empty() {
            return self.set_status("No item selected to compress.", Tone::Info, cx);
        }
        if self.archive.is_some() {
            return self.set_status("A compress or extract is still running.", Tone::Info, cx);
        }
        if !self.may_change(side, cx) {
            return;
        }
        let place = self.place(side);
        let local = place.target.is_local();
        let format = self.archive_format();
        let names: Vec<String> = targets.iter().map(|t| leaf(&t.path, local).to_string()).collect();
        let sources: Vec<ArchiveSource> =
            targets.iter().zip(&names).map(|(t, name)| ArchiveSource { name: name.clone(), is_dir: t.is_dir }).collect();
        let suggested = default_archive_name(&sources, &dir_name(&place.dir), format, &self.existing_names(side));
        let label = if names.len() > 1 {
            format!("Archive {} items as ({}, change in Settings):", names.len(), format.label())
        } else {
            format!("Archive '{}' as ({}, change in Settings):", names[0], format.label())
        };
        let spec = PromptSpec { title: "COMPRESS", icon: IconName::ArchiveOutlined, label: label.into(), value: suggested };
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            PromptDialog::open(window, cx, spec, validate_new_name, move |name, _, cx| {
                let _ = this.update(cx, |this, cx| this.compress(place.clone(), names.clone(), name, format, cx));
            });
        });
    }

    /// `x`: the archive under the cursor into a new folder next to it.
    pub(super) fn ask_extract(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets(side);
        let [entry] = targets.as_slice() else {
            let said = if targets.is_empty() { "No archive selected to extract." } else { "Select a single archive to extract." };
            return self.set_status(said, Tone::Info, cx);
        };
        let place = self.place(side);
        let name = leaf(&entry.path, place.target.is_local()).to_string();
        let Some(kind) = (!entry.is_dir).then(|| archive_kind_of(&name)).flatten() else {
            let said = format!("'{name}' is not an archive (tar.gz, tgz, tar, tar.bz2, tar.xz, zip).");
            return self.set_status(said, Tone::Error, cx);
        };
        if self.archive.is_some() {
            return self.set_status("A compress or extract is still running.", Tone::Info, cx);
        }
        if !self.may_change(side, cx) {
            return;
        }
        let suggested = unique_name(&archive_base_name(&name), &self.existing_names(side), "");
        let spec = PromptSpec { title: "EXTRACT", icon: IconName::ArchiveOutlined, label: format!("Extract '{name}' into new folder:").into(), value: suggested };
        let (path, this) = (entry.path.clone(), cx.entity().downgrade());
        window.defer(cx, move |window, cx| {
            PromptDialog::open(window, cx, spec, validate_new_name, move |folder, _, cx| {
                let _ = this.update(cx, |this, cx| this.extract(place.clone(), path.clone(), name.clone(), kind, folder, cx));
            });
        });
    }

    /// Makes the page show a job, and gives the sender its progress goes to.
    pub(super) fn begin_archive(&mut self, verb: &'static str, name: &str, cx: &mut Context<Self>) -> (u64, UnboundedSender<Progress>) {
        self.archive_seq += 1;
        let id = self.archive_seq;
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<Progress>();
        // The tool reports every entry: the page takes the latest, at most ten times a second.
        let task = cx.spawn(async move |this, cx| {
            while let Some(mut progress) = receiver.recv().await {
                while let Ok(next) = receiver.try_recv() {
                    progress = next;
                }
                if this.update(cx, |page, cx| page.archive_progress(id, progress, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
        });
        self.archive = Some(ArchiveRun { id, verb, name: name.to_string(), progress: None, _progress_task: task });
        self.status = None;
        cx.notify();
        (id, sender)
    }

    fn archive_progress(&mut self, id: u64, progress: Progress, cx: &mut Context<Self>) {
        if let Some(run) = self.archive.as_mut().filter(|run| run.id == id) {
            run.progress = Some(progress);
            cx.notify();
        }
    }

    /// The job ended: the bar goes, the status says how, and a new item is shown.
    #[allow(clippy::too_many_arguments)]
    fn archive_finished(&mut self, id: u64, place: Place, shown: String, ok: String, failed: &str, result: Result<(), FilesError>, cx: &mut Context<Self>) {
        if self.archive.as_ref().is_some_and(|run| run.id == id) {
            self.archive = None;
        }
        match result {
            Ok(()) => {
                self.set_status(ok, Tone::Success, cx);
                self.reload_showing(&place, Some(shown), cx);
            }
            Err(error) => self.set_status(format!("{failed}: {error}"), Tone::Error, cx),
        }
        cx.notify();
    }

    fn compress(&mut self, place: Place, names: Vec<String>, name: String, format: ArchiveFormat, cx: &mut Context<Self>) {
        if self.archive.is_some() {
            return self.set_status("A compress or extract is still running.", Tone::Info, cx);
        }
        if self.name_is_taken(&place, &name) {
            return self.set_status(format!("Compress failed: '{name}' already exists here."), Tone::Error, cx);
        }
        let (id, progress) = self.begin_archive("Compressing", &name, cx);
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let result = workspace
                .compress(&place.target, &place.dir, &names, &name, format, move |p| {
                    let _ = progress.send(p);
                })
                .await;
            let ok = format!("Created archive '{name}'.");
            let _ = this.update(cx, |this, cx| this.archive_finished(id, place, name.trim().to_string(), ok, "Compress failed", result, cx));
        })
        .detach();
    }

    fn extract(&mut self, place: Place, path: String, archive: String, kind: ArchiveKind, folder: String, cx: &mut Context<Self>) {
        if self.archive.is_some() {
            return self.set_status("A compress or extract is still running.", Tone::Info, cx);
        }
        if self.name_is_taken(&place, &folder) {
            return self.set_status(format!("Extract failed: '{folder}' already exists here."), Tone::Error, cx);
        }
        let (id, progress) = self.begin_archive("Extracting", &archive, cx);
        let workspace = self.workspace.clone();
        cx.spawn(async move |this, cx| {
            let result = workspace
                .extract(&place.target, &path, &place.dir, &folder, kind, move |p| {
                    let _ = progress.send(p);
                })
                .await;
            let ok = format!("Extracted '{archive}' into '{folder}'.");
            let _ = this.update(cx, |this, cx| this.archive_finished(id, place, folder.trim().to_string(), ok, "Extract failed", result, cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(done: u64, total: Option<u64>, bytes: u64, bytes_total: Option<u64>) -> Progress {
        Progress { entries_done: done, entries_total: total, bytes_done: bytes, bytes_total, current: String::new() }
    }

    #[test]
    fn the_status_line_says_verb_percent_items_and_sizes() {
        assert_eq!(progress_text("Compressing", "a.zip", None), "Compressing 'a.zip'  ·  preparing...");
        let p = progress(3, Some(7), 1_258_292, Some(3_145_728));
        assert_eq!(progress_text("Compressing", "a.zip", Some(&p)), "Compressing 'a.zip'  ·  40%  ·  3/7 items  ·  1.2 MB / 3.0 MB");
        // Entries only: by entries; nothing known: no percent, no total.
        assert_eq!(progress_text("Extracting", "b.tar", Some(&progress(2, Some(4), 0, None))), "Extracting 'b.tar'  ·  50%  ·  2/4 items");
        assert_eq!(progress_text("Extracting", "b.tar", Some(&progress(5, None, 0, None))), "Extracting 'b.tar'  ·  5 items");
        // The percent is floored, as Dart's.
        assert_eq!(progress_text("Extracting", "b", Some(&progress(0, None, 999, Some(1000)))), "Extracting 'b'  ·  99%  ·  0 items  ·  999 B / 1000 B");
    }

    #[test]
    fn the_name_of_a_folder_is_the_last_part_of_its_path() {
        assert_eq!(dir_name(r"C:\Users\me\work"), "work");
        assert_eq!(dir_name("/var/log/"), "log");
        assert_eq!(dir_name(r"C:\"), "");
        assert_eq!(dir_name("/"), "");
    }
}
