//! Pure tab and pane bookkeeping (no gpui), ported from
//! `terminal_tab_controller.dart` and `nexus_screen_tabs.dart` (commit 313ba7f).

use std::collections::HashSet;

use nexus_core::workspace::SessionId;

/// One of the two tab strips.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pane {
    #[default]
    Left,
    Right,
}

impl Pane {
    fn ix(self) -> usize {
        match self {
            Pane::Left => 0,
            Pane::Right => 1,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tab {
    pub session: SessionId,
    pub profile_id: String,
    pub title: String,
}

/// Tabs of both panes plus the active tab of each and which pane has focus.
/// Mirrors `TerminalTabController`: `focused == Right` is
/// `lastActivePaneIsRight`, `split` is `isSplitView`.
#[derive(Default, Debug)]
pub struct Tabs {
    left: Vec<Tab>,
    right: Vec<Tab>,
    active: [Option<usize>; 2],
    focused: Pane,
    split: bool,
    /// Tabs the sidebar's choice hides from the strip (design §5.1).
    hidden: HashSet<SessionId>,
}

/// 1 for `base` itself, N for `<base> #N`, None for any other label.
fn duplicate_number(base: &str, label: &str) -> Option<u32> {
    if label == base {
        return Some(1);
    }
    let (head, n) = split_suffix(label)?;
    if head == base { Some(n) } else { None }
}

/// Splits a trailing ` #<digits>` off `label`.
fn split_suffix(label: &str) -> Option<(&str, u32)> {
    let pos = label.rfind(" #")?;
    let digits = &label[pos + 2..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((&label[..pos], digits.parse().ok()?))
}

fn base_of(label: &str) -> &str {
    split_suffix(label).map_or(label, |(b, _)| b)
}

/// Where a duplicate titled `new_label` goes in a pane showing `pane_labels`:
/// after the last tab of its group with a lower number. `fallback` when the
/// pane has no such tab.
pub fn duplicate_insert_index(pane_labels: &[&str], new_label: &str, fallback: usize) -> usize {
    let base = base_of(new_label);
    let Some(n) = duplicate_number(base, new_label) else { return fallback };
    for (i, label) in pane_labels.iter().enumerate().rev() {
        if duplicate_number(base, label).is_some_and(|m| m < n) {
            return i + 1;
        }
    }
    fallback
}

impl Tabs {
    pub fn left(&self) -> &[Tab] {
        &self.left
    }
    pub fn right(&self) -> &[Tab] {
        &self.right
    }
    pub fn is_split(&self) -> bool {
        self.split
    }
    // Used only by tests until the terminal view's focus (Task 19).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn focused(&self) -> Pane {
        self.focused
    }
    pub fn active(&self, pane: Pane) -> Option<usize> {
        self.active[pane.ix()]
    }
    pub fn tabs(&self, pane: Pane) -> &[Tab] {
        match pane {
            Pane::Left => &self.left,
            Pane::Right => &self.right,
        }
    }
    fn list_mut(&mut self, pane: Pane) -> &mut Vec<Tab> {
        match pane {
            Pane::Left => &mut self.left,
            Pane::Right => &mut self.right,
        }
    }

    /// The pane keyboard actions act on (`_isSplitView && _lastActivePaneIsRight
    /// && _rightTabs.isNotEmpty`).
    pub fn effective_pane(&self) -> Pane {
        if self.split && self.focused == Pane::Right && !self.right.is_empty() {
            Pane::Right
        } else {
            Pane::Left
        }
    }

    /// `activeConnection`: the focused pane's active tab, else the left one.
    // Used only by tests until the terminal view and command pane (Task 19 on).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn active_tab(&self) -> Option<&Tab> {
        if self.focused == Pane::Right
            && let Some(tab) = self.active[1].and_then(|i| self.right.get(i))
        {
            return Some(tab);
        }
        self.active[0].and_then(|i| self.left.get(i))
    }

    /// Opens `tab` at the end of the right pane when split, else the left
    /// (`_openSshTab`: `isRightPane ?? _isSplitView`), and activates it.
    // Used only by tests until `_openSshTab` callers (runbooks, later stages).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn open(&mut self, tab: Tab) {
        let pane = if self.split { Pane::Right } else { Pane::Left };
        let at = self.tabs(pane).len();
        self.open_at(pane, at, tab);
    }

    /// `addTab`: insert at `index` (clamped), activate, focus the pane.
    pub fn open_at(&mut self, pane: Pane, index: usize, tab: Tab) {
        let list = self.list_mut(pane);
        let index = index.min(list.len());
        list.insert(index, tab);
        self.active[pane.ix()] = Some(index);
        self.focused = pane;
        if pane == Pane::Right {
            self.split = true;
        }
    }

    /// `closeTabAt`: the active index stays put and only clamps to the new
    /// end, so closing a tab before the active one activates its successor.
    pub fn close(&mut self, pane: Pane, index: usize) -> Option<Tab> {
        if index >= self.tabs(pane).len() {
            return None;
        }
        let tab = self.list_mut(pane).remove(index);
        let len = self.tabs(pane).len();
        self.active[pane.ix()] = match self.active[pane.ix()] {
            _ if len == 0 => None,
            Some(a) if a >= len => Some(len - 1),
            other => other,
        };
        // `_closeTab`: no tabs anywhere leaves split view.
        if (pane == Pane::Right && len == 0) || (self.left.is_empty() && self.right.is_empty()) {
            self.split = false;
            self.focused = Pane::Left;
        }
        Some(tab)
    }

    /// Closes every tab of `pane` except `keep`; the kept one becomes active.
    /// Returns the closed tabs in strip order.
    // Unfiltered `_closeOtherTabs`; the app closes only shown tabs (`close_shown_others`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn close_others(&mut self, pane: Pane, keep: usize) -> Vec<Tab> {
        if keep >= self.tabs(pane).len() {
            return Vec::new();
        }
        let list = self.list_mut(pane);
        let kept = list.remove(keep);
        let closed = std::mem::replace(list, vec![kept]);
        self.active[pane.ix()] = Some(0);
        closed
    }

