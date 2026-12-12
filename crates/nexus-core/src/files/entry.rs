//! What a pane of the File Explorer lists: entries, the texts of their
//! columns, and the order they are shown in
//! (`lib/models/file_explorer_models.dart`, `ExplorerPaneController.sortItems`).

use std::cmp::Ordering;

use chrono::{Datelike, Local, TimeZone, Timelike};

/// One row of a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    /// The full path, in the separators of the side it is on.
    pub path: String,
    pub is_dir: bool,
    /// 0 for folders and when unknown.
    pub size: u64,
    /// Seconds since the epoch.
    pub modified: Option<i64>,
    /// A date that came as text: the three columns of `ls -la`, or
    /// `Unknown` for a local entry that could not be read.
    pub modified_text: Option<String>,
}

/// The Modified column of `..` and of a folder without a time (U+2013).
const NO_TIME: &str = "\u{2013}";

impl FileEntry {
    /// `FileExplorerItem.parentDir`: the `..` row leading to `parent`.
    pub fn parent(parent: impl Into<String>) -> FileEntry {
        FileEntry { name: "..".into(), path: parent.into(), is_dir: true, size: 0, modified: None, modified_text: None }
    }

    /// `isParentDir`.
    pub fn is_parent(&self) -> bool {
        self.is_dir && self.name == ".."
    }

    /// The Size column: `[DIR]` for folders and `..`.
    pub fn size_text(&self) -> String {
        if self.is_dir { "[DIR]".to_string() } else { format_size(self.size) }
    }

    /// The Modified column, in this computer's time zone.
    pub fn modified_shown(&self) -> String {
        self.modified_shown_in(&Local)
    }

    /// The Modified column in `zone`.
    pub fn modified_shown_in<Z: TimeZone>(&self, zone: &Z) -> String {
        if self.is_parent() {
            return NO_TIME.to_string();
        }
        match (self.modified, &self.modified_text) {
            (Some(secs), _) => format_modified_in(secs, zone),
            (None, _) if self.is_dir => NO_TIME.to_string(),
            (None, Some(text)) => text.clone(),
            (None, None) => "-".to_string(),
        }
    }
}

/// `formatSize`: steps of 1024 with one decimal; nothing above GB.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{} KB", one_decimal(b / KB))
    } else if b < KB * KB * KB {
        format!("{} MB", one_decimal(b / (KB * KB)))
    } else {
        format!("{} GB", one_decimal(b / (KB * KB * KB)))
    }
}

/// Dart's `toStringAsFixed(1)`: a half goes away from zero (1.25 is
/// `1.3`), where `{:.1}` sends it to the even digit.
fn one_decimal(value: f64) -> String {
    format!("{:.1}", (value * 10.0).round() / 10.0)
}

/// `formatDateTime` in `zone`: `Oct  5 09:03`. The day is padded with a
/// space, the clock has 24 hours, there is no year.
pub fn format_modified_in<Z: TimeZone>(secs: i64, zone: &Z) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match zone.timestamp_opt(secs, 0).single() {
        Some(t) => format!("{} {:>2} {:02}:{:02}", MONTHS[t.month0() as usize], t.day(), t.hour(), t.minute()),
        None => "-".to_string(),
    }
}

/// `FileExplorerSortKey`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
}

impl SortKey {
    pub const ALL: [SortKey; 3] = [SortKey::Name, SortKey::Size, SortKey::Modified];

    /// The header of the column.
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Size => "Size",
            SortKey::Modified => "Modified",
        }
    }

    /// The value of `file_explorer_sort_key`.
    pub fn name(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Modified => "modified",
        }
    }
}

/// Dart's `a.toLowerCase().compareTo(b.toLowerCase())`: lower case, then
/// UTF-16 code units. No collation and no number order.
fn name_key(name: &str) -> Vec<u16> {
    name.to_lowercase().encode_utf16().collect()
}

