//! The Command Pane's rules: which tabs a command goes to, the history of
//! what was sent and the lines that are asked about first
//! (`broadcast_coordinator.dart`, `nexus_screen_command_pane.dart`).

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use crate::workspace::SessionId;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BroadcastTarget {
    #[default]
    All,
    Left,
    Right,
    Custom,
    /// The open tabs of the ticked session groups (design §7).
    Groups,
}

/// The tabs a choice is read against: both strips, and the tabs of the
/// ticked groups in strip order, each once (empty unless the target is
/// `Groups`).
#[derive(Clone, Copy, Debug)]
pub struct TabSets<'a> {
    pub left: &'a [SessionId],
    pub right: &'a [SessionId],
    pub grouped: &'a [SessionId],
}

/// The choice of the node picker. The three presets follow the tabs as they
/// are; a choice of one's own keeps the tabs by name; `Groups` keeps group
/// ids and follows their members.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    target: BroadcastTarget,
    custom: HashSet<SessionId>,
    groups: BTreeSet<String>,
    /// The custom set came from the sidebar (`Lainnya`): emptied, it is
    /// `None`, not `All`.
    pinned: bool,
}

impl Selection {
    pub fn target(&self) -> BroadcastTarget {
        self.target
    }

    /// The ticked group ids (empty unless the target is `Groups`).
    pub fn groups(&self) -> &BTreeSet<String> {
        &self.groups
    }

    /// The tabs picked, in the order of the strips.
    pub fn selected(&self, t: &TabSets) -> Vec<SessionId> {
        let all = t.left.iter().chain(t.right).copied();
        match self.target {
            BroadcastTarget::All => all.collect(),
            BroadcastTarget::Left => t.left.to_vec(),
            BroadcastTarget::Right => t.right.to_vec(),
            BroadcastTarget::Custom => all.filter(|id| self.custom.contains(id)).collect(),
            BroadcastTarget::Groups => t.grouped.to_vec(),
        }
    }

    /// The tabs a command goes to, connected or not. Without a split there is
    /// no right pane to mean.
    pub fn targets(&self, t: &TabSets, split: bool) -> Vec<SessionId> {
        if !split && !matches!(self.target, BroadcastTarget::Custom | BroadcastTarget::Groups) {
            return t.left.to_vec();
        }
        self.selected(t)
    }

    /// `All nodes`.
    pub fn select_all(&mut self) {
        self.target = BroadcastTarget::All;
        self.custom.clear();
        self.groups.clear();
        self.pinned = false;
    }

    /// `None`.
    pub fn clear(&mut self) {
        self.target = BroadcastTarget::Custom;
        self.custom.clear();
        self.groups.clear();
        self.pinned = false;
    }

    /// Exactly these tabs, picked in the sidebar; none is `None`, and it
    /// stays `None` when they close.
    pub fn pick_only(&mut self, ids: HashSet<SessionId>) {
        self.clear();
        self.custom = ids;
        self.pinned = true;
    }

    /// That group alone.
    pub fn pick_group(&mut self, id: &str) {
        self.clear();
        self.target = BroadcastTarget::Groups;
        self.groups.insert(id.to_string());
    }

    /// A group row of the picker: from another target it is that group
    /// alone; unticking the last group is `None`, never `All`.
    pub fn toggle_group(&mut self, id: &str) {
        if self.target != BroadcastTarget::Groups {
            return self.pick_group(id);
        }
        if !self.groups.remove(id) {
            self.groups.insert(id.to_string());
        }
        if self.groups.is_empty() {
            self.clear();
        }
    }

    /// Groups that no longer exist leave the ticks; none left is `None`.
    pub fn retain_groups(&mut self, exists: impl Fn(&str) -> bool) {
        if self.target != BroadcastTarget::Groups {
            return;
        }
        self.groups.retain(|id| exists(id));
        if self.groups.is_empty() {
            self.clear();
        }
    }

    /// A node row of the picker. A set that is all, the left or the right tabs is
    /// that preset again, so tabs opened later join it.
    pub fn toggle(&mut self, id: SessionId, t: &TabSets) {
        let mut picked: HashSet<SessionId> = self.selected(t).into_iter().collect();
        if !picked.remove(&id) {
            picked.insert(id);
        }
        let is = |ids: &mut dyn Iterator<Item = &SessionId>| {
            let ids: HashSet<SessionId> = ids.copied().collect();
            !picked.is_empty() && ids == picked
        };
        self.target = if is(&mut t.left.iter().chain(t.right)) {
            BroadcastTarget::All
        } else if is(&mut t.left.iter()) {
            BroadcastTarget::Left
        } else if is(&mut t.right.iter()) {
            BroadcastTarget::Right
        } else {
            BroadcastTarget::Custom
        };
        self.custom = if self.target == BroadcastTarget::Custom { picked } else { HashSet::new() };
        self.groups.clear();
        self.pinned = false;
    }