    /// Closes everything and resets split and focus.
    pub fn close_all(&mut self) -> Vec<Tab> {
        let mut closed = std::mem::take(&mut self.left);
        closed.append(&mut self.right);
        self.active = [None, None];
        self.split = false;
        self.focused = Pane::Left;
        closed
    }

    /// `setActiveTab` / `setActiveRightTab`: clamp, activate, focus.
    pub fn select(&mut self, pane: Pane, index: usize) {
        let len = self.tabs(pane).len();
        if len == 0 {
            return;
        }
        self.active[pane.ix()] = Some(index.min(len - 1));
        self.focused = pane;
    }

    /// Hides `hidden` from the strip. A pane whose active tab is hidden
    /// shows its first shown tab instead.
    pub fn set_hidden(&mut self, hidden: HashSet<SessionId>) {
        self.hidden = hidden;
        for pane in [Pane::Left, Pane::Right] {
            let i = pane.ix();
            let active_hidden = self.active[i].and_then(|a| self.tabs(pane).get(a)).is_some_and(|t| self.hidden.contains(&t.session));
            if active_hidden && let Some(first) = self.shown_indices(pane).first() {
                self.active[i] = Some(*first);
            }
        }
        // Keys go to a pane that shows a tab.
        let pane = self.effective_pane();
        let other = if pane == Pane::Left { Pane::Right } else { Pane::Left };
        if self.shown_tab(pane).is_none() && self.shown_tab(other).is_some() {
            self.focused = other;
        }
    }

    pub fn is_hidden(&self, session: SessionId) -> bool {
        self.hidden.contains(&session)
    }

    /// The indices of the tabs of `pane` the strip shows.
    pub fn shown_indices(&self, pane: Pane) -> Vec<usize> {
        self.tabs(pane).iter().enumerate().filter(|(_, t)| !self.hidden.contains(&t.session)).map(|(i, _)| i).collect()
    }

    /// The active tab of `pane` when the strip shows it.
    pub fn shown_tab(&self, pane: Pane) -> Option<&Tab> {
        let tabs = self.tabs(pane);
        if tabs.is_empty() {
            return None;
        }
        let tab = &tabs[self.active[pane.ix()].unwrap_or(0).min(tabs.len() - 1)];
        (!self.hidden.contains(&tab.session)).then_some(tab)
    }

