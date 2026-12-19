//! Find in a terminal (`lib/services/terminal_search.dart`): what is searched
//! for, a logical line with the cell of each of its bytes, and the matches.

use regex::{Regex, RegexBuilder};

/// A search stops at this many matches.
pub const MAX_MATCHES: usize = 5000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub case_sensitive: bool,
    pub regex: bool,
}

/// One hit in cells. `end_col` is exclusive and belongs to `end_row`; a hit
/// can span soft-wrapped rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub start_row: usize,
    pub start_col: u16,
    pub end_row: usize,
    pub end_col: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Top to bottom; rows count from the top of the scrollback.
    pub matches: Vec<Match>,
    pub truncated: bool,
    /// The regular expression does not compile.
    pub invalid: bool,
}

/// A row and the rows that wrap from it, as one text.
#[derive(Default)]
pub struct Line {
    text: String,
    /// The bytes of `text` that start a cell: offset, row, column, width.
    cells: Vec<(usize, usize, u16, u16)>,
}

impl Line {
    pub fn clear(&mut self) {
        self.text.clear();
        self.cells.clear();
    }

    /// The next cell: its characters (none for a blank cell).
    pub fn push(&mut self, chars: &[char], row: usize, col: u16, width: u16) {
        self.cells.push((self.text.len(), row, col, width));
        if chars.is_empty() {
            self.text.push(' ');
        } else {
            self.text.extend(chars);
        }
    }

    /// Drops the blank cells at the end, where no text was written.
    pub fn trim_end(&mut self) {
        while self.text.ends_with(' ') && self.cells.last().is_some_and(|c| c.0 == self.text.len() - 1) {
            self.text.pop();
            self.cells.pop();
        }
    }

    /// The cell that holds the byte at `at`.
    fn cell(&self, at: usize) -> (usize, u16, u16) {
        let i = self.cells.partition_point(|c| c.0 <= at).saturating_sub(1);
        let (_, row, col, width) = self.cells[i];
        (row, col, width)
    }
}

pub struct Pattern(Regex);

/// The regular expression does not compile.
#[derive(Debug)]
pub struct InvalidPattern;

impl Pattern {
    /// `None` for an empty query; `Err` for a regular expression that does not
    /// compile.
    pub fn new(query: &SearchQuery) -> Result<Option<Pattern>, InvalidPattern> {
        if query.text.is_empty() {
            return Ok(None);
        }
        let source = if query.regex { query.text.clone() } else { regex::escape(&query.text) };
        RegexBuilder::new(&source).case_insensitive(!query.case_sensitive).build().map(|r| Some(Pattern(r))).map_err(|_| InvalidPattern)
    }

    /// Adds the matches of `line`; `false` once `out` is full.
    pub fn find_in(&self, line: &Line, out: &mut Vec<Match>) -> bool {
        for m in self.0.find_iter(&line.text) {
            // `a*` matches runs of nothing.
            if m.is_empty() {
                continue;
            }
            if out.len() >= MAX_MATCHES {
                return false;
            }
            let (start_row, start_col, _) = line.cell(m.start());
            let (end_row, end_col, width) = line.cell(m.end() - 1);
            out.push(Match { start_row, start_col, end_row, end_col: end_col + width });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(cells: &[(&str, u16)]) -> Line {
        let mut line = Line::default();
        let mut col = 0;
        for (text, width) in cells {
            line.push(&text.chars().collect::<Vec<_>>(), 0, col, *width);
            col += width;
        }
        line
    }

    fn plain(text: &str) -> Line {
        let mut l = Line::default();
        for (i, c) in text.chars().enumerate() {
            l.push(&[c], 0, i as u16, 1);
        }
        l
    }

    fn cols(query: &str, case_sensitive: bool, regex: bool, line: &Line) -> Vec<(u16, u16)> {
        let pattern = Pattern::new(&SearchQuery { text: query.into(), case_sensitive, regex }).unwrap().unwrap();
        let mut out = Vec::new();
        pattern.find_in(line, &mut out);
        out.iter().map(|m| (m.start_col, m.end_col)).collect()
    }

    #[test]
    fn text_is_taken_literally_and_regex_on_request() {
        let l = plain("a.c abc ABC");
        assert_eq!(cols("a.c", false, false, &l), [(0, 3)]);
        assert_eq!(cols("a.c", false, true, &l), [(0, 3), (4, 7), (8, 11)]);
        assert_eq!(cols("abc", true, false, &l), [(4, 7)]);
    }

    #[test]
    fn matches_of_nothing_are_skipped_and_a_bad_regex_is_told() {
        assert_eq!(cols("z*", false, true, &plain("abc")), []);
        let bad = SearchQuery { text: "(".into(), regex: true, ..SearchQuery::default() };
        assert!(Pattern::new(&bad).is_err());
        assert!(Pattern::new(&SearchQuery::default()).unwrap().is_none());
    }

    #[test]
    fn a_wide_character_takes_two_cells_and_a_blank_one() {
        let l = line(&[("漢", 2), ("", 1), ("x", 1)]);
        assert_eq!(cols("漢", false, false, &l), [(0, 2)]);
        assert_eq!(cols(" x", false, false, &l), [(2, 4)]);
    }

    #[test]
    fn blank_cells_at_the_end_are_not_text() {
        let mut l = line(&[("a", 1), ("", 1), ("", 1)]);
        l.trim_end();
        assert_eq!(cols(r"a\s*", false, true, &l), [(0, 1)]);
    }

    #[test]
    fn the_search_stops_at_the_limit() {
        let pattern = Pattern::new(&SearchQuery { text: "a".into(), ..SearchQuery::default() }).unwrap().unwrap();
        let mut out = Vec::new();
        assert!(!pattern.find_in(&plain(&"a".repeat(MAX_MATCHES + 1)), &mut out));
        assert_eq!(out.len(), MAX_MATCHES);
    }
}
