//! Ctrl+C and Ctrl+V with the system clipboard (`_copyToClipboard`,
//! `_finishClipboardDownload`, `_pasteFromClipboard` of
//! `file_explorer_view.dart`, commit eec7d17): files go to and come from
//! Windows Explorer and other apps; an image on the clipboard is saved as a
//! file first. Ctrl+X is not in Dart (owner, 2026-12-25).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui::{ClipboardEntry, ClipboardItem, ClipboardString, Context, ExternalPaths, ImageFormat};
use nexus_core::files::transfer::{TransferRequest, TransferSnapshot, TransferStatus};
use nexus_core::files::{FileEntry, NodeTarget};

use crate::explorer::model::Side;
use crate::explorer::ops::same_dir;
use crate::explorer::page::{ExplorerPage, Tone};

/// Beside files on the clipboard: they were cut, so pasting them moves them.
#[cfg(windows)]
pub(super) use gpui_windows::FILES_CUT;
#[cfg(not(windows))]
pub(super) const FILES_CUT: &str = "nexusfx:cut";

/// Rows cut on a node. Windows cannot hold them, so the clipboard has their
/// paths as a text with a mark, and the page keeps the rest. Whatever is
/// copied later, here or elsewhere, takes the mark away.
pub(super) struct NodeCut {
    mark: String,
    src: NodeTarget,
    src_dir: String,
    items: Vec<FileEntry>,
}

/// What the marks of [`NodeCut`] begin with.
const NODE_CUT: &str = "nexusfx:cut-on-node:";

/// What pasting a cut where it was made says.
const ALREADY_HERE: &str = "The cut items are already in this folder.";

/// How old a folder of the clipboard is when it is removed.
const OLD_TEMP: Duration = Duration::from_secs(24 * 3600);

/// A new folder for what the clipboard moves through this computer
/// (`ClipboardTempStore.newDir`). Folders from an earlier day are removed.
fn temp_dir(kind: &str) -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir().join("nexusfx_clipboard");
    std::fs::create_dir_all(&base)?;
    if let Ok(read) = std::fs::read_dir(&base) {
        for old in read.flatten() {
            let aged = old.metadata().and_then(|m| m.modified()).ok().and_then(|at| SystemTime::now().duration_since(at).ok());
            if aged.is_some_and(|age| age > OLD_TEMP) {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
    }
    let millis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = base.join(format!("{kind}_{millis}"));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Gif => "gif",
        ImageFormat::Webp => "webp",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Svg => "svg",
        _ => "png",
    }
}

/// `image_YYYYMMDD_HHMMSS.<ext>`.
pub(super) fn image_name(now: chrono::NaiveDateTime, extension: &str) -> String {
    format!("image_{}.{extension}", now.format("%Y%m%d_%H%M%S"))
}