    /// The tab in front: the focused pane's shown tab, else the other
    /// pane's; never a hidden tab.
    pub fn front_tab(&self) -> Option<&Tab> {
        let pane = self.effective_pane();
        let other = if pane == Pane::Left { Pane::Right } else { Pane::Left };
        self.shown_tab(pane).or_else(|| self.shown_tab(other))
    }

    /// `Close Other Tabs` with a filter on: the other tabs the strip shows;
    /// hidden tabs stay open.
    pub fn close_shown_others(&mut self, pane: Pane, keep: usize) -> Vec<Tab> {
        let Some(kept) = self.tabs(pane).get(keep).map(|t| t.session) else { return Vec::new() };
        let (gone, stay): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(self.list_mut(pane)).into_iter().partition(|t| t.session != kept && !self.hidden.contains(&t.session));
        *self.list_mut(pane) = stay;
        let at = self.tabs(pane).iter().position(|t| t.session == kept);
        self.active[pane.ix()] = at;
        self.focused = pane;
        gone
    }

    pub fn next(&mut self) {
        self.step(1);
    }

    pub fn prev(&mut self) {
        self.step(-1);
    }

    /// Walks the shown tabs only.
    fn step(&mut self, delta: isize) {
        let pane = self.effective_pane();
        let shown = self.shown_indices(pane);
        let len = shown.len() as isize;
        if len == 0 {
            return;
        }
        let cur = self.active[pane.ix()].unwrap_or(0);
        let at = shown.iter().position(|&i| i == cur).unwrap_or(0) as isize;
        self.active[pane.ix()] = Some(shown[(at + delta).rem_euclid(len) as usize]);
    }

    /// Alt+1..9 (`_selectTabAtIndex(n - 1)`): the nth tab of the effective
    /// pane; nothing when there is no such tab. 9 is the ninth, not the last.
    pub fn select_number(&mut self, n: usize) {
        let pane = self.effective_pane();
        let shown = self.shown_indices(pane);
        if (1..=9).contains(&n) && n <= shown.len() {
            self.active[pane.ix()] = Some(shown[n - 1]);
        }
    }

    /// Split on only flags it; off merges right tabs onto the end of the left
    /// pane (`_toggleSplitView`).
    pub fn set_split(&mut self, on: bool) {
        if on {
            self.split = true;
            return;
        }
        if !self.split {
            return;
        }
        let mut right = std::mem::take(&mut self.right);
        self.left.append(&mut right);
        self.active[1] = None;
        if self.active[0].is_none() && !self.left.is_empty() {
            self.active[0] = Some(0);
        }
        self.split = false;
        self.focused = Pane::Left;
    }

    /// Label for a duplicate of a tab titled `source`: `<base> #N`, lowest
    /// free N >= 2; the bare base counts as #1.
    pub fn duplicate_title(&self, source: &str) -> String {
        let base = base_of(source);
        let used: Vec<u32> = self
            .left
            .iter()
            .chain(&self.right)
            .filter_map(|t| duplicate_number(base, &t.title))
            .collect();
        let n = (2..).find(|n| !used.contains(n)).unwrap_or(2);
        format!("{base} #{n}")
    }

    /// Where the tab of `session` is.
    pub fn position(&self, session: SessionId) -> Option<(Pane, usize)> {
        [Pane::Left, Pane::Right]
            .into_iter()
            .find_map(|pane| self.tabs(pane).iter().position(|t| t.session == session).map(|i| (pane, i)))
    }

    /// A press in a pane's body (`_lastActivePaneIsRight = isRightPane`),
    /// also when that pane has no tabs.
    pub fn focus_pane(&mut self, pane: Pane) {
        self.focused = pane;
    }

    /// `moveTab`: moves the tab to slot `to_index` of `to_pane` (a gap as the
    /// destination looks before the move) and activates it.
    // Used only by tests until tab drag and drop (not in Task 18).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn move_tab(&mut self, session: SessionId, to_pane: Pane, to_index: usize) {
        let from = if self.right.iter().any(|t| t.session == session) { Pane::Right } else { Pane::Left };
        let Some(from_index) = self.tabs(from).iter().position(|t| t.session == session) else { return };
        let same = from == to_pane;
        let mut target = to_index.min(self.tabs(to_pane).len());
        if same && from_index < target {
            target -= 1;
        }
        if same && target == from_index {
            self.active[to_pane.ix()] = Some(from_index);
            self.focused = to_pane;
            return;
        }

