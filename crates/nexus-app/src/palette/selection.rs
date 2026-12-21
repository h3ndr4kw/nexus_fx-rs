//! The palette's cursor and its keyboard picks (not in Dart): several
//! sessions open at once from quick connect, with the keys of the Sessions
//! dialog's search box. Rows are positions in the filtered list; `pickable`
//! says which of them are sessions.

use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    cursor: usize,
    /// `None`: the cursor row alone is chosen. `Some`: these rows are, and
    /// the cursor may sit outside them (Ctrl+Arrow, Ctrl+Space, Shift).
    picks: Option<BTreeSet<usize>>,
    /// Where a Shift range starts.
    anchor: Option<usize>,
}

impl Selection {
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// A new query: row 0 alone.
    pub fn reset(&mut self) {
        *self = Selection::default();
    }

    /// A plain arrow: the cursor moves, stopping at the ends, and is the
    /// one choice again.
    pub fn move_by(&mut self, delta: i32, len: usize) {
        self.cursor = step(self.cursor, len, delta);
        self.picks = None;
        self.anchor = None;
    }

    /// Ctrl+Up/Down: the cursor moves, the picks stay. The first time, the
    /// cursor's session becomes the first pick.
    pub fn move_keeping(&mut self, delta: i32, pickable: &[bool]) {
        if pickable.is_empty() {
            return;
        }
        self.keep_picks(pickable);
        self.cursor = step(self.cursor, pickable.len(), delta);
    }

    /// Ctrl+Space (`row` is the cursor) or Ctrl+click: `row` in or out of
    /// the picks, and the cursor on it. Nothing on a row that is no session.
    pub fn toggle(&mut self, row: usize, pickable: &[bool]) {
        if !pickable.get(row).copied().unwrap_or(false) {
            return;
        }
        self.keep_picks(pickable);
        let picks = self.picks.get_or_insert_with(BTreeSet::new);
        if !picks.remove(&row) {
            picks.insert(row);
        }
        self.cursor = row;
        self.anchor = Some(row);
    }

    /// Shift+Up/Down: every session from the anchor to the cursor. It
    /// stops at a row that is no session.
    pub fn extend_by(&mut self, delta: i32, pickable: &[bool]) {
        if !pickable.get(self.cursor).copied().unwrap_or(false) {
            return;
        }
        let next = self.cursor as i64 + i64::from(delta);
        if next < 0 || next >= pickable.len() as i64 || !pickable[next as usize] {
            return;
        }
        let anchor = self.anchor.unwrap_or(self.cursor);
        self.anchor = Some(anchor);
        self.cursor = next as usize;
        let (from, to) = (anchor.min(self.cursor), anchor.max(self.cursor));
        self.picks = Some((from..=to).filter(|&r| pickable[r]).collect());
    }

    /// The picked rows in list order, or `None` when the cursor row alone
    /// is chosen.
    pub fn picks(&self) -> Option<Vec<usize>> {
        self.picks.as_ref().map(|p| p.iter().copied().collect())
    }

    /// How many sessions are picked (0 without picks).
    pub fn count(&self) -> usize {
        self.picks.as_ref().map_or(0, BTreeSet::len)
    }

    /// Whether `row` is drawn chosen: a pick, else the cursor row.
    pub fn highlights(&self, row: usize) -> bool {
        match &self.picks {
            Some(picks) => picks.contains(&row),
            None => row == self.cursor,
        }
    }

    /// The cursor row while it is not one of the picks: an outline only.
    pub fn is_cursor_only(&self, row: usize) -> bool {
        self.picks.is_some() && row == self.cursor && !self.highlights(row)
    }

    fn keep_picks(&mut self, pickable: &[bool]) {
        if self.picks.is_none() {
            let mut picks = BTreeSet::new();
            if pickable.get(self.cursor).copied().unwrap_or(false) {
                picks.insert(self.cursor);
            }
            self.picks = Some(picks);
            self.anchor = Some(self.cursor);
        }
    }
}

