//! The small Markdown of a notebook's text blocks, as data
//! (`lib/widgets/notebook_markdown.dart`): emphasis, inline code, links,
//! lists, checklists, quotes, callouts, tables, rules. Line breaks stay as
//! typed, and an underscore only marks emphasis at a word edge, so names like
//! `ge_0_0_1` stay as written. The app turns these into elements.

use std::sync::LazyLock;

use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callout {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Callout {
    pub fn label(self) -> &'static str {
        match self {
            Callout::Note => "Note",
            Callout::Tip => "Tip",
            Callout::Important => "Important",
            Callout::Warning => "Warning",
            Callout::Caution => "Caution",
        }
    }

    /// The lower-case name Dart keys its widgets by (`notebook_callout_<name>`).
    pub fn key(self) -> &'static str {
        match self {
            Callout::Note => "note",
            Callout::Tip => "tip",
            Callout::Important => "important",
            Callout::Warning => "warning",
            Callout::Caution => "caution",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub depth: usize,
    /// `•` for a bullet, else the number with its delimiter (`1.`, `2)`).
    pub marker: String,
    pub text: String,
    /// `None` for a plain item, else whether `[x]` is ticked.
    pub checked: Option<bool>,
    /// The line of the block's source the item starts on.
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Paragraph(String),
    /// A `#` line typed inside a text block.
    HeadingLine { level: usize, text: String },
    /// A line holding only `![alt](target)`.
    Image { alt: String, target: String },
    Rule,
    List(Vec<ListItem>),
    Quote { callout: Option<Callout>, children: Vec<MdBlock> },
    Table { header: Vec<String>, align: Vec<Align>, rows: Vec<Vec<String>> },
}

static LIST_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\s*)([-*+]|\d{1,9}[.)])\s+(.*)$").unwrap());
static TASK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[([ xX])\]\s+(.*)$").unwrap());
static QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s{0,3}>\s?(.*)$").unwrap());
static CALLOUT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\[!(note|tip|important|warning|caution)\]\s*$").unwrap());
static IMAGE_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^\s{0,3}!\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)\s*$"#).unwrap());
static HEADING_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s{0,3}(#{1,6})\s+(.*)$").unwrap());
static TABLE_SEP_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$").unwrap());
static LINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\[([^\]\n]+)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)"#).unwrap());
static ANGLE_LINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<(https?://[^\s>]+)>").unwrap());
static BARE_URL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^https?://[^\s<>()\[\]]+").unwrap());

/// `_ruleRe`: up to three spaces, then three or more of one of `-`, `*`, `_`
/// with only spaces between them.
fn is_rule(line: &str) -> bool {
    let mut leading = 0;
    let mut chars = line.chars().peekable();
    while chars.peek().is_some_and(|c| c.is_whitespace()) && leading < 4 {
        chars.next();
        leading += 1;
    }
    if leading > 3 {
        return false;
    }
    let Some(mark) = chars.next() else { return false };
    if !matches!(mark, '-' | '*' | '_') {
        return false;
    }
    let mut count = 1;
    for c in chars {
        if c == mark {
            count += 1;
        } else if !c.is_whitespace() {
            return false;
        }
    }
    count >= 3
}

fn indent_width(spaces: &str) -> usize {
    spaces.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// `_splitRow`: the cells of a table row; `\|` is a pipe in a cell.
fn split_row(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }
    let chars: Vec<char> = s.chars().collect();
    let mut cells = Vec::new();
    let mut buf = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '|' {
            buf.push('|');
            i += 2;
            continue;
        }
        if chars[i] == '|' {
            cells.push(buf.trim().to_string());
            buf.clear();
        } else {
            buf.push(chars[i]);
        }
        i += 1;
    }
    cells.push(buf.trim().to_string());
    cells
}

/// `parseNotebookMarkdown`. `line_offset` is added to list item line numbers
/// (used for the lines inside a quote).
pub fn parse(source: &str) -> Vec<MdBlock> {
    parse_at(source, 0, 0)
}

/// Quotes inside quotes go this deep; below it a `>` is plain text, so a line of
/// a hundred thousand of them cannot overflow the stack.
const MAX_QUOTE_DEPTH: usize = 24;