    /// Tabs closed: a choice with nothing left is everything again. A group
    /// target stays as it is (it never becomes `All` by itself).
    pub fn prune(&mut self, t: &TabSets) {
        if self.target == BroadcastTarget::Groups {
            return;
        }
        self.custom.retain(|id| t.left.contains(id) || t.right.contains(id));
        let emptied = match self.target {
            BroadcastTarget::Custom => self.custom.is_empty(),
            _ => self.selected(t).is_empty(),
        };
        if emptied && self.pinned {
            self.clear();
        } else if emptied && !(t.left.is_empty() && t.right.is_empty()) {
            self.select_all();
        }
    }
}

/// What was sent, kept while the app runs.
#[derive(Clone, Debug, Default)]
pub struct History {
    entries: Vec<String>,
    index: Option<usize>,
    draft: String,
}

impl History {
    /// Newest last.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    pub fn record(&mut self, command: &str) {
        if command.trim().is_empty() {
            return;
        }
        if self.entries.last().is_none_or(|last| last != command) {
            self.entries.push(command.to_string());
        }
        self.index = None;
        self.draft.clear();
    }

    pub fn up(&mut self, current: &str) -> Option<String> {
        let index = match self.index {
            None => {
                let newest = self.entries.len().checked_sub(1)?;
                self.draft = current.to_string();
                newest
            }
            Some(i) => i.saturating_sub(1),
        };
        self.index = Some(index);
        self.entries.get(index).cloned()
    }

    /// `None` when not browsing; past the newest, the draft comes back.
    pub fn down(&mut self) -> Option<String> {
        let next = self.index? + 1;
        if next < self.entries.len() {
            self.index = Some(next);
            return self.entries.get(next).cloned();
        }
        self.index = None;
        Some(self.draft.clone())
    }
}

/// `_destructivePatterns`.
static DESTRUCTIVE: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\brm\s+(-[a-zA-Z]*[rf][a-zA-Z]*)",
        r"\b(reboot|shutdown|poweroff|halt)\b",
        r"\binit\s+[06]\b",
        r"\bmkfs(\.\w+)?\b",
        r"\bdd\s+.*\bof=/dev/",
        r"\bsystemctl\s+(stop|disable|mask|poweroff|reboot)\b",
        r"\bkillall\b|\bpkill\b|\bkill\s+-9\b",
        r">\s*/dev/sd",
        r":\(\)\s*\{",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("a fixed pattern"))
    .collect()
});