/// One row on, stopping at the ends (Dart clamps).
fn step(cursor: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    (cursor as i64 + i64::from(delta)).clamp(0, len as i64 - 1) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIVE: [bool; 5] = [true; 5];

    #[test]
    fn plain_arrows_choose_one_row() {
        let mut s = Selection::default();
        s.move_by(1, 5);
        assert_eq!((s.cursor(), s.picks()), (1, None));
        assert!(s.highlights(1) && !s.highlights(0));
        s.move_by(-3, 5);
        assert_eq!(s.cursor(), 0);
        s.move_by(9, 5);
        assert_eq!(s.cursor(), 4);
        s.move_by(1, 0);
        assert_eq!(s.cursor(), 0);
    }

    #[test]
    fn shift_picks_a_range_and_ctrl_keys_change_it() {
        let mut s = Selection::default();
        s.extend_by(1, &FIVE);
        s.extend_by(1, &FIVE);
        assert_eq!(s.picks(), Some(vec![0, 1, 2]));
        assert_eq!(s.count(), 3);
        // Ctrl+Space takes the cursor row out; the cursor stays there.
        s.toggle(s.cursor(), &FIVE);
        assert_eq!(s.picks(), Some(vec![0, 1]));
        assert_eq!(s.cursor(), 2);
        assert!(!s.highlights(2) && s.is_cursor_only(2));
        // Ctrl+Down moves and keeps; Ctrl+Space adds.
        s.move_keeping(1, &FIVE);
        assert_eq!((s.cursor(), s.picks()), (3, Some(vec![0, 1])));
        s.toggle(s.cursor(), &FIVE);
        assert_eq!(s.picks(), Some(vec![0, 1, 3]));
        assert!(!s.is_cursor_only(3));
        // A plain arrow is one row again.
        s.move_by(-1, 5);
        assert_eq!((s.cursor(), s.picks()), (2, None));
        assert!(!s.is_cursor_only(2));
    }

    #[test]
    fn ctrl_arrows_from_one_row_keep_it_and_unpicking_all_leaves_nothing() {
        let mut s = Selection::default();
        s.move_keeping(1, &FIVE);
        s.toggle(s.cursor(), &FIVE);
        assert_eq!(s.picks(), Some(vec![0, 1]));
        s.toggle(1, &FIVE);
        s.toggle(0, &FIVE);
        assert_eq!(s.picks(), Some(vec![]), "picking on, nothing picked");
        assert_eq!(s.cursor(), 0);
        s.reset();
        assert_eq!((s.cursor(), s.picks()), (0, None));
    }

    #[test]
    fn a_shift_range_after_ctrl_space_starts_at_the_last_toggle() {
        let mut s = Selection::default();
        s.move_by(1, 5);
        s.move_by(1, 5);
        s.toggle(4, &FIVE); // a Ctrl+click: picks 2 and 4, cursor on 4
        assert_eq!(s.picks(), Some(vec![2, 4]));
        s.extend_by(-1, &FIVE);
        assert_eq!(s.picks(), Some(vec![3, 4]));
    }

    #[test]
    fn rows_that_are_no_session_are_never_picked() {
        // Two sessions, then the commands of the full palette.
        let rows = [true, true, false, false];
        let mut s = Selection::default();
        s.extend_by(1, &rows);
        s.extend_by(1, &rows);
        assert_eq!((s.cursor(), s.picks()), (1, Some(vec![0, 1])), "Shift stops at a command");
        s.move_keeping(1, &rows);
        s.toggle(s.cursor(), &rows);
        assert_eq!((s.cursor(), s.picks()), (2, Some(vec![0, 1])));
        s.extend_by(1, &rows);
        assert_eq!(s.cursor(), 2, "Shift does nothing on a command");
        // Ctrl+Down from a command picks nothing first.
        let mut s = Selection::default();
        s.move_by(3, 4);
        s.move_keeping(-1, &rows);
        assert_eq!(s.picks(), Some(vec![]));
        // No rows: nothing moves.
        s.move_keeping(1, &[]);
        assert_eq!(s.cursor(), 2);
    }
}