fn parse_at(source: &str, line_offset: usize, quote_depth: usize) -> Vec<MdBlock> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    fn flush(para: &mut Vec<&str>, blocks: &mut Vec<MdBlock>) {
        if !para.is_empty() {
            blocks.push(MdBlock::Paragraph(para.join("\n")));
            para.clear();
        }
    }
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            flush(&mut para, &mut blocks);
            i += 1;
            continue;
        }
        if is_rule(line) && !(!para.is_empty() && line.trim().starts_with('-')) {
            flush(&mut para, &mut blocks);
            blocks.push(MdBlock::Rule);
            i += 1;
            continue;
        }
        if let Some(m) = HEADING_RE.captures(line) {
            flush(&mut para, &mut blocks);
            blocks.push(MdBlock::HeadingLine { level: m[1].len(), text: m[2].trim().to_string() });
            i += 1;
            continue;
        }
        if let Some(m) = IMAGE_LINE_RE.captures(line) {
            flush(&mut para, &mut blocks);
            blocks.push(MdBlock::Image { alt: m[1].to_string(), target: m[2].to_string() });
            i += 1;
            continue;
        }
        if quote_depth < MAX_QUOTE_DEPTH && QUOTE_RE.is_match(line) {
            flush(&mut para, &mut blocks);
            let start = i;
            let mut inner: Vec<String> = Vec::new();
            while i < lines.len() {
                let Some(m) = QUOTE_RE.captures(lines[i]) else { break };
                inner.push(m[1].to_string());
                i += 1;
            }
            let mut callout = None;
            let mut inner_offset = start;
            if let Some(first) = inner.first()
                && let Some(c) = CALLOUT_RE.captures(first.trim())
            {
                callout = Some(match c[1].to_lowercase().as_str() {
                    "note" => Callout::Note,
                    "tip" => Callout::Tip,
                    "important" => Callout::Important,
                    "warning" => Callout::Warning,
                    _ => Callout::Caution,
                });
                inner.remove(0);
                inner_offset += 1;
            }
            let children = parse_at(&inner.join("\n"), line_offset + inner_offset, quote_depth + 1);
            blocks.push(MdBlock::Quote { callout, children });
            continue;
        }
        // The separator needs a pipe too, so a `---` rule under a line like
        // `show run | include vlan` stays a rule.
        if line.contains('|') && i + 1 < lines.len() && lines[i + 1].contains('|') && TABLE_SEP_RE.is_match(lines[i + 1]) {
            flush(&mut para, &mut blocks);
            let header = split_row(line);
            let align = split_row(lines[i + 1])
                .iter()
                .map(|c| match (c.starts_with(':'), c.ends_with(':')) {
                    (true, true) => Align::Center,
                    (_, true) => Align::Right,
                    _ => Align::Left,
                })
                .collect();
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(split_row(lines[i]));
                i += 1;
            }
            blocks.push(MdBlock::Table { header, align, rows });
            continue;
        }
        if LIST_RE.is_match(line) {
            flush(&mut para, &mut blocks);
            let mut items: Vec<ListItem> = Vec::new();
            let mut indents: Vec<usize> = Vec::new();
            while i < lines.len() {
                if let Some(m) = LIST_RE.captures(lines[i]) {
                    let indent = indent_width(&m[1]);
                    // Depth: how many open items this one is indented past.
                    while indents.last().is_some_and(|last| indent < *last) {
                        indents.pop();
                    }
                    if indents.last().is_none_or(|last| indent > *last) {
                        indents.push(indent);
                    }
                    let depth = indents.len() - 1;
                    let raw_marker = &m[2];
                    let mut text = m[3].to_string();
                    let mut checked = None;
                    if let Some(task) = TASK_RE.captures(&text) {
                        checked = Some(task[1].eq_ignore_ascii_case("x"));
                        text = task[2].to_string();
                    }
                    let marker = if raw_marker.chars().next().is_some_and(|c| c.is_ascii_digit()) { raw_marker.to_string() } else { "•".to_string() };
                    items.push(ListItem { depth, marker, text, checked, line: line_offset + i });
                    i += 1;
                } else if !items.is_empty()
                    && !lines[i].trim().is_empty()
                    && lines[i].starts_with(char::is_whitespace)
                    && !QUOTE_RE.is_match(lines[i])
                {
                    // An indented line continues the item above.
                    let last = items.last_mut().unwrap();
                    last.text = format!("{}\n{}", last.text, lines[i].trim());
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::List(items));
            continue;
        }
        para.push(line);
        i += 1;
    }
    flush(&mut para, &mut blocks);
    blocks
}

/// What an inline span is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Plain,
    Code,
    Link(String),
}

/// A run of text with one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub kind: SpanKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
}

