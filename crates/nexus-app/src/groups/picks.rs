//! The group dialog's ticks, kept as session ids so that a new search does
//! not drop them (`palette/selection.rs` is row-indexed and cannot).

use std::collections::BTreeSet;

#[derive(Clone, Debug, Default)]
pub struct Picks {
    picked: BTreeSet<String>,
    cursor: usize,
    /// Where the current Shift+↑/↓ run started.
    anchor: Option<usize>,
    /// The ids the current Shift run ticked (only those are unticked when it
    /// shrinks back).
    run: BTreeSet<String>,
}

impl Picks {
    pub fn new(picked: impl IntoIterator<Item = String>) -> Picks {
        Picks { picked: picked.into_iter().collect(), ..Picks::default() }
    }

    pub fn picked(&self) -> &BTreeSet<String> {
        &self.picked
    }

    pub fn count(&self) -> usize {
        self.picked.len()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_picked(&self, id: &str) -> bool {
        self.picked.contains(id)
    }

    /// The list was searched again: the cursor goes to the top, ticks stay.
    pub fn new_search(&mut self) {
        self.cursor = 0;
        self.end_run();
    }

    /// ↑/↓ and Ctrl+↑/↓: moves the cursor within `shown`.
    pub fn move_by(&mut self, delta: i32, shown: &[String]) {
        self.cursor = Self::moved(self.cursor, delta, shown.len());
        self.end_run();
    }

    /// Click, Ctrl+click, Space, Ctrl+Space: flips `row`, which becomes the cursor.
    pub fn toggle(&mut self, row: usize, shown: &[String]) {
        let Some(id) = shown.get(row) else { return };
        if !self.picked.remove(id) {
            self.picked.insert(id.clone());
        }
        self.cursor = row;
        self.end_run();
    }

    /// Shift+↑/↓: ticks every row between where the run started and the cursor.
    pub fn extend_by(&mut self, delta: i32, shown: &[String]) {
        if shown.is_empty() {
            return;
        }
        let anchor = *self.anchor.get_or_insert(self.cursor.min(shown.len() - 1));
        self.cursor = Self::moved(self.cursor, delta, shown.len());
        let (lo, hi) = (anchor.min(self.cursor), anchor.max(self.cursor));
        let inside: BTreeSet<&String> = shown[lo..=hi].iter().collect();
        let left: Vec<String> = self.run.iter().filter(|id| !inside.contains(id)).cloned().collect();
        for id in left {
            self.run.remove(&id);
            self.picked.remove(&id);
        }
        for id in inside {
            if self.picked.insert(id.clone()) {
                self.run.insert(id.clone());
            }
        }
    }

    fn moved(cursor: usize, delta: i32, len: usize) -> usize {
        if len == 0 {
            return 0;
        }
        (cursor as i64 + delta as i64).clamp(0, len as i64 - 1) as usize
    }

    fn end_run(&mut self) {
        self.anchor = None;
        self.run.clear();
    }

    /// Ctrl+A: ticks every shown row.
    pub fn pick_all(&mut self, shown: &[String]) {
        self.picked.extend(shown.iter().cloned());
        self.end_run();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    fn picked(p: &Picks) -> Vec<&str> {
        p.picked().iter().map(String::as_str).collect()
    }

    #[test]
    fn picks_survive_a_new_search() {
        let mut p = Picks::new([]);
        p.toggle(0, &ids(&["a", "b"]));
        p.new_search();
        p.move_by(1, &ids(&["b"]));
        assert_eq!(p.count(), 1);
        assert!(p.is_picked("a"));
        assert_eq!(p.cursor(), 0);
    }

    #[test]
    fn toggle_flips_and_moves_the_cursor() {
        let shown = ids(&["a", "b", "c"]);
        let mut p = Picks::new(ids(&["c"]));
        p.toggle(1, &shown);
        assert_eq!(picked(&p), ["b", "c"]);
        assert_eq!(p.cursor(), 1);
        p.toggle(2, &shown);
        assert_eq!(picked(&p), ["b"]);
        assert_eq!(p.cursor(), 2);
    }

    #[test]
    fn shift_extends_and_shrinks_its_own_run() {
        let shown = ids(&["a", "b", "c", "d"]);
        let mut p = Picks::new([]);
        p.toggle(1, &shown);
        p.move_by(-1, &shown);
        p.extend_by(2, &shown);
        assert_eq!(picked(&p), ["a", "b", "c"]);
        p.extend_by(-2, &shown);
        assert_eq!(picked(&p), ["a", "b"], "b was ticked before the run");
        assert_eq!(p.cursor(), 0);
    }

    #[test]
    fn ctrl_a_ticks_every_shown_row_only() {
        let mut p = Picks::new(ids(&["z"]));
        p.pick_all(&ids(&["a", "b"]));
        assert_eq!(picked(&p), ["a", "b", "z"]);
    }

    #[test]
    fn the_cursor_stays_inside_the_list() {
        let mut p = Picks::new([]);
        p.move_by(1, &[]);
        assert_eq!(p.cursor(), 0);
        let shown = ids(&["a", "b"]);
        p.move_by(5, &shown);
        assert_eq!(p.cursor(), 1);
        p.move_by(-5, &shown);
        assert_eq!(p.cursor(), 0);
    }
}
