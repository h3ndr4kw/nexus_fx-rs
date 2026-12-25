//! What one pane of the File Explorer shows and points at: the entries,
//! the filter, the cursor and the selection
//! (`lib/controllers/explorer_pane_controller.dart`). No I/O here.

use std::collections::BTreeSet;

use crate::files::entry::{FileEntry, SortKey, sort_entries};

#[derive(Clone, Debug)]
pub struct PaneState {
    /// Everything the folder holds, as it was listed.
    entries: Vec<FileEntry>,
    /// `entries` narrowed by the filter and put in order: what is shown.
    shown: Vec<FileEntry>,
    sort: (SortKey, bool),
    /// The row the cursor is on. Dart's `selectedIndex`, -1 being none.
    cursor: Option<usize>,
    /// Where a selection held with Shift began.
    anchor: Option<usize>,
    /// Paths of the marked entries. They outlive a filter.
    selected: BTreeSet<String>,
    filter: String,
    filtering: bool,
}

impl Default for PaneState {
    fn default() -> Self {
        PaneState {
            entries: Vec::new(),
            shown: Vec::new(),
            sort: (SortKey::Name, false),
            // A pane begins with the cursor on its first row.
            cursor: Some(0),
            anchor: None,
            selected: BTreeSet::new(),
            filter: String::new(),
            filtering: false,
        }
    }
}

fn selectable(entry: &FileEntry) -> bool {
    !entry.is_parent()
}

impl PaneState {
    pub fn new() -> PaneState {
        PaneState::default()
    }

    /// What a load brought, shown in the order of `sort`.
    pub fn set_entries(&mut self, entries: Vec<FileEntry>, key: SortKey, descending: bool) {
        self.entries = entries;
        let entries = &self.entries;
        self.selected.retain(|path| entries.iter().any(|e| &e.path == path));
        self.sort = (key, descending);
        self.apply_filter();
    }

    /// Another order. The cursor stays on the entry it was on (design
    /// 5.2; in Dart it stays on its row and so lands on another entry).
    pub fn resort(&mut self, key: SortKey, descending: bool) {
        self.sort = (key, descending);
        self.reorder();
    }

    /// The rows in order again, with the cursor and the start of a selection
    /// on the entries they were on.
    fn reorder(&mut self) {
        let path = |row: Option<usize>| row.and_then(|i| self.shown.get(i)).map(|e| e.path.clone());
        let (cursor, anchor) = (path(self.cursor), path(self.anchor));
        self.apply_filter();
        let row = |path: Option<String>| path.and_then(|path| self.shown.iter().position(|e| e.path == path));
        let (cursor, anchor) = (row(cursor), row(anchor));
        self.cursor = cursor.or(self.cursor);
        self.anchor = anchor.or(self.anchor);
    }

    /// The sizes of the folders, `None` for one that is not known (yet), and
    /// the rows in order again.
    pub fn set_folder_sizes(&mut self, size: impl Fn(&str) -> Option<u64>) {
        for folder in self.entries.iter_mut().filter(|e| e.is_dir && !e.is_parent()) {
            folder.size = size(&folder.path).unwrap_or(0);
        }
        self.reorder();
    }

    pub fn sort(&self) -> (SortKey, bool) {
        self.sort
    }

    /// The rows of the pane.
    pub fn shown(&self) -> &[FileEntry] {
        &self.shown
    }

    /// Whether the folder holds anything, shown or not.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// The entry under the cursor.
    pub fn cursor_entry(&self) -> Option<&FileEntry> {
        self.cursor.and_then(|i| self.shown.get(i))
    }

    pub fn is_selected(&self, entry: &FileEntry) -> bool {
        self.selected.contains(&entry.path)
    }

    /// How many entries are marked, shown or not.
    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn selected_paths(&self) -> impl Iterator<Item = &str> {
        self.selected.iter().map(String::as_str)
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Whether the filter bar is open.
    pub fn filtering(&self) -> bool {
        self.filtering
    }

    /// `applyFilter` after the text changed.
    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.to_string();
        self.apply_filter();
    }

    /// `openFilter`.
    pub fn open_filter(&mut self) {
        self.filtering = true;
    }

    /// `closeFilter`: the bar goes and so does its text.
    pub fn close_filter(&mut self) {
        self.filtering = false;
        self.filter.clear();
        self.apply_filter();
    }