const ESCAPABLE: &str = "\\`*_{}[]()#+-.!|~>";
/// Emphasis inside emphasis is followed this deep, then left as text.
const MAX_NESTING: usize = 12;

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// `NotebookInlineBuilder.build`: the spans of one piece of text.
pub fn inline(text: &str) -> Vec<Span> {
    build(text, Look::default(), 0)
}

/// As `inline`, with the text already bold (a table header).
pub fn inline_bold(text: &str) -> Vec<Span> {
    build(text, Look { bold: true, ..Look::default() }, 0)
}

fn build(text: &str, look: Look, depth: usize) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut buf = String::new();
    let span = |text: String, look: Look, kind: SpanKind| Span { text, bold: look.bold, italic: look.italic, strike: look.strike, kind };
    macro_rules! flush {
        () => {
            if !buf.is_empty() {
                out.push(span(std::mem::take(&mut buf), look, SpanKind::Plain));
            }
        };
    }
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().unwrap();
        if c == '\\'
            && let Some(next) = rest[1..].chars().next()
            && ESCAPABLE.contains(next)
        {
            buf.push(next);
            i += 1 + next.len_utf8();
            continue;
        }
        if c == '`'
            && let Some((code, end)) = match_code(rest)
        {
            flush!();
            out.push(span(code.to_string(), look, SpanKind::Code));
            i += end;
            continue;
        }
        if c == '['
            && let Some(m) = LINK_RE.captures(rest)
        {
            flush!();
            out.push(span(m[1].to_string(), look, SpanKind::Link(m[2].to_string())));
            i += m.get(0).unwrap().end();
            continue;
        }
        if c == '<'
            && let Some(m) = ANGLE_LINK_RE.captures(rest)
        {
            flush!();
            out.push(span(m[1].to_string(), look, SpanKind::Link(m[1].to_string())));
            i += m.get(0).unwrap().end();
            continue;
        }
        if c == 'h' && text[..i].chars().next_back().is_none_or(|p| !is_word(p))
            && let Some(m) = BARE_URL_RE.find(rest)
        {
            let url = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '"']);
            if !url.is_empty() {
                flush!();
                out.push(span(url.to_string(), look, SpanKind::Link(url.to_string())));
                i += url.len();
                continue;
            }
        }
        if depth < MAX_NESTING
            && let Some((inner, end)) = emphasis(text, i, look, depth)
        {
            flush!();
            out.extend(inner);
            i = end;
            continue;
        }
        buf.push(c);
        i += c.len_utf8();
    }
    flush!();
    out
}

/// `_codeRe` = ``(`+)([\s\S]+?)\1`` at the start of `rest`: the longest run of
/// backticks that is closed by the same run, with something between. Returns
/// the code and how many bytes the match took.
fn match_code(rest: &str) -> Option<(&str, usize)> {
    let run = rest.bytes().take_while(|b| *b == b'`').count();
    for k in (1..=run).rev() {
        let delim = &rest[..k];
        // The content is at least one character, and starts after the opening run.
        let start = k;
        let first = rest[start..].chars().next()?;
        let from = start + first.len_utf8();
        if let Some(pos) = rest[from..].find(delim) {
            let end = from + pos;
            return Some((&rest[start..end], end + k));
        }
    }
    None
}

