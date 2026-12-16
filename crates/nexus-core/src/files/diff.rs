//! Side-by-side text diff in the style of VS Code's diff editor: a line diff
//! (linear-space Myers), replaced lines paired up row by row, and a character
//! diff inside each paired line. A port of Dart's `text_diff.dart`
//! (commit eec7d17). Columns are counted in characters.

use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Unchanged,
    Removed,
    Added,
    Modified,
}

/// A changed span inside a modified line, in characters of `DiffLine::text`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// One side of a row. A row with no line on a side shows a filler there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub line_number: usize,
    pub text: String,
    pub changes: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
}

/// A run of changed rows, `start_row` inclusive to `end_row` exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub start_row: usize,
    pub end_row: usize,
}

#[derive(Clone, Debug)]
pub struct TextDiff {
    pub rows: Vec<DiffRow>,
    pub hunks: Vec<Hunk>,
    pub added_lines: usize,
    pub removed_lines: usize,
    /// The raw texts are byte for byte equal. When `identical()` is true but
    /// this is false, the files differ only in whitespace or line endings.
    pub text_equal: bool,
    /// The line diff gave up after the time limit and fell back to a coarse
    /// result.
    pub timed_out: bool,
    /// "CRLF", "LF", "CR", or none for text without a line break.
    pub left_eol: Option<&'static str>,
    pub right_eol: Option<&'static str>,
}

impl TextDiff {
    pub fn identical(&self) -> bool {
        self.hunks.is_empty()
    }
}

/// True when `bytes` looks like binary data (a NUL in the first 8 KB), the
/// same test git and VS Code use.
pub fn looks_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8000)].contains(&0)
}

/// Lines longer than this get a whole-line highlight instead of a char diff.
const MAX_CHAR_DIFF_LENGTH: usize = 2000;

pub fn compute_text_diff(left: &str, right: &str, ignore_trim_whitespace: bool, tab_size: usize, timeout_ms: u64) -> TextDiff {
    let left_lines = split_lines(left, tab_size);
    let right_lines = split_lines(right, tab_size);

    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut id_of = |line: &str| -> u32 {
        let key = if ignore_trim_whitespace { line.trim() } else { line };
        if let Some(id) = ids.get(key) {
            return *id;
        }
        let id = ids.len() as u32;
        ids.insert(key.to_string(), id);
        id
    };
    let a: Vec<u32> = left_lines.iter().map(|l| id_of(l)).collect();
    let b: Vec<u32> = right_lines.iter().map(|l| id_of(l)).collect();

    let mut ctx = Ctx::new(timeout_ms);
    let mut ops = Vec::new();
    diff_range(&a, 0, a.len(), &b, 0, b.len(), &mut ctx, &mut ops);

    let mut rows = Vec::new();
    let mut hunks = Vec::new();
    let (mut added, mut removed) = (0, 0);
    let (mut i, mut j, mut k) = (0, 0, 0);
    while k < ops.len() {
        let op = ops[k];
        if op.kind == OpKind::Equal {
            for _ in 0..op.count {
                rows.push(DiffRow {
                    kind: RowKind::Unchanged,
                    left: Some(DiffLine { line_number: i + 1, text: left_lines[i].clone(), changes: Vec::new() }),
                    right: Some(DiffLine { line_number: j + 1, text: right_lines[j].clone(), changes: Vec::new() }),
                });
                i += 1;
                j += 1;
            }
            k += 1;
            continue;
        }

        // Everything up to the next equal run is one change block.
        let (mut dels, mut ins) = (0, 0);
        while k < ops.len() && ops[k].kind != OpKind::Equal {
            if ops[k].kind == OpKind::Delete {
                dels += ops[k].count;
            } else {
                ins += ops[k].count;
            }
            k += 1;
        }
        let start = rows.len();
        let paired = dels.min(ins);
        for n in 0..paired {
            let (lt, rt) = (&left_lines[i + n], &right_lines[j + n]);
            // The line diff has its limit; the character diffs share one more.
            let spent = ctx.start.elapsed().as_millis() as u64 > timeout_ms.saturating_mul(2);
            if spent {
                ctx.timed_out = true;
            }
            let (lc, rc) = if spent { whole_line(lt, rt) } else { char_changes(lt, rt) };
            rows.push(DiffRow {
                kind: RowKind::Modified,
                left: Some(DiffLine { line_number: i + n + 1, text: lt.clone(), changes: lc }),
                right: Some(DiffLine { line_number: j + n + 1, text: rt.clone(), changes: rc }),
            });
        }
        for n in paired..dels {
            rows.push(DiffRow {
                kind: RowKind::Removed,
                left: Some(DiffLine { line_number: i + n + 1, text: left_lines[i + n].clone(), changes: Vec::new() }),
                right: None,
            });
        }
        for n in paired..ins {
            rows.push(DiffRow {
                kind: RowKind::Added,
                left: None,
                right: Some(DiffLine { line_number: j + n + 1, text: right_lines[j + n].clone(), changes: Vec::new() }),
            });
        }
        i += dels;
        j += ins;
        removed += dels;
        added += ins;
        hunks.push(Hunk { start_row: start, end_row: rows.len() });
    }

    TextDiff {
        rows,
        hunks,
        added_lines: added,
        removed_lines: removed,
        text_equal: left == right,
        timed_out: ctx.timed_out,
        left_eol: detect_eol(left),
        right_eol: detect_eol(right),
    }
}