        let active_src = self.active[from.ix()].and_then(|i| self.tabs(from).get(i)).map(|t| t.session);
        let tab = self.list_mut(from).remove(from_index);
        self.list_mut(to_pane).insert(target, tab);

        if !same {
            let len = self.tabs(from).len();
            self.active[from.ix()] = match active_src {
                Some(s) if s != session => self.tabs(from).iter().position(|t| t.session == s),
                _ if len == 0 => None,
                _ => Some(from_index.min(len - 1)),
            };
        }

        self.active[to_pane.ix()] = Some(target);
        self.focused = to_pane;
        if self.right.is_empty() {
            self.split = false;
            self.focused = Pane::Left;
        } else if to_pane == Pane::Right {
            self.split = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: u64, title: &str) -> Tab {
        Tab { session: SessionId(id), profile_id: format!("p{id}"), title: title.into() }
    }
    fn ids(v: &[Tab]) -> Vec<u64> {
        v.iter().map(|t| t.session.0).collect()
    }
    fn four() -> Tabs {
        let mut tabs = Tabs::default();
        for (i, n) in ["a", "b", "c", "d"].iter().enumerate() {
            tabs.open(t(i as u64 + 1, n));
        }
        tabs
    }

    fn hide(n: &[u64]) -> std::collections::HashSet<SessionId> {
        n.iter().map(|&i| SessionId(i)).collect()
    }

    #[test]
    fn hiding_the_active_tab_moves_to_the_first_shown() {
        let mut tabs = Tabs::default();
        for (i, n) in ["a", "b", "c"].iter().enumerate() {
            tabs.open(t(i as u64 + 1, n));
        }
        tabs.select(Pane::Left, 0);
        tabs.set_hidden(hide(&[1]));
        assert_eq!(tabs.active(Pane::Left), Some(1));
        assert_eq!(tabs.shown_tab(Pane::Left).map(|t| t.session), Some(SessionId(2)));
        assert!(tabs.is_hidden(SessionId(1)));
        tabs.set_hidden(hide(&[1, 2, 3]));
        assert!(tabs.shown_tab(Pane::Left).is_none());
    }