/// `_emphasis`: `**bold**`, `__bold__`, `*italic*`, `_italic_`, `~~strike~~`.
fn emphasis(text: &str, i: usize, look: Look, depth: usize) -> Option<(Vec<Span>, usize)> {
    for (delim, apply) in [
        ("~~", (|l: Look| Look { strike: true, ..l }) as fn(Look) -> Look),
        ("**", |l| Look { bold: true, ..l }),
        ("__", |l| Look { bold: true, ..l }),
        ("*", |l| Look { italic: true, ..l }),
        ("_", |l| Look { italic: true, ..l }),
    ] {
        if !text[i..].starts_with(delim) {
            continue;
        }
        let underscore = delim.starts_with('_');
        if underscore && text[..i].chars().next_back().is_some_and(is_word) {
            return None;
        }
        let content_start = i + delim.len();
        let Some(first) = text[content_start..].chars().next() else { continue };
        if first.is_whitespace() {
            continue;
        }
        let mut j = content_start + first.len_utf8();
        while let Some(pos) = text[j..].find(delim) {
            j += pos;
            let before = text[..j].chars().next_back().unwrap();
            let after = text[j + delim.len()..].chars().next();
            let ok_before = !before.is_whitespace();
            // A lone '*' or '_' must not be half of a '**' / '__'.
            let single = delim.len() == 1;
            let delim_char = delim.chars().next().unwrap();
            let ok_double = !single || (after != Some(delim_char) && before != delim_char);
            let ok_word_edge = !underscore || after.is_none_or(|a| !is_word(a));
            if ok_before && ok_double && ok_word_edge && !text[content_start..j].contains("\n\n") {
                return Some((build(&text[content_start..j], apply(look), depth + 1), j + delim.len()));
            }
            j += delim.len();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(text: &str) -> MdBlock {
        MdBlock::Paragraph(text.to_string())
    }

    fn joined(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    fn span_of<'a>(spans: &'a [Span], text: &str) -> &'a Span {
        spans.iter().find(|s| s.text == text).unwrap_or_else(|| panic!("no span {text:?} in {spans:?}"))
    }

    #[test]
    fn lines_of_a_paragraph_keep_their_breaks() {
        assert_eq!(parse("first line\nsecond line"), vec![para("first line\nsecond line")]);
        assert_eq!(parse("a\r\nb"), vec![para("a\nb")]);
        assert!(parse("").is_empty() && parse("  \n\n").is_empty());
    }

    #[test]
    fn bullets_numbers_nesting_and_checkboxes() {
        let blocks = parse("- one\n  - nested\n- [ ] todo\n- [x] done\n3. third");
        let MdBlock::List(items) = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(items.iter().map(|i| i.depth).collect::<Vec<_>>(), [0, 1, 0, 0, 0]);
        assert_eq!(items.iter().map(|i| i.marker.as_str()).collect::<Vec<_>>(), ["•", "•", "•", "•", "3."]);
        assert_eq!(items.iter().map(|i| i.checked).collect::<Vec<_>>(), [None, None, Some(false), Some(true), None]);
        assert_eq!(items[2].text, "todo");
        assert_eq!(items.iter().map(|i| i.line).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn an_indented_line_continues_its_item() {
        let blocks = parse("- first\n  more\n- second");
        let MdBlock::List(items) = &blocks[0] else { panic!() };
        assert_eq!(items[0].text, "first\nmore");
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn callouts_and_plain_quotes() {
        let blocks = parse("> [!WARNING]\n> Reload drops traffic\n\n> just a quote");
        let MdBlock::Quote { callout, children } = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(*callout, Some(Callout::Warning));
        assert_eq!(children, &vec![para("Reload drops traffic")]);
        let MdBlock::Quote { callout, .. } = &blocks[1] else { panic!() };
        assert_eq!(*callout, None);
    }

    #[test]
    fn a_checkbox_inside_a_quote_keeps_its_line_in_the_block() {
        let blocks = parse("text\n\n> - [ ] a\n> - [x] b");
        let MdBlock::Quote { children, .. } = &blocks[1] else { panic!("{blocks:?}") };
        let MdBlock::List(items) = &children[0] else { panic!() };
        assert_eq!(items[1].line, 3);
    }

    #[test]
    fn tables_with_alignment_and_escaped_pipes() {
        let blocks = parse("| Host | VLAN | Note |\n|:--|--:|:-:|\n| sw-01 | 10 | a \\| b |");
        let MdBlock::Table { header, align, rows } = &blocks[0] else { panic!("{blocks:?}") };
        assert_eq!(header, &["Host", "VLAN", "Note"]);
        assert_eq!(align, &[Align::Left, Align::Right, Align::Center]);
        assert_eq!(rows, &vec![vec!["sw-01".to_string(), "10".to_string(), "a | b".to_string()]]);
    }

    #[test]
    fn rules_and_pipes_that_are_not_tables() {
        assert_eq!(parse("---"), vec![MdBlock::Rule]);
        assert_eq!(parse("* * *"), vec![MdBlock::Rule]);
        assert_eq!(parse("___"), vec![MdBlock::Rule]);
        assert_eq!(parse("    ---"), vec![para("    ---")]);
        assert_eq!(parse("show run | include vlan"), vec![para("show run | include vlan")]);
        assert_eq!(parse("show run | include vlan\n\n---"), vec![para("show run | include vlan"), MdBlock::Rule]);
        // Right under a paragraph a `-` line is no rule (Dart's own rule).
        assert_eq!(parse("text\n---"), vec![para("text\n---")]);
        assert_eq!(parse("text\n***"), vec![para("text"), MdBlock::Rule]);
    }

    #[test]
    fn a_line_holding_only_an_image_is_an_image() {
        let blocks = parse("before\n\n![shot](images/a.png)\n\nafter");
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1], MdBlock::Image { alt: "shot".into(), target: "images/a.png".into() });
        assert_eq!(parse("![x](<images/a.png> \"title\")"), vec![MdBlock::Image { alt: "x".into(), target: "images/a.png".into() }]);
        assert_eq!(parse("see ![x](a.png) here"), vec![para("see ![x](a.png) here")]);
        assert_eq!(parse("> ![x](a.png)"), vec![MdBlock::Quote { callout: None, children: vec![MdBlock::Image { alt: "x".into(), target: "a.png".into() }] }]);
        let blocks = parse("line one\nline two\n![x](a.png)");
        assert_eq!(blocks[0], para("line one\nline two"));
        assert!(matches!(blocks[1], MdBlock::Image { .. }));
    }

    #[test]
    fn a_heading_line_is_kept_as_one() {
        assert_eq!(parse("## Steps"), vec![MdBlock::HeadingLine { level: 2, text: "Steps".into() }]);
    }

    #[test]
    fn bold_italic_strike_and_code() {
        let spans = inline("a **bold** and *it* and ~~old~~ and `show ip`");
        assert!(span_of(&spans, "bold").bold);
        assert!(span_of(&spans, "it").italic);
        assert!(span_of(&spans, "old").strike);
        assert_eq!(span_of(&spans, "show ip").kind, SpanKind::Code);
        assert_eq!(joined(&spans), "a bold and it and old and show ip");
        let spans = inline("**bold and _both_**");
        assert!(span_of(&spans, "both").bold && span_of(&spans, "both").italic);
    }

    #[test]
    fn underscores_inside_names_are_not_emphasis() {
        let spans = inline("set interface ge_0_0_1 and my_var_name");
        assert_eq!(joined(&spans), "set interface ge_0_0_1 and my_var_name");
        assert!(spans.iter().all(|s| !s.italic));
    }

    #[test]
    fn a_lone_asterisk_stays_as_text() {
        assert_eq!(joined(&inline("permit any * log")), "permit any * log");
        assert_eq!(joined(&inline("2 * 3 * 4")), "2 * 3 * 4");
    }

    #[test]
    fn links_angle_links_and_bare_urls() {
        let spans = inline("see [docs](https://ex.com/a) and <https://ex.com/b> or https://ex.com/c.");
        assert_eq!(span_of(&spans, "docs").kind, SpanKind::Link("https://ex.com/a".into()));
        assert_eq!(span_of(&spans, "https://ex.com/b").kind, SpanKind::Link("https://ex.com/b".into()));
        assert_eq!(span_of(&spans, "https://ex.com/c").kind, SpanKind::Link("https://ex.com/c".into()));
        assert_eq!(spans.last().unwrap().text, ".");
        // A word that ends in `h` before a URL is no start of one.
        assert_eq!(joined(&inline("path https://x.io/a")), "path https://x.io/a");
    }

    #[test]
    fn a_backslash_escapes_a_marker() {
        assert_eq!(joined(&inline("\\*not italic\\*")), "*not italic*");
        assert!(inline("\\*not italic\\*").iter().all(|s| !s.italic));
        assert_eq!(joined(&inline("c:\\dir")), "c:\\dir");
    }

    #[test]
    fn double_backticks_hold_a_backtick() {
        let spans = inline("use ``a`b`` now");
        assert_eq!(span_of(&spans, "a`b").kind, SpanKind::Code);
        assert_eq!(joined(&inline("a ` b")), "a ` b");
    }

    #[test]
    fn odd_text_never_panics_and_keeps_every_character() {
        for text in ["", "*", "**", "***", "_", "[", "[]()", "[a](", "<http", "`", "``", "~~", "é*é*é", "日本*語*", "**a*b**c*", "http://", "(((", "_a_b_c_"] {
            let _ = inline(text);
            let _ = parse(text);
        }
        let deep = "*a ".repeat(2000);
        assert!(!inline(&deep).is_empty());
        let nest = format!("{}x{}", "**".repeat(300), "**".repeat(300));
        let _ = inline(&nest);
        assert_eq!(joined(&inline("é*é*é")), "ééé");
    }

    #[test]
    fn a_line_of_nothing_but_quote_marks_does_not_overflow_the_stack() {
        let blocks = parse(&">".repeat(100_000));
        assert_eq!(blocks.len(), 1);
        let mut depth = 0;
        let mut at = &blocks;
        while let Some(MdBlock::Quote { children, .. }) = at.first() {
            depth += 1;
            at = children;
        }
        assert!(depth <= MAX_QUOTE_DEPTH, "{depth}");
    }
}