/// A file or folder of this computer, read as a row.
fn local_entry(path: &Path) -> Option<FileEntry> {
    let meta = std::fs::metadata(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let modified = meta.modified().ok().and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    Some(FileEntry {
        name,
        path: path.to_string_lossy().into_owned(),
        is_dir: meta.is_dir(),
        size: if meta.is_dir() { 0 } else { meta.len() },
        modified,
        modified_text: None,
    })
}

/// The paths grouped by the folder they are in: a job has one source folder.
/// What is gone, and a drive root, is left out.
pub(super) fn group_by_folder(paths: &[PathBuf]) -> BTreeMap<String, Vec<FileEntry>> {
    let mut groups: BTreeMap<String, Vec<FileEntry>> = BTreeMap::new();
    for path in paths {
        let (Some(parent), Some(entry)) = (path.parent(), local_entry(path)) else { continue };
        groups.entry(parent.to_string_lossy().into_owned()).or_default().push(entry);
    }
    groups
}

impl ExplorerPage {
    /// `Ctrl+C`: the rows as files on the clipboard. A node's rows are
    /// downloaded first, with the progress in the transfer bar.
    pub(super) fn copy_to_clipboard(&mut self, side: Side, cx: &mut Context<Self>) {
        let targets = self.targets(side);
        if targets.is_empty() {
            return self.set_status("No item selected to copy.", Tone::Info, cx);
        }
        let tab = self.tab();
        let pane = tab.pane(side);
        if pane.target.is_local() {
            let paths: Vec<PathBuf> = targets.iter().map(|t| PathBuf::from(&t.path)).collect();
            cx.write_to_clipboard(files_item(paths));
            return self.set_status(format!("Copied {} item(s) to clipboard", targets.len()), Tone::Success, cx);
        }
        let dir = match temp_dir("copy") {
            Ok(dir) => dir,
            Err(error) => return self.set_status(format!("Could not create temp folder: {error}"), Tone::Error, cx),
        };
        let request = TransferRequest {
            items: targets.clone(),
            src: pane.target.clone(),
            src_dir: pane.path.clone(),
            dst: NodeTarget::Local,
            dst_dir: dir.to_string_lossy().into_owned(),
            is_move: false,
            owner: Some(tab.id),
        };
        let id = self.workspace.enqueue_transfer(request);
        let leaves = targets.iter().map(|t| dir.join(crate::explorer::ops::leaf(&t.path, false))).collect();
        self.clipboard_jobs.insert(id, leaves);
        self.set_status(format!("Downloading {} item(s) for clipboard (see transfer bar)...", targets.len()), Tone::Info, cx);
    }

    /// `Ctrl+X`: the rows on the clipboard, to be moved to where they are
    /// pasted. Until then nothing happens to them.
    pub(super) fn cut_to_clipboard(&mut self, side: Side, cx: &mut Context<Self>) {
        let targets = self.targets(side);
        if targets.is_empty() {
            return self.set_status("No item selected to cut.", Tone::Info, cx);
        }
        let count = targets.len();
        let pane = self.tab().pane(side);
        if pane.target.is_local() {
            let mut item = files_item(targets.iter().map(|t| PathBuf::from(&t.path)).collect());
            item.entries.push(ClipboardEntry::String(ClipboardString { text: String::new(), metadata: Some(FILES_CUT.to_string()) }));
            cx.write_to_clipboard(item);
        } else {
            // Another window, or this app started again, must not take the
            // mark for one of its own.
            let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let mark = format!("{NODE_CUT}{}-{nanos}", std::process::id());
            let text = targets.iter().map(|t| t.path.as_str()).collect::<Vec<_>>().join("\n");
            let cut = NodeCut { mark: mark.clone(), src: pane.target.clone(), src_dir: pane.path.clone(), items: targets };
            cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(text, mark));
            self.node_cut = Some(cut);
        }
        self.set_status(format!("Cut {count} item(s). Ctrl+V moves them."), Tone::Success, cx);
    }

    /// The rows cut on a node, into the folder of the pane.
    fn paste_node_cut(&mut self, side: Side, mark: &str, cx: &mut Context<Self>) {
        let Some(cut) = self.node_cut.take_if(|cut| cut.mark == mark) else {
            return self.set_status("What was cut is not known here any more. Cut it again.", Tone::Info, cx);
        };
        let tab = self.tab();
        let dest = tab.pane(side);
        if dest.target.same_target(&cut.src) && same_dir(&dest.path, &cut.src_dir, false) {
            self.node_cut = Some(cut);
            return self.set_status(ALREADY_HERE, Tone::Info, cx);
        }
        let (count, dir) = (cut.items.len(), dest.path.clone());
        self.workspace.enqueue_transfer(TransferRequest {
            items: cut.items,
            src: cut.src,
            src_dir: cut.src_dir,
            dst: dest.target.clone(),
            dst_dir: dir.clone(),
            is_move: true,
            owner: Some(tab.id),
        });
        cx.write_to_clipboard(ClipboardItem { entries: Vec::new() });
        self.set_status(format!("Moving {count} item(s) into {dir} (see transfer bar)"), Tone::Info, cx);
    }

    /// The download for the clipboard ended: what arrived goes there.
    pub(super) fn finish_clipboard_download(&mut self, job: &TransferSnapshot, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if job.status != TransferStatus::Completed {
            let tone = if job.status == TransferStatus::Failed { Tone::Error } else { Tone::Info };
            return self.set_status(format!("Copy to clipboard: {}", job.result_summary()), tone, cx);
        }
        let existing: Vec<PathBuf> = paths.into_iter().filter(|p| std::fs::symlink_metadata(p).is_ok()).collect();
        if existing.is_empty() {
            return self.set_status("Could not put the downloaded files on the clipboard.", Tone::Error, cx);
        }
        let count = existing.len();
        cx.write_to_clipboard(files_item(existing));
        self.set_status(format!("Copied {count} item(s) to clipboard"), Tone::Success, cx);
    }

    /// `Ctrl+V`: the files on the clipboard (or an image, saved as a file)
    /// into the folder of the pane. Files that were cut, here or in Windows
    /// Explorer, are moved, and the clipboard is empty then.
    pub(super) fn paste_from_clipboard(&mut self, side: Side, cx: &mut Context<Self>) {
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut image = None;
        let mut cut = false;
        if let Some(item) = cx.read_from_clipboard() {
            if let Some(mark) = item.metadata().filter(|m| m.starts_with(NODE_CUT)) {
                return self.paste_node_cut(side, mark, cx);
            }
            for entry in item.entries() {
                match entry {
                    ClipboardEntry::ExternalPaths(files) => paths.extend(files.paths().iter().cloned()),
                    ClipboardEntry::String(text) => cut |= text.metadata.as_deref() == Some(FILES_CUT),
                    ClipboardEntry::Image(picture) if image.is_none() => image = Some(picture.clone()),
                    _ => {}
                }
            }
        }
        if paths.is_empty() {
            let Some(picture) = image else {
                return self.set_status("Clipboard has no files or image to paste.", Tone::Info, cx);
            };
            let saved = temp_dir("paste").and_then(|dir| {
                let file = dir.join(image_name(chrono::Local::now().naive_local(), extension(picture.format)));
                std::fs::write(&file, picture.bytes()).map(|()| file)
            });
            match saved {
                Ok(file) => paths.push(file),
                Err(error) => return self.set_status(format!("Could not save clipboard image: {error}"), Tone::Error, cx),
            }
        }
        let groups = group_by_folder(&paths);
        if groups.is_empty() {
            return self.set_status("Clipboard files no longer exist.", Tone::Error, cx);
        }
        let tab = self.tab();
        let dest = tab.pane(side);
        let (target, dir, owner) = (dest.target.clone(), dest.path.clone(), tab.id);
        if cut && target.is_local() && groups.keys().all(|from| same_dir(from, &dir, true)) {
            return self.set_status(ALREADY_HERE, Tone::Info, cx);
        }
        let mut count = 0;
        for (from, items) in groups {
            count += items.len();
            self.workspace.enqueue_transfer(TransferRequest {
                items,
                src: NodeTarget::Local,
                src_dir: from,
                dst: target.clone(),
                dst_dir: dir.clone(),
                is_move: cut,
                owner: Some(owner),
            });
        }
        if cut {
            cx.write_to_clipboard(ClipboardItem { entries: Vec::new() });
        }
        let verb = if cut { "Moving" } else { "Pasting" };
        self.set_status(format!("{verb} {count} item(s) into {dir} (see transfer bar)"), Tone::Info, cx);
    }
}