/// The lines that ask for a confirmation before they are sent.
pub fn destructive_lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::trim).filter(|line| DESTRUCTIVE.iter().any(|p| p.is_match(line))).map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: &[u64]) -> Vec<SessionId> {
        n.iter().map(|&i| SessionId(i)).collect()
    }

    #[test]
    fn the_presets_follow_the_tabs() {
        let (l, r) = (ids(&[1, 2]), ids(&[3]));
        let s = Selection::default();
        assert_eq!(s.target(), BroadcastTarget::All);
        assert_eq!(s.selected(&sets(&l, &r, &[])), ids(&[1, 2, 3]));
        assert_eq!(s.targets(&sets(&l, &r, &[]), true), ids(&[1, 2, 3]));
    }

    #[test]
    fn toggling_makes_a_choice_of_ones_own_and_a_preset_is_recognised() {
        let (l, r) = (ids(&[1, 2]), ids(&[3]));
        let mut s = Selection::default();
        s.toggle(l[0], &sets(&l, &r, &[]));
        assert_eq!((s.target(), s.targets(&sets(&l, &r, &[]), true)), (BroadcastTarget::Custom, ids(&[2, 3])));
        s.toggle(r[0], &sets(&l, &r, &[]));
        assert_eq!(s.target(), BroadcastTarget::Custom);
        s.toggle(l[0], &sets(&l, &r, &[]));
        assert_eq!(s.target(), BroadcastTarget::Left);
        assert_eq!(s.targets(&sets(&ids(&[1, 2, 4]), &r, &[]), true), ids(&[1, 2, 4]), "a new left tab joins");
        s.toggle(r[0], &sets(&l, &r, &[]));
        assert_eq!(s.target(), BroadcastTarget::All);
        s.toggle(l[0], &sets(&l, &r, &[]));
        s.toggle(l[1], &sets(&l, &r, &[]));
        assert_eq!(s.target(), BroadcastTarget::Right);
        assert_eq!(s.targets(&sets(&l, &r, &[]), false), l, "no split: the left pane");
    }

    #[test]
    fn none_stays_until_tabs_close_and_an_emptied_choice_is_all_again() {
        let (l, r) = (ids(&[1, 2]), ids(&[]));
        let mut s = Selection::default();
        s.clear();
        assert!(s.targets(&sets(&l, &r, &[]), false).is_empty());
        s.prune(&sets(&ids(&[1]), &r, &[]));
        assert_eq!(s.target(), BroadcastTarget::All);
        s.toggle(l[0], &sets(&l, &r, &[]));
        s.prune(&sets(&ids(&[1]), &r, &[]));
        assert_eq!(s.target(), BroadcastTarget::All, "the only picked tab closed");
        s.toggle(l[0], &sets(&l, &r, &[]));
        s.prune(&sets(&l, &r, &[]));
        assert_eq!(s.selected(&sets(&l, &r, &[])), ids(&[2]));
    }

    fn sets<'a>(l: &'a [SessionId], r: &'a [SessionId], g: &'a [SessionId]) -> TabSets<'a> {
        TabSets { left: l, right: r, grouped: g }
    }

    #[test]
    fn a_group_target_sends_to_its_tabs_with_or_without_a_split() {
        let (l, r, g) = (ids(&[1, 2]), ids(&[3]), ids(&[2, 3]));
        let mut s = Selection::default();
        s.pick_group("grp_a");
        assert_eq!(s.target(), BroadcastTarget::Groups);
        assert_eq!(s.targets(&sets(&l, &r, &g), true), ids(&[2, 3]));
        assert_eq!(s.targets(&sets(&l, &r, &g), false), ids(&[2, 3]));
    }

    #[test]
    fn ticking_groups_adds_and_the_last_untick_is_none() {
        let mut s = Selection::default();
        s.toggle_group("a");
        s.toggle_group("b");
        assert_eq!(s.groups().iter().cloned().collect::<Vec<_>>(), ["a", "b"]);
        s.toggle_group("a");
        s.toggle_group("b");
        assert_eq!(s.target(), BroadcastTarget::Custom);
        assert!(s.selected(&sets(&ids(&[1]), &[], &[])).is_empty(), "None, not All");
    }

    #[test]
    fn a_group_target_with_no_open_tab_stays_groups() {
        let mut s = Selection::default();
        s.pick_group("a");
        s.prune(&sets(&ids(&[1]), &[], &[]));
        assert_eq!(s.target(), BroadcastTarget::Groups);
    }

    #[test]
    fn a_node_row_under_a_group_target_starts_from_its_tabs() {
        let (l, g) = (ids(&[1, 2, 3]), ids(&[2, 3]));
        let mut s = Selection::default();
        s.pick_group("a");
        s.toggle(SessionId(3), &sets(&l, &[], &g));
        assert_eq!((s.target(), s.selected(&sets(&l, &[], &[]))), (BroadcastTarget::Custom, ids(&[2])));
        assert!(s.groups().is_empty());
    }

    #[test]
    fn a_sidebar_pick_that_empties_is_none_not_all() {
        let l = ids(&[1, 2]);
        let mut s = Selection::default();
        s.pick_only(ids(&[2]).into_iter().collect());
        s.prune(&sets(&ids(&[1]), &[], &[]));
        assert_eq!(s.target(), BroadcastTarget::Custom);
        assert!(s.selected(&sets(&ids(&[1]), &[], &[])).is_empty(), "None, not All");
        s.toggle(l[0], &sets(&l, &[], &[]));
        s.toggle(l[0], &sets(&l, &[], &[]));
        s.prune(&sets(&l, &[], &[]));
        assert_eq!(s.target(), BroadcastTarget::All, "a picker choice keeps the Dart rule");
    }

    #[test]
    fn all_none_and_gone_groups_clear_the_ticks() {
        let mut s = Selection::default();
        s.toggle_group("a");
        s.toggle_group("b");
        s.retain_groups(|id| id == "b");
        assert_eq!(s.groups().len(), 1);
        s.retain_groups(|_| false);
        assert_eq!(s.target(), BroadcastTarget::Custom);
        s.pick_group("a");
        s.select_all();
        assert!(s.groups().is_empty());
    }

    #[test]
    fn history_skips_a_repeat_and_gives_the_draft_back() {
        let mut h = History::default();
        assert_eq!(h.up("x"), None);
        h.record("ls");
        h.record("ls");
        h.record("  ");
        h.record("df");
        assert_eq!(h.entries(), ["ls", "df"]);
        assert_eq!(h.down(), None);
        assert_eq!(h.up("dra").as_deref(), Some("df"));
        assert_eq!(h.up("df").as_deref(), Some("ls"));
        assert_eq!(h.up("ls").as_deref(), Some("ls"), "the oldest stays");
        assert_eq!(h.down().as_deref(), Some("df"));
        assert_eq!(h.down().as_deref(), Some("dra"));
        assert_eq!(h.down(), None);
    }

    #[test]
    fn destructive_lines_are_found() {
        for bad in [
            "rm -rf /tmp/x", "sudo rm -f a", "reboot", "shutdown -h now", "init 6", "mkfs.ext4 /dev/sdb",
            "dd if=a of=/dev/sda", "systemctl stop nginx", "killall java", "pkill x", "kill -9 1", "echo > /dev/sda", ":(){ :|:& };:",
        ] {
            assert_eq!(destructive_lines(bad), [bad], "{bad}");
        }
        for fine in ["rm file", "ls -rf", "systemctl status nginx", "kill 1", "initdb 0", "echo > /dev/null"] {
            assert!(destructive_lines(fine).is_empty(), "{fine}");
        }
        assert_eq!(destructive_lines("ls\r\n  reboot  \r\n\r\npwd"), ["reboot"]);
    }
}