fn detect_eol(text: &str) -> Option<&'static str> {
    let bytes = text.as_bytes();
    let idx = bytes.iter().position(|&c| c == b'\r' || c == b'\n')?;
    if bytes[idx] == b'\n' {
        return Some("LF");
    }
    Some(if bytes.get(idx + 1) == Some(&b'\n') { "CRLF" } else { "CR" })
}

fn split_lines(text: &str, tab_size: usize) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            '\n' => lines.push(std::mem::take(&mut current)),
            other => current.push(other),
        }
    }
    lines.push(current);
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    if tab_size == 0 {
        return lines;
    }
    lines.into_iter().map(|l| if l.contains('\t') { expand_tabs(&l, tab_size) } else { l }).collect()
}

fn expand_tabs(line: &str, tab_size: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for c in line.chars() {
        if c == '\t' {
            let pad = tab_size - (col % tab_size);
            out.extend(std::iter::repeat_n(' ', pad));
            col += pad;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

fn whole_line(left: &str, right: &str) -> (Vec<Span>, Vec<Span>) {
    (vec![Span { start: 0, end: left.chars().count() }], vec![Span { start: 0, end: right.chars().count() }])
}

/// Changed character spans of a paired line on each side.
fn char_changes(left: &str, right: &str) -> (Vec<Span>, Vec<Span>) {
    let l: Vec<u32> = left.chars().map(|c| c as u32).collect();
    let r: Vec<u32> = right.chars().map(|c| c as u32).collect();
    if l.len() > MAX_CHAR_DIFF_LENGTH || r.len() > MAX_CHAR_DIFF_LENGTH {
        return (vec![Span { start: 0, end: l.len() }], vec![Span { start: 0, end: r.len() }]);
    }
    let mut ops = Vec::new();
    diff_range(&l, 0, l.len(), &r, 0, r.len(), &mut Ctx::new(50), &mut ops);

    // Short equal islands between two changes make a confetti of highlights;
    // fold them into the surrounding change, the way VS Code smooths it.
    let (mut ls, mut rs) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    for (k, op) in ops.iter().enumerate() {
        match op.kind {
            OpKind::Equal => {
                let sandwiched = k > 0 && k + 1 < ops.len() && op.count <= 2;
                if sandwiched {
                    add_span(&mut ls, i, i + op.count);
                    add_span(&mut rs, j, j + op.count);
                }
                i += op.count;
                j += op.count;
            }
            OpKind::Delete => {
                add_span(&mut ls, i, i + op.count);
                i += op.count;
            }
            OpKind::Insert => {
                add_span(&mut rs, j, j + op.count);
                j += op.count;
            }
        }
    }
    (ls, rs)
}

fn add_span(spans: &mut Vec<Span>, start: usize, end: usize) {
    if let Some(last) = spans.last_mut()
        && last.end >= start
    {
        last.end = last.end.max(end);
        return;
    }
    spans.push(Span { start, end });
}

// Myers diff over id sequences

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OpKind {
    Equal,
    Delete,
    Insert,
}

#[derive(Clone, Copy, Debug)]
struct Op {
    kind: OpKind,
    count: usize,
}

struct Ctx {
    timeout_ms: u64,
    start: Instant,
    timed_out: bool,
}

impl Ctx {
    fn new(timeout_ms: u64) -> Ctx {
        Ctx { timeout_ms, start: Instant::now(), timed_out: false }
    }

    fn expired(&mut self) -> bool {
        if !self.timed_out && self.start.elapsed().as_millis() as u64 > self.timeout_ms {
            self.timed_out = true;
        }
        self.timed_out
    }
}

fn emit(out: &mut Vec<Op>, kind: OpKind, count: usize) {
    if count == 0 {
        return;
    }
    match out.last_mut() {
        Some(last) if last.kind == kind => last.count += count,
        _ => out.push(Op { kind, count }),
    }
}

#[allow(clippy::too_many_arguments)]
fn diff_range(a: &[u32], mut a_lo: usize, mut a_hi: usize, b: &[u32], mut b_lo: usize, mut b_hi: usize, ctx: &mut Ctx, out: &mut Vec<Op>) {
    let mut prefix = 0;
    while a_lo + prefix < a_hi && b_lo + prefix < b_hi && a[a_lo + prefix] == b[b_lo + prefix] {
        prefix += 1;
    }
    emit(out, OpKind::Equal, prefix);
    a_lo += prefix;
    b_lo += prefix;

    let mut suffix = 0;
    while a_hi - suffix > a_lo && b_hi - suffix > b_lo && a[a_hi - 1 - suffix] == b[b_hi - 1 - suffix] {
        suffix += 1;
    }
    a_hi -= suffix;
    b_hi -= suffix;

    let (n, m) = (a_hi - a_lo, b_hi - b_lo);
    if n == 0 {
        emit(out, OpKind::Insert, m);
    } else if m == 0 {
        emit(out, OpKind::Delete, n);
    } else {
        match bisect(a, a_lo, n, b, b_lo, m, ctx) {
            Some((x, y)) if !(x == 0 && y == 0) && !(x == n && y == m) => {
                diff_range(a, a_lo, a_lo + x, b, b_lo, b_lo + y, ctx, out);
                diff_range(a, a_lo + x, a_hi, b, b_lo + y, b_hi, ctx, out);
            }
            _ => {
                emit(out, OpKind::Delete, n);
                emit(out, OpKind::Insert, m);
            }
        }
    }
    emit(out, OpKind::Equal, suffix);
}

/// Middle snake of the edit graph, searched from both ends at once (Myers
/// 1986, as in diff-match-patch). Returns the split point, or none when the
/// inputs share nothing or `ctx` ran out of time.
fn bisect(a: &[u32], a_off: usize, n: usize, b: &[u32], b_off: usize, m: usize, ctx: &mut Ctx) -> Option<(usize, usize)> {
    let (n, m) = (n as i64, m as i64);
    let max_d = (n + m + 1) / 2;
    let v_offset = max_d;
    let v_length = (2 * max_d + 2) as usize;
    let mut v1 = vec![-1i64; v_length];
    let mut v2 = vec![-1i64; v_length];
    v1[(v_offset + 1) as usize] = 0;
    v2[(v_offset + 1) as usize] = 0;
    let delta = n - m;
    let front = delta % 2 != 0;
    let (mut k1start, mut k1end, mut k2start, mut k2end) = (0i64, 0i64, 0i64, 0i64);
    let at = |off: usize, x: i64| a[off + x as usize];
    let bt = |off: usize, y: i64| b[off + y as usize];

    for d in 0..max_d {
        if ctx.expired() {
            return None;
        }

        let mut k1 = -d + k1start;
        while k1 <= d - k1end {
            let k1o = v_offset + k1;
            let mut x1 = if k1 == -d || (k1 != d && v1[(k1o - 1) as usize] < v1[(k1o + 1) as usize]) {
                v1[(k1o + 1) as usize]
            } else {
                v1[(k1o - 1) as usize] + 1
            };
            let mut y1 = x1 - k1;
            while x1 < n && y1 < m && at(a_off, x1) == bt(b_off, y1) {
                x1 += 1;
                y1 += 1;
            }
            v1[k1o as usize] = x1;
            if x1 > n {
                k1end += 2;
            } else if y1 > m {
                k1start += 2;
            } else if front {
                let k2o = v_offset + delta - k1;
                if k2o >= 0 && (k2o as usize) < v_length && v2[k2o as usize] != -1 && x1 >= n - v2[k2o as usize] {
                    return Some((x1 as usize, y1 as usize));
                }
            }
            k1 += 2;
        }

        let mut k2 = -d + k2start;
        while k2 <= d - k2end {
            let k2o = v_offset + k2;
            let mut x2 = if k2 == -d || (k2 != d && v2[(k2o - 1) as usize] < v2[(k2o + 1) as usize]) {
                v2[(k2o + 1) as usize]
            } else {
                v2[(k2o - 1) as usize] + 1
            };
            let mut y2 = x2 - k2;
            while x2 < n && y2 < m && at(a_off, n - x2 - 1) == bt(b_off, m - y2 - 1) {
                x2 += 1;
                y2 += 1;
            }
            v2[k2o as usize] = x2;
            if x2 > n {
                k2end += 2;
            } else if y2 > m {
                k2start += 2;
            } else if !front {
                let k1o = v_offset + delta - k2;
                if k1o >= 0 && (k1o as usize) < v_length && v1[k1o as usize] != -1 {
                    let x1 = v1[k1o as usize];
                    let y1 = v_offset + x1 - k1o;
                    if x1 >= n - x2 {
                        return Some((x1 as usize, y1 as usize));
                    }
                }
            }
            k2 += 2;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(left: &str, right: &str) -> TextDiff {
        compute_text_diff(left, right, true, 4, 5000)
    }

    fn kinds(d: &TextDiff) -> Vec<RowKind> {
        d.rows.iter().map(|r| r.kind).collect()
    }

    /// Every line of each side is in exactly one row, in order.
    fn covers(d: &TextDiff, left: usize, right: usize) {
        let l: Vec<usize> = d.rows.iter().filter_map(|r| r.left.as_ref().map(|x| x.line_number)).collect();
        let r: Vec<usize> = d.rows.iter().filter_map(|r| r.right.as_ref().map(|x| x.line_number)).collect();
        assert_eq!(l, (1..=left).collect::<Vec<_>>());
        assert_eq!(r, (1..=right).collect::<Vec<_>>());
    }

    #[test]
    fn equal_texts_have_no_hunks() {
        let d = diff("a\nb\n", "a\nb\n");
        assert!(d.identical() && d.text_equal && !d.timed_out);
        assert_eq!(kinds(&d), [RowKind::Unchanged, RowKind::Unchanged]);
    }

    #[test]
    fn a_changed_line_is_paired_with_the_characters_that_differ() {
        let d = diff("one\ntwo\nthree\n", "one\ntwx\nthree\n");
        assert_eq!(kinds(&d), [RowKind::Unchanged, RowKind::Modified, RowKind::Unchanged]);
        assert_eq!(d.hunks, [Hunk { start_row: 1, end_row: 2 }]);
        let row = &d.rows[1];
        assert_eq!(row.left.as_ref().unwrap().changes, [Span { start: 2, end: 3 }]);
        assert_eq!(row.right.as_ref().unwrap().changes, [Span { start: 2, end: 3 }]);
        assert_eq!((d.added_lines, d.removed_lines), (1, 1));
    }

    #[test]
    fn added_and_removed_lines_have_a_filler_on_the_other_side() {
        let d = diff("a\nb\nc\n", "a\nc\nd\n");
        covers(&d, 3, 3);
        assert_eq!(d.removed_lines, 1);
        assert_eq!(d.added_lines, 1);
        assert!(d.rows.iter().any(|r| r.kind == RowKind::Removed && r.right.is_none()));
        assert!(d.rows.iter().any(|r| r.kind == RowKind::Added && r.left.is_none()));
    }

    #[test]
    fn more_deletes_than_inserts_pair_the_first_ones() {
        let d = diff("a\nb\nc\n", "x\n");
        assert_eq!(kinds(&d), [RowKind::Modified, RowKind::Removed, RowKind::Removed]);
        assert_eq!(d.hunks, [Hunk { start_row: 0, end_row: 3 }]);
    }

    #[test]
    fn whitespace_only_differences_depend_on_the_option() {
        let (l, r) = ("a\n  b  \n", "a\nb\n");
        let ignoring = compute_text_diff(l, r, true, 4, 5000);
        assert!(ignoring.identical() && !ignoring.text_equal);
        let strict = compute_text_diff(l, r, false, 4, 5000);
        assert!(!strict.identical());
    }

    #[test]
    fn line_endings_are_named_and_do_not_make_lines_differ() {
        let d = diff("a\r\nb\r\n", "a\nb\n");
        assert!(d.identical() && !d.text_equal);
        assert_eq!((d.left_eol, d.right_eol), (Some("CRLF"), Some("LF")));
        assert_eq!(diff("a\rb", "").left_eol, Some("CR"));
        assert_eq!(diff("ab", "").left_eol, None);
    }

    #[test]
    fn an_empty_side_and_a_final_newline() {
        let d = diff("", "a\nb\n");
        assert_eq!((d.added_lines, d.removed_lines), (2, 0));
        covers(&d, 0, 2);
        assert!(diff("", "").identical());
        // A final newline alone is not a line.
        let d = diff("a", "a\n");
        assert!(d.identical() && !d.text_equal);
    }

    #[test]
    fn a_bom_is_dropped_and_tabs_are_expanded() {
        assert!(diff("\u{feff}a\n", "a\n").identical());
        let d = diff("\tx\n", "    x\n");
        assert!(d.identical());
        assert_eq!(d.rows[0].left.as_ref().unwrap().text, "    x");
    }

    #[test]
    fn very_long_lines_are_marked_whole() {
        let (a, b) = ("a".repeat(2500), "b".repeat(2500));
        let d = diff(&a, &b);
        assert_eq!(d.rows[0].left.as_ref().unwrap().changes, [Span { start: 0, end: 2500 }]);
    }

    #[test]
    fn short_equal_islands_between_changes_are_folded_in() {
        let d = diff("abcdefgh\n", "aXcYefgh\n");
        let left = &d.rows[0].left.as_ref().unwrap().changes;
        // `b` and `d` change, `c` between them is two characters or fewer.
        assert_eq!(left, &[Span { start: 1, end: 4 }]);
    }

    #[test]
    fn a_change_in_a_big_file_is_found() {
        let left: String = (0..10_000).map(|i| format!("line {i}\n")).collect();
        let right = left.replace("line 5000\n", "changed\n");
        let d = diff(&left, &right);
        assert_eq!(d.hunks.len(), 1);
        assert_eq!((d.added_lines, d.removed_lines), (1, 1));
        covers(&d, 10_000, 10_000);
    }

    #[test]
    fn an_expired_limit_still_covers_every_line() {
        let left: String = (0..3000).map(|i| format!("left {}\n", i * 7 % 101)).collect();
        let right: String = (0..3000).map(|i| format!("right {}\n", i * 13 % 97)).collect();
        let d = compute_text_diff(&left, &right, true, 4, 0);
        covers(&d, 3000, 3000);
    }

    #[test]
    fn binary_is_a_nul_in_the_first_8000_bytes() {
        assert!(looks_binary(&[b'a', 0, b'b']));
        assert!(!looks_binary(b"text"));
        let mut late = vec![b'a'; 9000];
        late[8500] = 0;
        assert!(!looks_binary(&late));
    }
}