/// The files as one clipboard item.
fn files_item(paths: Vec<PathBuf>) -> ClipboardItem {
    ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(paths.into()))] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_image_is_named_by_the_minute_it_was_taken() {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 3, 4).unwrap().and_hms_opt(5, 6, 7).unwrap();
        assert_eq!(image_name(at, "png"), "image_20260304_050607.png");
    }

    #[test]
    fn paths_are_grouped_by_folder_and_what_is_gone_is_left_out() {
        let home = tempfile::tempdir().unwrap();
        let (a, b) = (home.path().join("a"), home.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("one.txt"), b"1").unwrap();
        std::fs::write(a.join("two.txt"), b"22").unwrap();
        std::fs::write(b.join("three.txt"), b"333").unwrap();
        let groups = group_by_folder(&[a.join("one.txt"), a.join("two.txt"), b.join("three.txt"), b.join("gone.txt"), a.clone()]);
        let key = |p: &Path| p.to_string_lossy().into_owned();
        assert_eq!(groups[&key(&a)].iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["one.txt", "two.txt"]);
        assert_eq!(groups[&key(&b)].len(), 1);
        assert_eq!(groups[&key(home.path())].iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), [("a", true)]);
        assert_eq!(groups[&key(&b)][0].size, 3);
        assert!(group_by_folder(&[b.join("gone.txt")]).is_empty());
    }
}
