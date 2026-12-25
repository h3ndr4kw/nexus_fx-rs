//! What the folders of a list hold, for the Size column. Not in Dart, which
//! writes `[DIR]` (owner, 2026-12-25).
//!
//! Folders are counted in the background, and only those in sight; sorted
//! by size, all of the list. What was found is kept while the app runs.

use std::collections::{HashMap, VecDeque};
use std::path::{MAIN_SEPARATOR, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{AppContext, Context, Task};
use nexus_core::files::folder_size::folder_size;
use nexus_core::files::{FileEntry, SortKey, format_size_column};

use crate::explorer::model::{Body, Pane, Side, rows_in_sight};
use crate::explorer::page::ExplorerPage;

/// A folder that is opened again is counted again after this long.
const STILL_GOOD: Duration = Duration::from_secs(60);

struct Known {
    /// `None`: it cannot be read.
    bytes: Option<u64>,
    at: Instant,
    /// Not fresh: shown until it was counted again.
    fresh: bool,
}

/// One folder being counted. The count stops when this is dropped.
struct Walk {
    key: String,
    stop: Arc<AtomicBool>,
    /// Something changed in the folder since the count began.
    outdated: bool,
    _task: Task<()>,
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The sizes worked out so far, and the counts under way.
pub(super) struct FolderSizes {
    /// How many folders are counted at once.
    pub(super) at_once: usize,
    known: HashMap<String, Known>,
    /// The folders to count next, as the page was last drawn.
    queue: VecDeque<String>,
    walks: Vec<Walk>,
}

/// A path as the sizes are kept by: one text for one folder. The root of a
/// disk is `c:`, that of a system with one tree is empty.
fn key(path: &str) -> String {
    let mut key = if cfg!(windows) { path.replace('/', "\\").to_lowercase() } else { path.to_string() };
    while key.ends_with(MAIN_SEPARATOR) {
        key.pop();
    }
    key
}

/// The key of the folder that `key` is in.
fn parent(key: &str) -> &str {
    key.rfind(MAIN_SEPARATOR).map_or("", |at| &key[..at])
}

/// Whether `key` is `dir` or somewhere below it.
fn within(key: &str, dir: &str) -> bool {
    key.strip_prefix(dir).is_some_and(|rest| rest.is_empty() || rest.starts_with(MAIN_SEPARATOR))
}

impl Default for FolderSizes {
    fn default() -> Self {
        // A small folder does not wait for a large one, and a disk is not
        // asked for too much.
        FolderSizes { at_once: 3, known: HashMap::new(), queue: VecDeque::new(), walks: Vec::new() }
    }
}

impl FolderSizes {
    /// The size of the folder `path`: nothing when it is not known yet, and
    /// `Some(None)` when it cannot be read.
    pub(super) fn of(&self, path: &str) -> Option<Option<u64>> {
        self.known.get(&key(path)).map(|known| known.bytes)
    }

    fn is_fresh(&self, path: &str) -> bool {
        self.known.get(&key(path)).is_some_and(|known| known.fresh)
    }

    fn found(&mut self, path: &str, bytes: Option<u64>, now: Instant) {
        self.known.insert(key(path), Known { bytes, at: now, fresh: true });
    }

    /// Something changed in the folder `dir`: it, all above it and all below
    /// it are counted again.
    pub(super) fn touched(&mut self, dir: &str) {
        let dir = key(dir);
        let changed = |key: &str| within(key, &dir) || within(&dir, key);
        for (_, known) in self.known.iter_mut().filter(|(key, _)| changed(key)) {
            known.fresh = false;
        }
        for walk in self.walks.iter_mut().filter(|walk| changed(&walk.key)) {
            walk.outdated = true;
        }
    }

    /// The folder `dir` was listed: what was counted there a while ago is
    /// counted again.
    pub(super) fn listed(&mut self, dir: &str, now: Instant) {
        let dir = key(dir);
        for (_, known) in self.known.iter_mut().filter(|(key, _)| parent(key) == dir) {
            known.fresh &= now.saturating_duration_since(known.at) <= STILL_GOOD;
        }
    }

    /// Puts what is known into a list that is to be sorted by it.
    pub(super) fn fill(&self, entries: &mut [FileEntry]) {
        for folder in entries.iter_mut().filter(|e| e.is_dir && !e.is_parent()) {
            folder.size = self.of(&folder.path).flatten().unwrap_or(0);
        }
    }

    /// The folders being counted.
    #[cfg(test)]
    pub(super) fn walking(&self) -> Vec<String> {
        self.walks.iter().map(|walk| walk.key.clone()).collect()
    }
}

impl ExplorerPage {
    /// Has the folders in sight counted, and lets go of those of a folder
    /// that no pane shows any more. Called whenever the page is drawn.
    pub(super) fn want_sizes(&mut self, cx: &mut Context<Self>) {
        let row = self.prefs.density.row_height();
        let by_size = self.prefs.sort.0 == SortKey::Size;
        let tab = self.tab();
        let mut dirs = Vec::new();
        let mut wanted = VecDeque::new();
        for side in [Side::Left, Side::Right] {
            let pane = tab.pane(side);
            let covered = (tab.cli.shown && tab.cli.side == side) || (!tab.dual && side == Side::Right);
            if covered || !pane.target.is_local() {
                continue;
            }
            dirs.push(key(&pane.path));
            if !pane.sized || pane.loading || pane.body() != Body::List {
                continue;
            }
            let shown = pane.state.shown();
            let others = if by_size { shown } else { &[] };
            wanted.extend(
                shown[rows_in_sight(pane, row)]
                    .iter()
                    .chain(others)
                    .filter(|e| e.is_dir && !e.is_parent() && !self.sizes.is_fresh(&e.path))
                    .map(|e| e.path.clone()),
            );
        }
        self.sizes.walks.retain(|walk| dirs.iter().any(|dir| parent(&walk.key) == dir));
        self.sizes.queue = wanted;
        self.count_next(cx);
    }

    fn count_next(&mut self, cx: &mut Context<Self>) {
        while self.sizes.walks.len() < self.sizes.at_once {
            let Some(path) = self.sizes.queue.pop_front() else { return };
            let key = key(&path);
            if self.sizes.is_fresh(&path) || self.sizes.walks.iter().any(|walk| walk.key == key) {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let (dir, stopped) = (PathBuf::from(&path), stop.clone());
            let task = cx.spawn(async move |this, cx| {
                let bytes = cx.background_spawn(async move { folder_size(&dir, &stopped) }).await;
                let _ = this.update(cx, |this, cx| this.counted(&path, bytes, cx));
            });
            self.sizes.walks.push(Walk { key, stop, outdated: false, _task: task });
        }
    }

    fn counted(&mut self, path: &str, bytes: Option<u64>, cx: &mut Context<Self>) {
        let key = key(path);
        let Some(at) = self.sizes.walks.iter().position(|walk| walk.key == key) else { return };
        let outdated = self.sizes.walks.swap_remove(at).outdated;
        self.sizes.found(path, bytes, Instant::now());
        if outdated {
            self.sizes.touched(path);
        }
        self.count_next(cx);
        // Once, when all of them are known: rows that move with every
        // folder could not be clicked.
        if self.sizes.walks.is_empty() && self.prefs.sort.0 == SortKey::Size {
            self.order_folders();
        }
        cx.notify();
    }

    /// Puts the folders of every list in the order of the sizes known.
    pub(super) fn order_folders(&mut self) {
        let sizes = &self.sizes;
        for pane in self.tabs.iter_mut().flat_map(|tab| &mut tab.panes).filter(|pane| pane.sized) {
            pane.state.set_folder_sizes(|path| sizes.of(path).flatten());
        }
    }

    /// The Size column of `entry`: `…` while a folder is being counted, a dash
    /// for one that cannot be, or is on another computer.
    pub(super) fn size_text(&self, pane: &Pane, entry: &FileEntry) -> String {
        if entry.is_parent() {
            return String::new();
        }
        if !entry.is_dir {
            return format_size_column(entry.size);
        }
        match self.sizes.of(&entry.path) {
            Some(Some(bytes)) if pane.sized => format_size_column(bytes),
            None if pane.sized => "\u{2026}".to_string(),
            _ => "\u{2013}".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn with(paths: &[&str], now: Instant) -> FolderSizes {
        let mut sizes = FolderSizes::default();
        for path in paths {
            sizes.found(path, Some(1), now);
        }
        sizes
    }

    fn outdated(sizes: &FolderSizes, paths: &[&'static str]) -> Vec<&'static str> {
        paths.iter().copied().filter(|p| !sizes.is_fresh(p)).collect()
    }

    #[test]
    fn a_change_counts_for_the_folders_above_and_below_it() {
        const ALL: [&str; 6] = ["/a", "/a/b", "/a/b/c", "/a/bc", "/d", "/a/x"];
        let mut sizes = with(&ALL, Instant::now());
        assert!(outdated(&sizes, &ALL).is_empty());
        sizes.touched("/a/b/");
        assert_eq!(outdated(&sizes, &ALL), ["/a", "/a/b", "/a/b/c"]);
        // The number of before is shown until the new one comes.
        assert_eq!(sizes.of("/a/b"), Some(Some(1)));
        sizes.touched("/");
        assert_eq!(outdated(&sizes, &ALL), ALL);
    }

    #[cfg(windows)]
    #[test]
    fn a_path_is_the_same_however_it_was_typed() {
        let mut sizes = with(&[r"C:\Work\Lib"], Instant::now());
        assert_eq!(sizes.of("c:/work/lib/"), Some(Some(1)));
        sizes.touched(r"c:\WORK");
        assert!(!sizes.is_fresh(r"C:\Work\Lib"));
    }

    #[test]
    fn a_folder_opened_again_after_a_minute_is_counted_again() {
        const ALL: [&str; 3] = ["/a/b", "/a/b/c", "/d"];
        let start = Instant::now();
        let mut sizes = with(&ALL, start);
        sizes.listed("/a", start + Duration::from_secs(59));
        assert!(outdated(&sizes, &ALL).is_empty());
        sizes.listed("/a", start + Duration::from_secs(61));
        assert_eq!(outdated(&sizes, &ALL), ["/a/b"], "only what the list shows");
    }
}
