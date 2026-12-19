//! Plain data describing one rendered terminal viewport.

use super::search::Match;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RunStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub faint: bool,
    pub strikethrough: bool,
}

/// Neighbouring cells of one row that share colours and style.
#[derive(Clone, PartialEq, Debug)]
pub struct Run {
    pub col: u16,
    pub cells: u16,
    pub text: String,
    pub fg: Rgb,
    /// `None` means the terminal background.
    pub bg: Option<Rgb>,
    pub style: RunStyle,
    /// Every character takes two cells. Runs split where the width changes,
    /// so a painter places glyphs `cells / chars` apart.
    pub wide: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Row {
    pub runs: Vec<Run>,
    /// Selected columns `[start, end)`.
    pub selection: Option<(u16, u16)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Scrollbar {
    pub total_rows: usize,
    pub viewport_rows: usize,
    /// Rows from the top of the scrollback to the top of the viewport.
    pub offset: usize,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Frame {
    pub cols: u16,
    pub rows: u16,
    pub lines: Vec<Row>,
    pub cursor: Option<Cursor>,
    pub scrollbar: Scrollbar,
    pub at_bottom: bool,
    pub alt_screen: bool,
    pub mouse_reporting: bool,
    pub title: String,
    /// The matches of the query to highlight that touch the viewport; rows
    /// count from the top of the scrollback, as `scrollbar.offset` does.
    pub highlights: Vec<Match>,
    /// Goes up whenever text is written.
    pub output: u64,
}

/// A cell in viewport coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GridPoint {
    pub col: u16,
    pub row: u16,
}
