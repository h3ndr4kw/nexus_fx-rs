//! The Command Pane's rules: which tabs a command goes to, the history of
//! what was sent and the lines that are asked about first
//! (`broadcast_coordinator.dart`, `nexus_screen_command_pane.dart`).

use std::collections::HashSet;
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
}

/// The choice of the node picker. The three presets follow the tabs as they
/// are; only a choice of one's own keeps the tabs by name.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    target: BroadcastTarget,
    custom: HashSet<SessionId>,
}

impl Selection {
    pub fn target(&self) -> BroadcastTarget {
        self.target
    }

    /// The tabs picked, in the order of the strips.
    pub fn selected(&self, left: &[SessionId], right: &[SessionId]) -> Vec<SessionId> {
        let all = left.iter().chain(right).copied();
        match self.target {
            BroadcastTarget::All => all.collect(),
            BroadcastTarget::Left => left.to_vec(),
            BroadcastTarget::Right => right.to_vec(),
            BroadcastTarget::Custom => all.filter(|id| self.custom.contains(id)).collect(),
        }
    }

    /// The tabs a command goes to, connected or not. Without a split there is
    /// no right pane to mean.
    pub fn targets(&self, left: &[SessionId], right: &[SessionId], split: bool) -> Vec<SessionId> {
        if !split && self.target != BroadcastTarget::Custom {
            return left.to_vec();
        }
        self.selected(left, right)
    }

    /// `All nodes`.
    pub fn select_all(&mut self) {
        self.target = BroadcastTarget::All;
        self.custom.clear();
    }

    /// `None`.
    pub fn clear(&mut self) {
        self.target = BroadcastTarget::Custom;
        self.custom.clear();
    }

    /// A row of the picker. A set that is all, the left or the right tabs is
    /// that preset again, so tabs opened later join it.
    pub fn toggle(&mut self, id: SessionId, left: &[SessionId], right: &[SessionId]) {
        let mut picked: HashSet<SessionId> = self.selected(left, right).into_iter().collect();
        if !picked.remove(&id) {
            picked.insert(id);
        }
        let is = |ids: &mut dyn Iterator<Item = &SessionId>| {
            let ids: HashSet<SessionId> = ids.copied().collect();
            !picked.is_empty() && ids == picked
        };
        self.target = if is(&mut left.iter().chain(right)) {
            BroadcastTarget::All
        } else if is(&mut left.iter()) {
            BroadcastTarget::Left
        } else if is(&mut right.iter()) {
            BroadcastTarget::Right
        } else {
            BroadcastTarget::Custom
        };
        self.custom = if self.target == BroadcastTarget::Custom { picked } else { HashSet::new() };
    }

    /// Tabs closed: a choice with nothing left is everything again.
    pub fn prune(&mut self, left: &[SessionId], right: &[SessionId]) {
        self.custom.retain(|id| left.contains(id) || right.contains(id));
        let emptied = match self.target {
            BroadcastTarget::Custom => self.custom.is_empty(),
            _ => self.selected(left, right).is_empty(),
        };
        if emptied && !(left.is_empty() && right.is_empty()) {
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
        assert_eq!(s.selected(&l, &r), ids(&[1, 2, 3]));
        assert_eq!(s.targets(&l, &r, true), ids(&[1, 2, 3]));
    }

    #[test]
    fn toggling_makes_a_choice_of_ones_own_and_a_preset_is_recognised() {
        let (l, r) = (ids(&[1, 2]), ids(&[3]));
        let mut s = Selection::default();
        s.toggle(l[0], &l, &r);
        assert_eq!((s.target(), s.targets(&l, &r, true)), (BroadcastTarget::Custom, ids(&[2, 3])));
        s.toggle(r[0], &l, &r);
        assert_eq!(s.target(), BroadcastTarget::Custom);
        s.toggle(l[0], &l, &r);
        assert_eq!(s.target(), BroadcastTarget::Left);
        assert_eq!(s.targets(&ids(&[1, 2, 4]), &r, true), ids(&[1, 2, 4]), "a new left tab joins");
        s.toggle(r[0], &l, &r);
        assert_eq!(s.target(), BroadcastTarget::All);
        s.toggle(l[0], &l, &r);
        s.toggle(l[1], &l, &r);
        assert_eq!(s.target(), BroadcastTarget::Right);
        assert_eq!(s.targets(&l, &r, false), l, "no split: the left pane");
    }

    #[test]
    fn none_stays_until_tabs_close_and_an_emptied_choice_is_all_again() {
        let (l, r) = (ids(&[1, 2]), ids(&[]));
        let mut s = Selection::default();
        s.clear();
        assert!(s.targets(&l, &r, false).is_empty());
        s.prune(&ids(&[1]), &r);
        assert_eq!(s.target(), BroadcastTarget::All);
        s.toggle(l[0], &l, &r);
        s.prune(&ids(&[1]), &r);
        assert_eq!(s.target(), BroadcastTarget::All, "the only picked tab closed");
        s.toggle(l[0], &l, &r);
        s.prune(&l, &r);
        assert_eq!(s.selected(&l, &r), ids(&[2]));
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