    /// The view entering a folder or going to the parent: the cursor on
    /// the first row and nothing marked. The filter is the caller's.
    pub fn reset_for_folder(&mut self) {
        self.cursor = Some(0);
        self.selected.clear();
    }

    /// A pane given another node: as new.
    pub fn reset(&mut self) {
        let sort = self.sort;
        *self = PaneState { sort, ..PaneState::default() };
    }

    /// `applyFilter`: the entries whose name holds the query (without
    /// `..` when there is one), in order, with the cursor pulled back
    /// inside. The cursor is not moved to the first match.
    fn apply_filter(&mut self) {
        let query = self.filter.trim().to_lowercase();
        self.shown = if query.is_empty() {
            self.entries.clone()
        } else {
            self.entries.iter().filter(|e| !e.is_parent() && e.name.to_lowercase().contains(&query)).cloned().collect()
        };
        sort_entries(&mut self.shown, self.sort.0, self.sort.1);
        self.cursor = match (self.cursor, self.shown.len()) {
            (_, 0) => None,
            (Some(i), len) => Some(i.min(len - 1)),
            (None, _) => None,
        };
    }

    fn in_range(&self, index: usize) -> bool {
        index < self.shown.len()
    }

    /// `indexOfName`.
    pub fn index_of_name(&self, name: &str) -> Option<usize> {
        self.shown.iter().position(|e| e.name == name)
    }

    /// Takes the mark off `path`: what was there has gone.
    pub fn unmark(&mut self, path: &str) {
        self.selected.remove(path);
    }

    /// The cursor on the entry whose own name is `name`, the marks as
    /// they are. A link read with `ls` shows more than its name.
    pub fn move_to_name(&mut self, name: &str) {
        let at = self.shown.iter().position(|e| {
            !e.is_parent() && (e.name == name || e.path.strip_suffix(name).is_some_and(|dir| dir.ends_with(['/', '\\'])))
        });
        if let Some(index) = at {
            self.cursor = Some(index);
            self.anchor = Some(index);
        }
    }

    /// `focusIndex`: the cursor on `index` alone.
    pub fn focus_index(&mut self, index: usize) {
        if !self.in_range(index) {
            return;
        }
        self.selected.clear();
        self.cursor = Some(index);
        self.anchor = Some(index);
    }

    /// The cursor on the entry called `name`; a name that is not shown is
    /// ignored.
    pub fn focus_name(&mut self, name: &str) {
        if let Some(index) = self.index_of_name(name) {
            self.focus_index(index);
        }
    }