    #[test]
    fn a_pane_with_nothing_shown_hands_focus_to_the_other() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open_at(Pane::Right, 0, t(9, "r"));
        tabs.focus_pane(Pane::Right);
        tabs.set_hidden(hide(&[9]));
        assert_eq!(tabs.focused(), Pane::Left);
        assert_eq!(tabs.front_tab().map(|t| t.session), Some(SessionId(4)));
        tabs.set_hidden(hide(&[1, 2, 3, 4, 9]));
        assert!(tabs.front_tab().is_none(), "nothing in front");
    }

    #[test]
    fn closing_the_other_shown_tabs_keeps_hidden_ones() {
        let mut tabs = four();
        tabs.set_hidden(hide(&[2]));
        let closed = tabs.close_shown_others(Pane::Left, 0);
        assert_eq!(ids(&closed), [3, 4]);
        assert_eq!(ids(tabs.left()), [1, 2]);
    }

    #[test]
    fn next_and_numbers_skip_hidden_tabs() {
        let mut tabs = four();
        tabs.select(Pane::Left, 0);
        tabs.set_hidden(hide(&[2, 3]));
        tabs.next();
        assert_eq!(tabs.shown_tab(Pane::Left).map(|t| t.session), Some(SessionId(4)));
        tabs.next();
        assert_eq!(tabs.shown_tab(Pane::Left).map(|t| t.session), Some(SessionId(1)));
        tabs.prev();
        assert_eq!(tabs.shown_tab(Pane::Left).map(|t| t.session), Some(SessionId(4)));
        tabs.select_number(1);
        tabs.select_number(2);
        assert_eq!(tabs.shown_tab(Pane::Left).map(|t| t.session), Some(SessionId(4)));
        tabs.select_number(3);
        assert_eq!(tabs.shown_tab(Pane::Left).map(|t| t.session), Some(SessionId(4)), "no third shown tab");
    }

    #[test]
    fn position_finds_a_tab_in_either_pane() {
        let mut tabs = four();
        tabs.open_at(Pane::Right, 0, t(9, "r"));
        assert_eq!(tabs.position(SessionId(3)), Some((Pane::Left, 2)));
        assert_eq!(tabs.position(SessionId(9)), Some((Pane::Right, 0)));
        assert_eq!(tabs.position(SessionId(42)), None);
        tabs.focus_pane(Pane::Left);
        assert_eq!(tabs.focused(), Pane::Left);
    }

    #[test]
    fn initial_state_is_empty() {
        let tabs = Tabs::default();
        assert!(tabs.left().is_empty() && tabs.right().is_empty());
        assert_eq!(tabs.active(Pane::Left), None);
        assert_eq!(tabs.active(Pane::Right), None);
        assert!(!tabs.is_split());
        assert_eq!(tabs.focused(), Pane::Left);
        assert!(tabs.active_tab().is_none());
    }

    #[test]
    fn open_appends_and_activates() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "Server 1"));
        assert_eq!(tabs.active_tab().unwrap().session, SessionId(1));
        tabs.open(t(2, "Server 2"));
        assert_eq!(tabs.left().len(), 2);
        assert_eq!(tabs.active(Pane::Left), Some(1));
        assert_eq!(tabs.active_tab().unwrap().session, SessionId(2));
    }

    #[test]
    fn open_goes_right_when_split() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "a"));
        tabs.set_split(true);
        tabs.open(t(2, "b"));
        assert_eq!(ids(tabs.right()), vec![2]);
        assert_eq!(tabs.active(Pane::Right), Some(0));
        assert_eq!(tabs.focused(), Pane::Right);
    }

    #[test]
    fn close_keeps_index_and_clamps() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "a"));
        tabs.open(t(2, "b"));
        assert_eq!(tabs.active(Pane::Left), Some(1));
        let closed = tabs.close(Pane::Left, 1).unwrap();
        assert_eq!(closed.session, SessionId(2));
        assert_eq!(tabs.active(Pane::Left), Some(0));
        assert_eq!(tabs.active_tab().unwrap().session, SessionId(1));
        tabs.close(Pane::Left, 0);
        assert_eq!(tabs.active(Pane::Left), None);
    }

    #[test]
    fn close_before_active_does_not_shift_index() {
        // Dart leaves the active index alone unless it runs off the end.
        let mut tabs = four();
        tabs.select(Pane::Left, 2);
        tabs.close(Pane::Left, 0);
        assert_eq!(ids(tabs.left()), vec![2, 3, 4]);
        assert_eq!(tabs.active(Pane::Left), Some(2));
    }

    #[test]
    fn close_out_of_range_is_none() {
        let mut tabs = four();
        assert!(tabs.close(Pane::Left, 9).is_none());
        assert!(tabs.close(Pane::Right, 0).is_none());
        assert_eq!(tabs.left().len(), 4);
    }

    #[test]
    fn closing_last_right_tab_leaves_split() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(5, "x"));
        tabs.close(Pane::Right, 0);
        assert!(!tabs.is_split());
        assert_eq!(tabs.focused(), Pane::Left);
        assert_eq!(tabs.active(Pane::Right), None);
    }

    #[test]
    fn close_others_keeps_one_active() {
        let mut tabs = four();
        let closed = tabs.close_others(Pane::Left, 2);
        assert_eq!(ids(&closed), vec![1, 2, 4]);
        assert_eq!(ids(tabs.left()), vec![3]);
        assert_eq!(tabs.active(Pane::Left), Some(0));
    }

    #[test]
    fn close_all_returns_everything_and_resets() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(5, "x"));
        let closed = tabs.close_all();
        assert_eq!(ids(&closed), vec![1, 2, 3, 4, 5]);
        assert!(!tabs.is_split());
        assert_eq!(tabs.focused(), Pane::Left);
        assert!(tabs.active_tab().is_none());
    }

    #[test]
    fn next_prev_wrap_in_effective_pane() {
        let mut tabs = four();
        tabs.next();
        assert_eq!(tabs.active(Pane::Left), Some(0));
        tabs.prev();
        assert_eq!(tabs.active(Pane::Left), Some(3));
        tabs.set_split(true);
        tabs.open(t(5, "x"));
        tabs.open(t(6, "y"));
        tabs.next();
        assert_eq!(tabs.active(Pane::Right), Some(0));
        assert_eq!(tabs.active(Pane::Left), Some(3));
    }

    #[test]
    fn select_sets_focus() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(5, "x"));
        tabs.select(Pane::Left, 1);
        assert_eq!(tabs.focused(), Pane::Left);
        assert_eq!(tabs.active(Pane::Left), Some(1));
        tabs.select(Pane::Right, 0);
        assert_eq!(tabs.focused(), Pane::Right);
        tabs.select(Pane::Left, 99);
        assert_eq!(tabs.active(Pane::Left), Some(3), "clamped");
    }

    #[test]
    fn select_number_is_nth_or_noop() {
        let mut tabs = four();
        tabs.select_number(2);
        assert_eq!(tabs.active(Pane::Left), Some(1));
        tabs.select_number(9);
        assert_eq!(tabs.active(Pane::Left), Some(1), "9 is the ninth tab, not the last");
        tabs.select_number(0);
        assert_eq!(tabs.active(Pane::Left), Some(1));
    }

    #[test]
    fn split_off_appends_right_to_left() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(5, "x"));
        tabs.open(t(6, "y"));
        tabs.set_split(false);
        assert_eq!(ids(tabs.left()), vec![1, 2, 3, 4, 5, 6]);
        assert!(tabs.right().is_empty());
        assert_eq!(tabs.focused(), Pane::Left);
        assert_eq!(tabs.active(Pane::Right), None);
        assert_eq!(tabs.active(Pane::Left), Some(3));
    }

    #[test]
    fn duplicate_title_takes_lowest_free_number() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "Debian"));
        assert_eq!(tabs.duplicate_title("Debian"), "Debian #2");
        tabs.open(t(2, "Debian #3"));
        assert_eq!(tabs.duplicate_title("Debian"), "Debian #2");
        tabs.open(t(3, "Debian #2"));
        assert_eq!(tabs.duplicate_title("Debian"), "Debian #4");
        assert_eq!(tabs.duplicate_title("Debian #2"), "Debian #4");
        assert_eq!(tabs.duplicate_title("Ubuntu"), "Ubuntu #2");
    }

    #[test]
    fn duplicate_title_ignores_similar_names() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "Debian"));
        tabs.open(t(2, "Debian Box #2"));
        tabs.open(t(3, "XDebian #2"));
        assert_eq!(tabs.duplicate_title("Debian"), "Debian #2");
    }

    #[test]
    fn duplicate_insert_index_keeps_group_in_order() {
        let at = |labels: &[&str], new: &str| duplicate_insert_index(labels, new, 99);
        assert_eq!(at(&["Debian", "Ubuntu"], "Debian #2"), 1);
        assert_eq!(at(&["Debian", "Debian #2", "Ubuntu"], "Debian #3"), 2);
        assert_eq!(at(&["Debian", "Debian #3", "Ubuntu"], "Debian #2"), 1);
        assert_eq!(at(&["Ubuntu", "Debian #3"], "Debian #2"), 99);
    }

    #[test]
    fn open_at_inserts_and_activates() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "a"));
        tabs.open(t(2, "b"));
        tabs.open_at(Pane::Left, 1, t(3, "a2"));
        assert_eq!(ids(tabs.left()), vec![1, 3, 2]);
        assert_eq!(tabs.active(Pane::Left), Some(1));
    }

    #[test]
    fn move_right_within_pane() {
        let mut tabs = four();
        tabs.move_tab(SessionId(1), Pane::Left, 3);
        assert_eq!(ids(tabs.left()), vec![2, 3, 1, 4]);
        assert_eq!(tabs.active(Pane::Left), Some(2));
    }

    #[test]
    fn move_left_within_pane() {
        let mut tabs = four();
        tabs.move_tab(SessionId(4), Pane::Left, 1);
        assert_eq!(ids(tabs.left()), vec![1, 4, 2, 3]);
        assert_eq!(tabs.active(Pane::Left), Some(1));
    }

    #[test]
    fn move_to_end_and_drop_on_self() {
        let mut tabs = four();
        tabs.move_tab(SessionId(2), Pane::Left, 4);
        assert_eq!(ids(tabs.left()), vec![1, 3, 4, 2]);
        assert_eq!(tabs.active(Pane::Left), Some(3));
        let mut tabs = four();
        tabs.move_tab(SessionId(2), Pane::Left, 2);
        assert_eq!(ids(tabs.left()), vec![1, 2, 3, 4]);
        assert_eq!(tabs.active(Pane::Left), Some(1));
    }

    #[test]
    fn move_into_other_pane() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(10, "x"));
        tabs.open(t(11, "y"));
        tabs.select(Pane::Left, 3);
        tabs.move_tab(SessionId(2), Pane::Right, 1);
        assert_eq!(ids(tabs.left()), vec![1, 3, 4]);
        assert_eq!(ids(tabs.right()), vec![10, 2, 11]);
        assert_eq!(tabs.active(Pane::Right), Some(1));
        assert_eq!(tabs.focused(), Pane::Right);
        assert_eq!(tabs.active(Pane::Left), Some(2), "left keeps d active");
    }

    #[test]
    fn emptying_right_pane_leaves_split() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(10, "x"));
        tabs.move_tab(SessionId(10), Pane::Left, 0);
        assert_eq!(ids(tabs.left()), vec![10, 1, 2, 3, 4]);
        assert!(!tabs.is_split());
        assert_eq!(tabs.focused(), Pane::Left);
        assert_eq!(tabs.active(Pane::Left), Some(0));
    }

    #[test]
    fn closing_last_tab_anywhere_leaves_split() {
        let mut tabs = Tabs::default();
        tabs.open(t(1, "a"));
        tabs.set_split(true);
        assert!(tabs.right().is_empty());
        tabs.close(Pane::Left, 0);
        assert!(!tabs.is_split());
        assert_eq!(tabs.focused(), Pane::Left);
        tabs.open(t(2, "b"));
        assert_eq!(ids(tabs.left()), vec![2]);
        assert!(tabs.right().is_empty());
    }

    #[test]
    fn move_active_right_tab_to_left_keeps_right_index() {
        let mut tabs = four();
        tabs.set_split(true);
        for i in 10..13 {
            tabs.open(t(i, "r"));
        }
        tabs.select(Pane::Right, 1);
        tabs.move_tab(SessionId(11), Pane::Left, 0);
        assert_eq!(ids(tabs.right()), vec![10, 12]);
        assert_eq!(tabs.active(Pane::Right), Some(1));
        assert_eq!(ids(tabs.left()), vec![11, 1, 2, 3, 4]);
        assert_eq!(tabs.active(Pane::Left), Some(0));
        assert!(tabs.is_split());
        assert_eq!(tabs.focused(), Pane::Left);
    }

    #[test]
    fn close_others_on_right_pane() {
        let mut tabs = four();
        tabs.set_split(true);
        for i in 10..13 {
            tabs.open(t(i, "r"));
        }
        let closed = tabs.close_others(Pane::Right, 1);
        assert_eq!(ids(&closed), vec![10, 12]);
        assert_eq!(ids(tabs.right()), vec![11]);
        assert_eq!(tabs.active(Pane::Right), Some(0));
        assert_eq!(ids(tabs.left()), vec![1, 2, 3, 4]);
    }

    #[test]
    fn active_tab_follows_focus_with_left_fallback() {
        let mut tabs = four();
        tabs.set_split(true);
        tabs.open(t(10, "r"));
        assert_eq!(tabs.active_tab().unwrap().session, SessionId(10));
        tabs.select(Pane::Left, 1);
        assert_eq!(tabs.active_tab().unwrap().session, SessionId(2));
        tabs.select(Pane::Right, 0);
        tabs.set_split(false);
        assert_eq!(tabs.active_tab().unwrap().session, SessionId(2));
    }

    #[test]
    fn move_to_right_enables_split() {
        let mut tabs = four();
        tabs.move_tab(SessionId(1), Pane::Right, 0);
        assert!(tabs.is_split());
        assert_eq!(ids(tabs.right()), vec![1]);
    }
}