/// `sortItems`: `..` first, folders before files, then by `key` with the
/// name deciding ties. `descending` turns the order inside the two groups
/// (ties too) and nothing else.
pub fn sort_entries(entries: &mut Vec<FileEntry>, key: SortKey, descending: bool) {
    let mut keyed: Vec<(Vec<u16>, FileEntry)> = entries.drain(..).map(|e| (name_key(&e.name), e)).collect();
    keyed.sort_by(|(an, a), (bn, b)| {
        match (a.is_parent(), b.is_parent()) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        match (a.is_dir, b.is_dir) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let by_key = match key {
            SortKey::Name => Ordering::Equal,
            // Folders have no size to go by.
            SortKey::Size if a.is_dir => Ordering::Equal,
            SortKey::Size => a.size.cmp(&b.size),
            // A missing time is before any time.
            SortKey::Modified => a.modified.cmp(&b.modified),
        };
        let order = by_key.then_with(|| an.cmp(bn));
        if descending { order.reverse() } else { order }
    });
    entries.extend(keyed.into_iter().map(|(_, e)| e));
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;

    fn file(name: &str, size: u64, modified: Option<i64>) -> FileEntry {
        FileEntry { name: name.into(), path: format!("/d/{name}"), is_dir: false, size, modified, modified_text: None }
    }

    fn dir(name: &str, modified: Option<i64>) -> FileEntry {
        FileEntry { name: name.into(), path: format!("/d/{name}"), is_dir: true, size: 0, modified, modified_text: None }
    }

    // The fixture of Dart's `sortItems` tests
    // (test/controllers/explorer_pane_controller_test.dart).
    fn fixture() -> Vec<FileEntry> {
        vec![
            file("b.txt", 10, Some(300)),
            FileEntry::parent("/"),
            dir("src", Some(50)),
            file("A.txt", 30, Some(100)),
            dir("lib", Some(200)),
            file("c.txt", 10, Some(200)),
        ]
    }

    fn sorted(key: SortKey, descending: bool) -> Vec<String> {
        let mut entries = fixture();
        sort_entries(&mut entries, key, descending);
        entries.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn the_six_orders_are_darts() {
        assert_eq!(sorted(SortKey::Name, false), ["..", "lib", "src", "A.txt", "b.txt", "c.txt"]);
        assert_eq!(sorted(SortKey::Name, true), ["..", "src", "lib", "c.txt", "b.txt", "A.txt"]);
        assert_eq!(sorted(SortKey::Size, false), ["..", "lib", "src", "b.txt", "c.txt", "A.txt"]);
        assert_eq!(sorted(SortKey::Size, true), ["..", "src", "lib", "A.txt", "c.txt", "b.txt"]);
        assert_eq!(sorted(SortKey::Modified, false), ["..", "src", "lib", "A.txt", "c.txt", "b.txt"]);
        assert_eq!(sorted(SortKey::Modified, true), ["..", "lib", "src", "b.txt", "c.txt", "A.txt"]);
    }

    #[test]
    fn a_missing_time_is_before_any_time_and_names_go_by_lower_case_units() {
        let mut entries = vec![file("b", 0, Some(1)), file("a", 0, None), file("c", 0, None)];
        sort_entries(&mut entries, SortKey::Modified, false);
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a", "c", "b"]);
        // No number order, and upper case sorts with lower case.
        let mut entries = vec![file("file10", 0, None), file("File2", 0, None), file("_x", 0, None), file("Z", 0, None)];
        sort_entries(&mut entries, SortKey::Name, false);
        assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["_x", "file10", "File2", "Z"]);
    }

    #[test]
    fn sizes_step_by_1024_with_one_decimal_and_stop_at_gb() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        // A half goes up, as in Dart: 1.25, 2.25, 1.75.
        assert_eq!(format_size(1280), "1.3 KB");
        assert_eq!(format_size(2304), "2.3 KB");
        assert_eq!(format_size(1792), "1.8 KB");
        assert_eq!(format_size(4300), "4.2 KB");
        assert_eq!(format_size(1280 * 1024), "1.3 MB");
        assert_eq!(format_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(format_size(1500 * 1024 * 1024 * 1024), "1500.0 GB");
    }

    #[test]
    fn a_time_is_month_day_padded_with_a_space_and_a_24_hour_clock() {
        let utc = FixedOffset::east_opt(0).unwrap();
        // 2025-10-05 09:03:59 UTC and 2025-12-12 14:30:00 UTC.
        assert_eq!(format_modified_in(1_759_655_039, &utc), "Oct  5 09:03");
        assert_eq!(format_modified_in(1_765_549_800, &utc), "Dec 12 14:30");
        // The zone of the reader, not of the file.
        let jakarta = FixedOffset::east_opt(7 * 3600).unwrap();
        assert_eq!(format_modified_in(1_765_549_800, &jakarta), "Dec 12 21:30");
    }

    #[test]
    fn the_two_columns_of_each_kind_of_row() {
        let utc = FixedOffset::east_opt(0).unwrap();
        let shown = |e: &FileEntry| (e.size_text(), e.modified_shown_in(&utc));
        assert_eq!(shown(&FileEntry::parent("/")), ("[DIR]".to_string(), "\u{2013}".to_string()));
        assert_eq!(shown(&dir("lib", Some(1_765_549_800))), ("[DIR]".to_string(), "Dec 12 14:30".to_string()));
        assert_eq!(shown(&dir("lib", None)), ("[DIR]".to_string(), "\u{2013}".to_string()));
        assert_eq!(shown(&file("a", 4300, Some(1_765_549_800))), ("4.2 KB".to_string(), "Dec 12 14:30".to_string()));
        assert_eq!(shown(&file("a", 0, None)), ("0 B".to_string(), "-".to_string()));
        let ls = FileEntry { modified_text: Some("Oct 21 00:04".into()), ..file("a", 1, None) };
        assert_eq!(shown(&ls).1, "Oct 21 00:04");
        let unread = FileEntry { modified_text: Some("Unknown".into()), ..file("a", 0, None) };
        assert_eq!(shown(&unread).1, "Unknown");
        // A folder from `ls` has no time either.
        let ls_dir = FileEntry { modified_text: Some("Oct 21 00:04".into()), ..dir("d", None) };
        assert_eq!(shown(&ls_dir).1, "\u{2013}");
    }
}