    /// `clearSelection`: no marks, no cursor, no anchor.
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.cursor = None;
        self.anchor = None;
    }

    /// Whether `Esc` has anything to clear.
    pub fn has_cursor_or_selection(&self) -> bool {
        !self.selected.is_empty() || self.cursor.is_some()
    }

    fn clamped(&self, index: i64) -> usize {
        index.clamp(0, self.shown.len() as i64 - 1) as usize
    }

    /// `moveCursor`: by `delta` rows, kept inside the list; the marks go.
    /// Without a cursor, down counts from above the first row and up from
    /// below the last.
    pub fn move_cursor(&mut self, delta: i64) {
        if self.shown.is_empty() {
            return;
        }
        let base = match self.cursor {
            Some(i) => i as i64,
            None if delta > 0 => -1,
            None => self.shown.len() as i64,
        };
        let index = self.clamped(base + delta);
        self.cursor = Some(index);
        self.anchor = Some(index);
        self.selected.clear();
    }

    /// `moveCursorExtendingSelection`: the cursor moves and everything
    /// from the anchor to it is marked, in place of what was.
    pub fn move_cursor_extending(&mut self, delta: i64) {
        if self.shown.is_empty() {
            return;
        }
        let anchor = self.anchor.unwrap_or(self.cursor.unwrap_or(0));
        self.anchor = Some(anchor);
        let current = self.cursor.unwrap_or(anchor);
        let index = self.clamped(current as i64 + delta);
        self.cursor = Some(index);
        self.set_range(anchor, index);
    }

    /// `toggleSelect`: marks or unmarks the row and puts the cursor on it.
    pub fn toggle_select(&mut self, index: usize) {
        if !self.in_range(index) || !selectable(&self.shown[index]) {
            return;
        }
        self.toggle(index);
        self.cursor = Some(index);
        self.anchor = Some(index);
    }

    /// `toggleSelectKeepingCursorItem` (Ctrl+click): when nothing was
    /// marked, the row the cursor was on is marked with the clicked one.
    pub fn toggle_select_keeping_cursor(&mut self, index: usize) {
        if !self.in_range(index) || !selectable(&self.shown[index]) {
            return;
        }
        if self.selected.is_empty()
            && let Some(previous) = self.cursor
            && previous != index
            && self.in_range(previous)
            && selectable(&self.shown[previous])
        {
            self.selected.insert(self.shown[previous].path.clone());
        }
        self.toggle(index);
        self.cursor = Some(index);
        self.anchor = Some(index);
    }

    fn toggle(&mut self, index: usize) {
        let path = &self.shown[index].path;
        if !self.selected.remove(path) {
            self.selected.insert(path.clone());
        }
    }

    /// `selectRange`: the rows from `from` to `to`, either way round, in
    /// place of what was marked.
    pub fn select_range(&mut self, from: usize, to: usize) {
        if self.shown.is_empty() {
            return;
        }
        self.set_range(from, to);
    }

    /// Shift+click on `index`: from the anchor (or the cursor, or the
    /// first row) to it; the cursor goes there and the anchor stays.
    pub fn select_range_to(&mut self, index: usize) {
        if !self.in_range(index) {
            return;
        }
        let anchor = self.anchor.unwrap_or(self.cursor.unwrap_or(0));
        self.anchor = Some(anchor);
        self.cursor = Some(index);
        self.set_range(anchor, index);
    }

    fn set_range(&mut self, from: usize, to: usize) {
        let last = self.shown.len() - 1;
        let (from, to) = (from.min(last), to.min(last));
        let (low, high) = (from.min(to), from.max(to));
        self.selected = self.shown[low..=high].iter().filter(|e| selectable(e)).map(|e| e.path.clone()).collect();
    }

    /// `toggleSelectAll`: marks every shown entry but `..`, or unmarks
    /// them when all of them already are.
    pub fn toggle_select_all(&mut self) {
        let all = self.shown.iter().filter(|e| selectable(e)).all(|e| self.selected.contains(&e.path));
        for entry in self.shown.iter().filter(|e| selectable(e)) {
            if all {
                self.selected.remove(&entry.path);
            } else {
                self.selected.insert(entry.path.clone());
            }
        }
    }

    /// Whether there is anything to mark or to filter: an entry that is
    /// not `..`.
    pub fn has_selectable(&self) -> bool {
        self.entries.iter().any(selectable)
    }

    /// What the footer counts as chosen: the marked rows that are shown,
    /// or without marks the row under the cursor (never `..`).
    fn chosen(&self) -> Vec<&FileEntry> {
        if self.selected.is_empty() {
            self.cursor_entry().filter(|e| selectable(e)).into_iter().collect()
        } else {
            self.shown.iter().filter(|e| self.selected.contains(&e.path)).collect()
        }
    }

    /// Whether anything is chosen (the footer's icon and colour).
    pub fn has_chosen(&self) -> bool {
        !self.chosen().is_empty()
    }

    /// The footer: `2 items selected`, `1 folder selected`.
    pub fn selection_text(&self) -> String {
        let chosen = self.chosen();
        let n = chosen.len();
        let noun = if n > 0 && chosen.iter().all(|e| e.is_dir) { "folder" } else { "item" };
        format!("{n} {noun}{} selected", if n == 1 { "" } else { "s" })
    }

    /// How many rows there are without `..`.
    pub fn shown_count(&self) -> usize {
        self.shown.iter().filter(|e| selectable(e)).count()
    }

    /// The footer: `5 items total`, `1 item total`.
    pub fn total_text(&self) -> String {
        let n = self.shown_count();
        format!("{n} item{} total", if n == 1 { "" } else { "s" })
    }

    /// The bytes of the marked files that are shown (folders have none).
    pub fn selected_file_bytes(&self) -> u64 {
        self.shown.iter().filter(|e| !e.is_dir && self.selected.contains(&e.path)).map(|e| e.size).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, is_dir: bool) -> FileEntry {
        FileEntry { name: name.into(), path: format!("/home/{name}"), is_dir, size: 1, modified: None, modified_text: None }
    }

    /// Dart's fixture: a pane showing `..`, a, b, c, d (rows 0 to 4).
    fn pane() -> PaneState {
        let mut pane = PaneState::new();
        pane.set_entries(
            vec![item("..", true), item("a", false), item("b", false), item("c", false), item("d", false)],
            SortKey::Name,
            false,
        );
        pane
    }

    fn names(pane: &PaneState) -> Vec<&str> {
        pane.shown().iter().map(|e| e.name.as_str()).collect()
    }

    fn selected(pane: &PaneState) -> Vec<&str> {
        pane.shown().iter().filter(|e| pane.is_selected(e)).map(|e| e.name.as_str()).collect()
    }

    // ---- filter ----

    #[test]
    fn an_empty_filter_shows_every_item() {
        assert_eq!(names(&pane()), ["..", "a", "b", "c", "d"]);
        assert_eq!(pane().cursor(), Some(0));
    }

    #[test]
    fn the_filter_matches_without_regard_to_case_and_hides_the_parent_entry() {
        let mut pane = PaneState::new();
        pane.set_entries(vec![item("..", true), item("Report.txt", false), item("notes.md", false)], SortKey::Name, false);
        pane.set_filter("REP");
        assert_eq!(names(&pane), ["Report.txt"]);
        // Spaces around the query do not count, and spaces alone are no query.
        pane.set_filter("  rep ");
        assert_eq!(names(&pane), ["Report.txt"]);
        pane.set_filter("   ");
        assert_eq!(names(&pane), ["..", "notes.md", "Report.txt"]);
    }

    #[test]
    fn the_cursor_is_pulled_back_when_the_list_gets_shorter() {
        let mut pane = pane();
        pane.focus_index(4);
        pane.set_filter("a");
        assert_eq!(pane.cursor(), Some(0));
    }

    #[test]
    fn nothing_matching_leaves_no_cursor() {
        let mut pane = pane();
        pane.set_filter("zzz");
        assert!(pane.shown().is_empty());
        assert_eq!(pane.cursor(), None);
        assert!(!pane.is_empty());
    }

    #[test]
    fn a_selected_item_is_still_selected_after_filtering() {
        let mut pane = pane();
        pane.toggle_select(2);
        pane.set_filter("b");
        assert_eq!(selected(&pane), ["b"]);
        // And one the filter hides is still marked when it is back.
        pane.set_filter("c");
        assert_eq!(selected(&pane), Vec::<&str>::new());
        assert_eq!(pane.selected_count(), 1);
        pane.set_filter("");
        assert_eq!(selected(&pane), ["b"]);
    }

    #[test]
    fn closing_the_filter_clears_the_text_and_restores_the_list() {
        let mut pane = pane();
        pane.open_filter();
        pane.set_filter("a");
        assert!(pane.filtering());
        assert_eq!(names(&pane).len(), 1);
        pane.close_filter();
        assert!(!pane.filtering());
        assert_eq!(pane.filter(), "");
        assert_eq!(names(&pane).len(), 5);
    }

    // ---- cursor ----

    #[test]
    fn the_cursor_moves_by_the_delta_and_stops_at_the_ends() {
        let mut pane = pane();
        pane.move_cursor(2);
        assert_eq!(pane.cursor(), Some(2));
        pane.move_cursor(10);
        assert_eq!(pane.cursor(), Some(4));
        pane.move_cursor(-10);
        assert_eq!(pane.cursor(), Some(0));
    }

    #[test]
    fn with_no_cursor_down_starts_at_the_first_row_and_up_at_the_last() {
        let mut pane = pane();
        pane.clear_selection();
        pane.move_cursor(1);
        assert_eq!(pane.cursor(), Some(0));
        pane.clear_selection();
        pane.move_cursor(-1);
        assert_eq!(pane.cursor(), Some(4));
    }

    #[test]
    fn a_plain_move_drops_the_multi_selection() {
        let mut pane = pane();
        pane.toggle_select(1);
        pane.toggle_select(2);
        pane.move_cursor(1);
        assert_eq!(selected(&pane), Vec::<&str>::new());
        assert_eq!(pane.cursor(), Some(3));
    }

    #[test]
    fn nothing_happens_in_an_empty_pane() {
        let mut pane = PaneState::new();
        pane.set_entries(Vec::new(), SortKey::Name, false);
        assert_eq!(pane.cursor(), None);
        pane.move_cursor(1);
        pane.move_cursor_extending(1);
        pane.toggle_select(0);
        pane.toggle_select_keeping_cursor(0);
        pane.select_range(0, 3);
        pane.select_range_to(2);
        pane.toggle_select_all();
        assert_eq!(pane.cursor(), None);
        assert_eq!(pane.selected_count(), 0);
        assert!(pane.is_empty());
    }

    #[test]
    fn a_shift_move_selects_from_the_anchor_to_the_cursor() {
        let mut pane = pane();
        pane.focus_index(1);
        pane.move_cursor_extending(2);
        assert_eq!(pane.cursor(), Some(3));
        assert_eq!(selected(&pane), ["a", "b", "c"]);
    }

    #[test]
    fn a_shift_move_back_past_the_anchor_selects_the_other_way() {
        let mut pane = pane();
        pane.focus_index(3);
        pane.move_cursor_extending(1);
        assert_eq!(selected(&pane), ["c", "d"]);
        pane.move_cursor_extending(-3);
        assert_eq!(pane.cursor(), Some(1));
        assert_eq!(selected(&pane), ["a", "b", "c"]);
        // Up to the parent entry: it is in the range and not in the marks.
        pane.move_cursor_extending(-1);
        assert_eq!(pane.cursor(), Some(0));
        assert_eq!(selected(&pane), ["a", "b", "c"]);
    }

    // ---- selection ----

    #[test]
    fn toggle_selects_an_item_then_unselects_it_and_moves_the_cursor_there() {
        let mut pane = pane();
        pane.toggle_select(2);
        assert_eq!(selected(&pane), ["b"]);
        assert_eq!(pane.cursor(), Some(2));
        pane.toggle_select(2);
        assert_eq!(selected(&pane), Vec::<&str>::new());
        assert_eq!(pane.cursor(), Some(2));
    }

    #[test]
    fn the_parent_entry_cannot_be_selected() {
        let mut pane = pane();
        pane.focus_index(2);
        pane.toggle_select(0);
        assert_eq!(pane.selected_count(), 0);
        assert_eq!(pane.cursor(), Some(2));
    }

    #[test]
    fn an_out_of_range_index_is_ignored() {
        let mut pane = pane();
        pane.toggle_select(99);
        pane.focus_index(99);
        pane.select_range_to(99);
        assert_eq!(pane.selected_count(), 0);
        assert_eq!(pane.cursor(), Some(0));
    }

    #[test]
    fn a_ctrl_click_also_keeps_the_item_the_cursor_was_on() {
        let mut pane = pane();
        pane.focus_index(1);
        pane.toggle_select_keeping_cursor(3);
        assert_eq!(selected(&pane), ["a", "c"]);
        assert_eq!(pane.cursor(), Some(3));
        // Not the parent entry, and not the clicked row twice.
        let mut pane = self::pane();
        pane.toggle_select_keeping_cursor(2);
        assert_eq!(selected(&pane), ["b"]);
        pane.clear_selection();
        pane.focus_index(2);
        pane.toggle_select_keeping_cursor(2);
        assert_eq!(selected(&pane), ["b"]);
    }

    #[test]
    fn a_ctrl_click_on_a_selected_item_unselects_only_that_item() {
        let mut pane = pane();
        pane.toggle_select(1);
        pane.toggle_select(2);
        pane.toggle_select_keeping_cursor(1);
        assert_eq!(selected(&pane), ["b"]);
    }

    #[test]
    fn a_range_replaces_the_selection_and_skips_the_parent_entry() {
        let mut pane = pane();
        pane.toggle_select(4);
        pane.select_range(2, 0);
        assert_eq!(selected(&pane), ["a", "b"]);
        // Shift+click: from the anchor to the clicked row.
        pane.focus_index(3);
        pane.select_range_to(1);
        assert_eq!(selected(&pane), ["a", "b", "c"]);
        assert_eq!(pane.cursor(), Some(1));
        pane.select_range_to(4);
        assert_eq!(selected(&pane), ["c", "d"]);
    }

    #[test]
    fn select_all_selects_everything_but_the_parent_entry_then_clears() {
        let mut pane = pane();
        pane.toggle_select_all();
        assert_eq!(selected(&pane), ["a", "b", "c", "d"]);
        pane.toggle_select_all();
        assert_eq!(pane.selected_count(), 0);
    }

    #[test]
    fn select_all_completes_a_partial_selection() {
        let mut pane = pane();
        pane.toggle_select(2);
        pane.toggle_select_all();
        assert_eq!(selected(&pane), ["a", "b", "c", "d"]);
    }

    #[test]
    fn clearing_the_selection_also_removes_the_cursor_and_anchor() {
        let mut pane = pane();
        pane.toggle_select(2);
        assert!(pane.has_cursor_or_selection());
        pane.clear_selection();
        assert_eq!((pane.cursor(), pane.selected_count()), (None, 0));
        assert!(!pane.has_cursor_or_selection());
        // The anchor is gone: a shift-move begins at the first row.
        pane.move_cursor_extending(2);
        assert_eq!(selected(&pane), ["a", "b"]);
    }

    // ---- focus ----

    #[test]
    fn focus_moves_the_cursor_and_drops_the_multi_selection() {
        let mut pane = pane();
        pane.toggle_select(1);
        pane.focus_name("c");
        assert_eq!(pane.cursor(), Some(3));
        assert_eq!(pane.selected_count(), 0);
    }

    #[test]
    fn focus_ignores_a_missing_name() {
        let mut pane = pane();
        pane.toggle_select(1);
        pane.focus_name("nope");
        assert_eq!(pane.cursor(), Some(1));
        assert_eq!(selected(&pane), ["a"]);
    }

    // ---- order, footer ----

    #[test]
    fn another_order_keeps_the_cursor_and_the_marks_on_their_entries() {
        let mut pane = pane();
        pane.toggle_select(1);
        pane.resort(SortKey::Name, true);
        assert_eq!(names(&pane), ["..", "d", "c", "b", "a"]);
        assert_eq!(pane.cursor(), Some(4));
        assert_eq!(selected(&pane), ["a"]);
        assert_eq!(pane.sort(), (SortKey::Name, true));
    }

    #[test]
    fn the_footer_counts_the_cursor_row_when_nothing_is_marked() {
        let mut pane = PaneState::new();
        pane.set_entries(vec![item("..", true), item("lib", true), item("src", true), item("a", false)], SortKey::Name, false);
        // The cursor on `..` chooses nothing.
        assert_eq!((pane.selection_text().as_str(), pane.has_chosen()), ("0 items selected", false));
        assert_eq!(pane.total_text(), "3 items total");
        pane.focus_index(1);
        assert_eq!((pane.selection_text().as_str(), pane.has_chosen()), ("1 folder selected", true));
        pane.focus_index(3);
        assert_eq!(pane.selection_text(), "1 item selected");
        pane.toggle_select(1);
        pane.toggle_select(2);
        assert_eq!(pane.selection_text(), "2 folders selected");
        pane.toggle_select(3);
        assert_eq!(pane.selection_text(), "3 items selected");
        assert_eq!(pane.selected_file_bytes(), 1);
        pane.clear_selection();
        assert_eq!(pane.selection_text(), "0 items selected");
        // One entry: no plural.
        pane.set_filter("lib");
        assert_eq!(pane.total_text(), "1 item total");
        assert!(pane.has_selectable());
    }

    #[test]
    fn a_pane_given_another_node_is_as_new_but_for_its_order() {
        let mut pane = pane();
        pane.resort(SortKey::Size, true);
        pane.toggle_select(2);
        pane.open_filter();
        pane.set_filter("b");
        pane.reset();
        assert!(pane.is_empty());
        assert_eq!((pane.cursor(), pane.selected_count(), pane.filter(), pane.filtering()), (Some(0), 0, "", false));
        assert_eq!(pane.sort(), (SortKey::Size, true));
    }

    #[test]
    fn the_sizes_of_folders_put_them_in_order_and_move_no_mark() {
        let mut pane = PaneState::new();
        pane.set_entries(
            vec![item("..", true), item("a", true), item("b", true), item("c", true), item("d", false)],
            SortKey::Size,
            true,
        );
        assert_eq!(names(&pane), ["..", "c", "b", "a", "d"]);
        // On "c"; a selection held with Shift begins there.
        pane.focus_index(1);
        pane.set_folder_sizes(|path| match path {
            "/home/a" => Some(50),
            "/home/b" => Some(900),
            _ => None,
        });
        assert_eq!(names(&pane), ["..", "b", "a", "c", "d"]);
        assert_eq!(pane.cursor_entry().unwrap().name, "c");
        pane.select_range_to(2);
        assert_eq!(selected(&pane), ["a", "c"]);
        // The way up and the files keep what they have.
        assert_eq!(pane.shown().iter().map(|e| e.size).collect::<Vec<_>>(), [1, 900, 50, 0, 1]);
    }
}
