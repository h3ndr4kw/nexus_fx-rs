//! Compare (`_initiateCompare`, `_selectForCompare`, `_openCompare` of
//! `file_explorer_view.dart`, commit eec7d17). `=` compares two marked
//! files, or one file with the file picked for compare. Nothing is written.

use std::sync::Arc;

use gpui::{Context, Window};
use nexus_core::files::diff::looks_binary;
use nexus_core::files::text::COMPARE_LIMIT;
use nexus_core::files::{FileEntry, NodeTarget, format_size};

use crate::assets::IconName;
use crate::explorer::compare_view::{CompareSource, open_compare_dialog};
use crate::explorer::model::Side;
use crate::explorer::open::open_notice;
use crate::explorer::page::{ExplorerPage, Tone};

/// More lines than this are not taken: every row of the view is a value.
const MAX_COMPARE_LINES: usize = 1_000_000;

/// A file picked for compare: where it lives and how to label it.
#[derive(Clone)]
pub(crate) struct CompareFile {
    pub target: NodeTarget,
    pub path: String,
    pub name: String,
    pub size: u64,
}

impl CompareFile {
    pub(super) fn same_as(&self, other: &CompareFile) -> bool {
        self.target.same_target(&other.target) && self.path == other.path
    }

    /// `<node>: <path>`
    fn location(&self) -> String {
        format!("{}: {}", self.target.label(), self.path)
    }
}

impl ExplorerPage {
    pub(super) fn compare_file_of(&self, side: Side, entry: &FileEntry) -> CompareFile {
        CompareFile { target: self.tab().pane(side).target.clone(), path: entry.path.clone(), name: entry.name.clone(), size: entry.size }
    }

    /// `=`: two marked files compare with each other; a single file compares
    /// with the file picked for compare, or becomes the pick when none exists.
    pub(super) fn initiate_compare(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets(side);
        if targets.iter().any(|t| t.is_dir) {
            return self.set_status("Compare works on files, not folders.", Tone::Info, cx);
        }
        match targets.len() {
            2 => {
                let (a, b) = (self.compare_file_of(side, &targets[0]), self.compare_file_of(side, &targets[1]));
                self.open_compare(a, b, window, cx);
            }
            1 => {
                let current = self.compare_file_of(side, &targets[0]);
                match self.compare_mark.clone() {
                    Some(mark) if !mark.same_as(&current) => self.open_compare(mark, current, window, cx),
                    _ => self.select_for_compare(side, cx),
                }
            }
            0 => self.set_status("No file selected to compare.", Tone::Info, cx),
            _ => self.set_status("Select exactly two files to compare.", Tone::Info, cx),
        }
    }

    pub(super) fn select_for_compare(&mut self, side: Side, cx: &mut Context<Self>) {
        let targets = self.targets(side);
        let [entry] = targets.as_slice() else {
            return self.set_status("Select a single file to compare.", Tone::Info, cx);
        };
        if entry.is_dir {
            return self.set_status("Select a single file to compare.", Tone::Info, cx);
        }
        let file = self.compare_file_of(side, entry);
        let text = format!("Selected '{}' for compare. Press = on another file to compare.", file.name);
        self.compare_mark = Some(file);
        self.set_status(text, Tone::Success, cx);
    }

    /// Reads both files and shows them side by side.
    pub(super) fn open_compare(&mut self, left: CompareFile, right: CompareFile, window: &mut Window, cx: &mut Context<Self>) {
        for f in [&left, &right] {
            if f.size > COMPARE_LIMIT {
                let said = nexus_core::files::text::too_large_to_compare(&f.name, f.size);
                return self.set_status(said.to_string(), Tone::Error, cx);
            }
        }
        self.set_status(format!("Comparing '{}' with '{}'...", left.name, right.name), Tone::Info, cx);
        let workspace = self.workspace.clone();
        cx.spawn_in(window, async move |this, cx| {
            let read = async {
                let a = workspace.read_bytes(&left.target, &left.path, &left.name).await?;
                let b = workspace.read_bytes(&right.target, &right.path, &right.name).await?;
                Ok::<_, nexus_core::files::FilesError>((a, b))
            }
            .await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Err(error) => this.set_status(format!("Compare failed: {error}"), Tone::Error, cx),
                Ok((a, b)) if looks_binary(&a) || looks_binary(&b) => {
                    let same = a == b;
                    let said = if same { "Binary files are identical." } else { "Binary files differ." };
                    this.set_status(said, if same { Tone::Success } else { Tone::Info }, cx);
                    let message = format!("'{}' and '{}' {}.", left.name, right.name, if same { "are identical" } else { "differ" });
                    let detail = format!(
                        "Binary files are not shown in the text compare view.\n{} ({})\n{} ({})",
                        left.location(),
                        format_size(a.len() as u64),
                        right.location(),
                        format_size(b.len() as u64)
                    );
                    open_notice(window, cx, "BINARY FILES", message, Some(detail), IconName::CompareArrows, false);
                }
                Ok((a, b)) => {
                    let bytes_equal = a == b;
                    for (f, bytes) in [(&left, &a), (&right, &b)] {
                        if bytes.iter().filter(|&&c| c == b'\n').count() > MAX_COMPARE_LINES {
                            let said = format!("'{}' has too many lines to compare (limit {MAX_COMPARE_LINES}).", f.name);
                            return this.set_status(said, Tone::Error, cx);
                        }
                    }
                    this.status = None;
                    let source = |f: &CompareFile, bytes: Vec<u8>| CompareSource {
                        name: f.name.clone(),
                        location: f.location(),
                        text: Arc::new(String::from_utf8_lossy(&bytes).into_owned()),
                    };
                    open_compare_dialog(window, cx, source(&left, a), source(&right, b), bytes_equal);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
