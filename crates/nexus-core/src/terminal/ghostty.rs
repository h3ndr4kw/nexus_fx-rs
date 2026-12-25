//! The engine on libghostty-vt. This is the only file that names
//! ghostty-vt types.

use ghostty_vt::Terminal;
use ghostty_vt::error::Error as GhosttyError;
use ghostty_vt::fmt::{Format, Formatter, FormatterOptions};
use ghostty_vt::key;
use ghostty_vt::mouse;
use ghostty_vt::paste;
use ghostty_vt::render::{CellIterator, RenderState, RowIterator};
use ghostty_vt::screen::{CellWide, Screen};
use ghostty_vt::selection::{FormatOptions, SelectWordOptions, Selection};
use ghostty_vt::style::{Palette, RgbColor, Style, Underline};
use ghostty_vt::terminal::{
    Event, Mode, Options, Point, PointCoordinate, ScrollViewport,
};

use super::engine::{Scroll, SelectionRequest, TerminalEngine, TextScope};
use super::frame::{Cursor, Frame, GridPoint, Rgb, Row, Run, RunStyle, Scrollbar};
use super::search::{Found, Line, Match, Pattern, SearchQuery};
use super::input::{Key, KeyInput, Mods, MouseButton, MouseInput, MouseKind};
use super::theme::TerminalColors;

/// Cell size assumed until the first `resize` (the mouse encoder needs one).
const DEFAULT_CELL_PX: (u32, u32) = (8, 16);
/// `Options::max_scrollback` is a byte limit that applies alongside the line
/// limit (whichever is hit first wins). It is only the creation value; the
/// byte limit is removed right after so the configured line count is the
/// only cap, whatever the window width.
const INITIAL_SCROLLBACK_BYTES: usize = 1 << 20;

pub(super) struct GhosttyEngine {
    term: Terminal,
    render: RenderState,
    rows: RowIterator,
    cells: CellIterator,
    keys: key::Encoder,
    mouse: mouse::Encoder,
    replies: Vec<u8>,
    cell_px: (u32, u32),
    /// The 256-colour palette ghostty starts with; the theme replaces 0..16.
    base_palette: [RgbColor; 256],
    buttons_down: u8,
    highlight: Option<Pattern>,
    output: u64,
}

impl GhosttyEngine {
    pub(super) fn new(cols: u16, rows: u16, scrollback_lines: u32, colors: &TerminalColors) -> Self {
        let lines = scrollback_lines as usize;
        let mut term = Terminal::new(Options {
            cols: cols.max(1),
            rows: rows.max(1),
            max_scrollback: INITIAL_SCROLLBACK_BYTES,
        })
        .expect("libghostty-vt could not create a terminal");
        // ghostty prunes whole pages, so the retained count can land below the
        // limit; ask for a margin so at least `lines` rows survive.
        let _ = term.set_scrollback_max_bytes(None);
        let _ = term.set_scrollback_max_lines(Some(lines + lines / 4 + 128));
        let _ = term.resize(cols.max(1), rows.max(1), DEFAULT_CELL_PX.0, DEFAULT_CELL_PX.1);
        let base_palette = term
            .default_color_palette()
            .map(|p| p.0)
            .unwrap_or([RgbColor { r: 0, g: 0, b: 0 }; 256]);
        let mut engine = Self {
            term,
            render: RenderState::new().expect("render state"),
            rows: RowIterator::new().expect("row iterator"),
            cells: CellIterator::new().expect("cell iterator"),
            keys: key::Encoder::new().expect("key encoder"),
            mouse: mouse::Encoder::new().expect("mouse encoder"),
            replies: Vec::new(),
            cell_px: DEFAULT_CELL_PX,
            base_palette,
            buttons_down: 0,
            highlight: None,
            output: 0,
        };
        engine.set_colors(colors);
        engine
    }

    fn drain_events(&mut self) {
        for event in self.term.events() {
            if let Event::PtyWrite(bytes) = event {
                self.replies.extend_from_slice(&bytes);
            }
        }
    }

    /// The highlights of the viewport, with the whole of each wrapped line
    /// that reaches into it.
    fn highlights(&mut self, offset: usize, rows: usize) -> Vec<Match> {
        /// How far a wrapped line is followed out of the viewport.
        const REACH: usize = 200;
        let Some(pattern) = &self.highlight else { return Vec::new() };
        let mut reader = Reader::new(&mut self.term);
        let mut top = offset.min(reader.total);
        while top > 0 && offset - top < REACH && reader.is_continuation(top) {
            top -= 1;
        }
        let mut end = (offset + rows).min(reader.total);
        while end < reader.total && end < offset + rows + REACH && reader.is_continuation(end) {
            end += 1;
        }
        let mut found = Vec::new();
        reader.find(pattern, top, end, &mut found);
        found.retain(|m| m.end_row >= offset && m.start_row < offset + rows);
        found
    }

    fn viewport_ref(&self, p: GridPoint) -> Option<ghostty_vt::screen::GridRef<'_>> {
        self.term
            .grid_ref(Point::Viewport(PointCoordinate { x: p.col, y: u32::from(p.row) }))
            .ok()
    }

    /// Whether row `y` of the active screen continues the row above it.
    fn continues_the_row_above(&self, y: u16) -> bool {
        self.term
            .grid_ref(Point::Active(PointCoordinate { x: 0, y: u32::from(y) }))
            .and_then(|r| r.row())
            .and_then(|row| row.is_wrap_continuation())
            .unwrap_or(false)
    }

    /// Rows `top..=bottom` of the active screen as one line of text with its
    /// colours and styles as escape sequences.
    fn styled_line(&self, top: u16, bottom: u16) -> Vec<u8> {
        let (cols, _) = (self.term.cols().unwrap_or(1), ());
        let at = |x: u16, y: u16| self.term.grid_ref(Point::Active(PointCoordinate { x, y: u32::from(y) }));
        let (Ok(start), Ok(end)) = (at(0, top), at(cols.saturating_sub(1), bottom)) else {
            return Vec::new();
        };
        let selection = Selection::new(start, end, false);
        let options = FormatOptions::new()
            .with_emit_format(Format::Vt)
            .with_unwrap(true)
            .with_trim(true)
            .with_selection(&selection);
        self.term
            .format_selection_alloc(options)
            .ok()
            .flatten()
            .map(|bytes| bytes.to_vec())
            .unwrap_or_default()
    }

    fn mods(m: Mods) -> key::Mods {
        let mut out = key::Mods::empty();
        if m.shift {
            out |= key::Mods::SHIFT;
        }
        if m.ctrl {
            out |= key::Mods::CTRL;
        }
        if m.alt {
            out |= key::Mods::ALT;
        }
        if m.meta {
            out |= key::Mods::SUPER;
        }
        out
    }
}

/// Reads rows counted from the top of the scrollback. A cell looked up from
/// there costs more the further down it is, so the viewport is moved along and
/// read instead; it is put back when the reader goes.
struct Reader<'a> {
    term: &'a mut Terminal,
    total: usize,
    height: usize,
    /// The first row of the viewport now.
    top: usize,
    was: usize,
}

impl<'a> Reader<'a> {
    fn new(term: &'a mut Terminal) -> Self {
        let total = term.total_rows().unwrap_or(0);
        let height = usize::from(term.rows().unwrap_or(1)).max(1);
        let top = term.scrollbar().map(|sb| sb.offset as usize).unwrap_or(0);
        Self { term, total, height, top, was: top }
    }

    fn at(&mut self, x: u16, y: usize) -> Option<ghostty_vt::screen::GridRef<'_>> {
        if y < self.top || y >= self.top + self.height {
            // Forwards the row becomes the first one shown, backwards the last.
            let wanted = if y < self.top { (y + 1).saturating_sub(self.height) } else { y };
            let wanted = wanted.min(self.total.saturating_sub(self.height));
            self.term.scroll_viewport(ScrollViewport::Delta(wanted as isize - self.top as isize));
            self.top = wanted;
        }
        let y = y.checked_sub(self.top)? as u32;
        self.term.grid_ref(Point::Viewport(PointCoordinate { x, y })).ok()
    }

    /// Whether row `y` continues the row above it.
    fn is_continuation(&mut self, y: usize) -> bool {
        self.at(0, y).and_then(|r| r.row().and_then(|row| row.is_wrap_continuation()).ok()).unwrap_or(false)
    }

    /// Adds the matches of the rows from `top` to before `end`, joining the
    /// wrapped ones; `false` when the search stopped at its limit.
    fn find(&mut self, pattern: &Pattern, top: usize, end: usize, out: &mut Vec<Match>) -> bool {
        let cols = self.term.cols().unwrap_or(1);
        let mut line = Line::default();
        let mut chars = ['\0'; 16];
        for y in top..end {
            for x in 0..cols {
                let Some(at) = self.at(x, y) else { break };
                let wide = at.cell().and_then(|c| c.wide()).unwrap_or(CellWide::Narrow);
                if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
                    continue;
                }
                let n = at.graphemes(&mut chars).unwrap_or(0);
                line.push(&chars[..n], y, x, if wide == CellWide::Wide { 2 } else { 1 });
            }
            if y + 1 < end && self.is_continuation(y + 1) {
                continue;
            }
            line.trim_end();
            if !pattern.find_in(&line, out) {
                return false;
            }
            line.clear();
        }
        true
    }
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        if self.top == self.was {
            return;
        }
        // At the bottom the viewport follows the output again.
        let back = if self.was + self.height >= self.total { ScrollViewport::Bottom } else { ScrollViewport::Row(self.was) };
        self.term.scroll_viewport(back);
    }
}

fn rgb(c: RgbColor) -> Rgb {
    Rgb(c.r, c.g, c.b)
}

fn ghostty_rgb(c: Rgb) -> RgbColor {
    RgbColor { r: c.0, g: c.1, b: c.2 }
}

fn run_style(s: &Style) -> RunStyle {
    RunStyle {
        bold: s.bold,
        italic: s.italic,
        underline: s.underline != Underline::None,
        faint: s.faint,
        strikethrough: s.strikethrough,
    }
}

/// The physical key ghostty expects for a printable character.
fn char_key(c: char) -> key::Key {
    use key::Key as K;
    match c.to_ascii_lowercase() {
        'a' => K::A, 'b' => K::B, 'c' => K::C, 'd' => K::D, 'e' => K::E, 'f' => K::F,
        'g' => K::G, 'h' => K::H, 'i' => K::I, 'j' => K::J, 'k' => K::K, 'l' => K::L,
        'm' => K::M, 'n' => K::N, 'o' => K::O, 'p' => K::P, 'q' => K::Q, 'r' => K::R,
        's' => K::S, 't' => K::T, 'u' => K::U, 'v' => K::V, 'w' => K::W, 'x' => K::X,
        'y' => K::Y, 'z' => K::Z,
        '0' | ')' => K::Digit0, '1' | '!' => K::Digit1, '2' | '@' => K::Digit2,
        '3' | '#' => K::Digit3, '4' | '$' => K::Digit4, '5' | '%' => K::Digit5,
        '6' | '^' => K::Digit6, '7' | '&' => K::Digit7, '8' | '*' => K::Digit8,
        '9' | '(' => K::Digit9,
        ' ' => K::Space,
        '`' | '~' => K::Backquote,
        '\\' | '|' => K::Backslash,
        '[' | '{' => K::BracketLeft,
        ']' | '}' => K::BracketRight,
        ',' | '<' => K::Comma,
        '=' | '+' => K::Equal,
        '-' | '_' => K::Minus,
        '.' | '>' => K::Period,
        '\'' | '"' => K::Quote,
        ';' | ':' => K::Semicolon,
        '/' | '?' => K::Slash,
        _ => K::Unidentified,
    }
}

fn function_key(n: u8) -> key::Key {
    use key::Key as K;
    match n {
        1 => K::F1, 2 => K::F2, 3 => K::F3, 4 => K::F4, 5 => K::F5, 6 => K::F6,
        7 => K::F7, 8 => K::F8, 9 => K::F9, 10 => K::F10, 11 => K::F11, 12 => K::F12,
        13 => K::F13, 14 => K::F14, 15 => K::F15, 16 => K::F16, 17 => K::F17, 18 => K::F18,
        19 => K::F19, 20 => K::F20, 21 => K::F21, 22 => K::F22, 23 => K::F23, 24 => K::F24,
        _ => K::Unidentified,
    }
}

impl TerminalEngine for GhosttyEngine {
    fn write(&mut self, bytes: &[u8]) {
        self.output += 1;
        self.term.vt_write(bytes);
        self.drain_events();
    }

    fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.replies)
    }

    fn resize(&mut self, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32) {
        // A new width or height moves rows.
        if (cols.max(1), rows.max(1)) != self.size() {
            self.output += 1;
        }
        self.cell_px = (cell_width_px.max(1), cell_height_px.max(1));
        let _ = self.term.resize(cols.max(1), rows.max(1), self.cell_px.0, self.cell_px.1);
        self.drain_events();
    }

    fn size(&self) -> (u16, u16) {
        (self.term.cols().unwrap_or(1), self.term.rows().unwrap_or(1))
    }

    fn frame(&mut self) -> Frame {
        let (cols, rows) = self.size();
        let mut frame = Frame {
            cols,
            rows,
            title: self.title(),
            output: self.output,
            alt_screen: matches!(self.term.active_screen(), Ok(Screen::Alternate)),
            mouse_reporting: self.term.is_mouse_tracking().unwrap_or(false),
            ..Frame::default()
        };
        if let Ok(sb) = self.term.scrollbar() {
            frame.scrollbar = Scrollbar {
                total_rows: sb.total as usize,
                viewport_rows: sb.len as usize,
                offset: sb.offset as usize,
            };
            frame.at_bottom = sb.offset + sb.len >= sb.total;
        }

        frame.highlights = self.highlights(frame.scrollbar.offset, usize::from(rows));

        let Ok(snapshot) = self.render.update(&self.term) else {
            return frame;
        };
        let (default_fg, default_bg) = match snapshot.colors() {
            Ok(c) => (rgb(c.foreground), rgb(c.background)),
            Err(_) => (Rgb(0xFF, 0xFF, 0xFF), Rgb(0, 0, 0)),
        };
        // The cursor is shown wherever it is in the viewport, even when the
        // program hid it (the Dart terminal uses alwaysShowCursor).
        if let Ok(Some(c)) = snapshot.cursor_viewport() {
            frame.cursor = Some(Cursor { col: c.x, row: c.y });
        }

        let mut text = String::new();
        if let Ok(mut row_iter) = self.rows.update(&snapshot) {
            while let Some(row) = row_iter.next() {
                let mut out = Row {
                    runs: Vec::new(),
                    selection: row
                        .selection()
                        .ok()
                        .flatten()
                        .map(|s| (s.start_x, s.end_x.saturating_add(1))),
                };
                let Ok(mut cell_iter) = self.cells.update(row) else {
                    frame.lines.push(out);
                    continue;
                };
                let mut col: u16 = 0;
                while let Some(cell) = cell_iter.next() {
                    let wide = cell.raw_cell().and_then(|c| c.wide()).unwrap_or(CellWide::Narrow);
                    if wide == CellWide::SpacerTail {
                        // The second half of a wide character: already counted.
                        col += 1;
                        continue;
                    }
                    let style = cell.style().unwrap_or_default();
                    text.clear();
                    if !style.invisible {
                        let _ = cell.graphemes_utf8(&mut text);
                    }
                    if text.is_empty() {
                        text.push(' ');
                    }
                    let mut fg = cell.fg_color().ok().flatten().map(rgb).unwrap_or(default_fg);
                    let mut bg = cell.bg_color().ok().flatten().map(rgb);
                    if style.inverse {
                        let new_fg = bg.unwrap_or(default_bg);
                        bg = Some(fg);
                        fg = new_fg;
                    }
                    let is_wide = wide == CellWide::Wide;
                    let cells = if is_wide { 2 } else { 1 };
                    let run_style = run_style(&style);
                    match out.runs.last_mut() {
                        Some(last)
                            if last.fg == fg && last.bg == bg && last.style == run_style && last.wide == is_wide =>
                        {
                            last.text.push_str(&text);
                            last.cells += cells;
                        }
                        _ => out.runs.push(Run {
                            col,
                            cells,
                            text: text.clone(),
                            fg,
                            bg,
                            style: run_style,
                            wide: is_wide,
                        }),
                    }
                    col += if is_wide { 1 } else { cells };
                }
                frame.lines.push(out);
            }
        }
        let _ = snapshot.clean();
        frame
    }

    fn scroll(&mut self, scroll: Scroll) {
        let target = match scroll {
            Scroll::Lines(n) => ScrollViewport::Delta(n as isize),
            Scroll::Top => ScrollViewport::Top,
            Scroll::Bottom => ScrollViewport::Bottom,
            Scroll::ToRow(r) => ScrollViewport::Row(r),
        };
        self.term.scroll_viewport(target);
    }

    fn encode_key(&mut self, input: &KeyInput) -> Vec<u8> {
        let Ok(mut event) = key::Event::new() else {
            return Vec::new();
        };
        let (logical, text) = match input.key {
            Key::Char(c) => {
                let text = input.text.clone().or_else(|| (!c.is_control()).then(|| c.to_string()));
                event.set_unshifted_codepoint(c.to_ascii_lowercase());
                (char_key(c), text)
            }
            Key::Enter => (key::Key::Enter, None),
            Key::Tab => (key::Key::Tab, None),
            Key::Backspace => (key::Key::Backspace, None),
            Key::Escape => (key::Key::Escape, None),
            Key::Up => (key::Key::ArrowUp, None),
            Key::Down => (key::Key::ArrowDown, None),
            Key::Left => (key::Key::ArrowLeft, None),
            Key::Right => (key::Key::ArrowRight, None),
            Key::Home => (key::Key::Home, None),
            Key::End => (key::Key::End, None),
            Key::PageUp => (key::Key::PageUp, None),
            Key::PageDown => (key::Key::PageDown, None),
            Key::Insert => (key::Key::Insert, None),
            Key::Delete => (key::Key::Delete, None),
            Key::F(n) => (function_key(n), None),
        };
        event
            .set_action(key::Action::Press)
            .set_key(logical)
            .set_mods(Self::mods(input.mods))
            .set_utf8(text);
        self.keys.set_options_from_terminal(&self.term);
        let mut out = Vec::with_capacity(16);
        let _ = self.keys.encode_to_vec(&event, &mut out);
        out
    }

    fn encode_paste(&mut self, text: &str) -> Vec<u8> {
        let bracketed = self.term.mode(Mode::BRACKETED_PASTE).unwrap_or(false);
        let mut data = text.as_bytes().to_vec();
        let mut buf = vec![0u8; data.len() + 16];
        loop {
            match paste::encode(&mut data, bracketed, &mut buf) {
                Ok(n) => {
                    buf.truncate(n);
                    return buf;
                }
                Err(GhosttyError::OutOfSpace { required }) => {
                    // The data was modified in place; start again from the text.
                    data = text.as_bytes().to_vec();
                    buf = vec![0u8; required];
                }
                Err(_) => return Vec::new(),
            }
        }
    }

    fn encode_mouse(&mut self, input: &MouseInput) -> Vec<u8> {
        if !self.term.is_mouse_tracking().unwrap_or(false) {
            return Vec::new();
        }
        let Ok(mut event) = mouse::Event::new() else {
            return Vec::new();
        };
        let to_button = |b: MouseButton| match b {
            MouseButton::Left => mouse::Button::Left,
            MouseButton::Middle => mouse::Button::Middle,
            MouseButton::Right => mouse::Button::Right,
        };
        let (action, button) = match input.kind {
            MouseKind::Press(b) => {
                self.buttons_down = self.buttons_down.saturating_add(1);
                (mouse::Action::Press, to_button(b))
            }
            MouseKind::Release(b) => {
                self.buttons_down = self.buttons_down.saturating_sub(1);
                (mouse::Action::Release, to_button(b))
            }
            MouseKind::WheelUp => (mouse::Action::Press, mouse::Button::Four),
            MouseKind::WheelDown => (mouse::Action::Press, mouse::Button::Five),
        };
        let (cw, ch) = self.cell_px;
        let (cols, rows) = self.size();
        event
            .set_action(action)
            .set_button(Some(button))
            .set_mods(Self::mods(input.mods))
            .set_position(mouse::Position {
                x: (u32::from(input.at.col) * cw + cw / 2) as f32,
                y: (u32::from(input.at.row) * ch + ch / 2) as f32,
            });
        self.mouse
            .set_options_from_terminal(&self.term)
            .set_size(mouse::EncoderSize {
                screen_width: u32::from(cols) * cw,
                screen_height: u32::from(rows) * ch,
                cell_width: cw,
                cell_height: ch,
                padding_top: 0,
                padding_bottom: 0,
                padding_right: 0,
                padding_left: 0,
            })
            .set_any_button_pressed(self.buttons_down > 0);
        let mut out = Vec::with_capacity(16);
        let _ = self.mouse.encode_to_vec(&event, &mut out);
        out
    }

    fn select(&mut self, request: SelectionRequest) {
        let term = &self.term;
        let selection = match request {
            SelectionRequest::Clear => None,
            SelectionRequest::Range { anchor, head } => {
                match (self.viewport_ref(anchor), self.viewport_ref(head)) {
                    (Some(a), Some(h)) => Some(Selection::new(a, h, false)),
                    _ => None,
                }
            }
            SelectionRequest::Word(at) => self
                .viewport_ref(at)
                .and_then(|r| term.select_word(SelectWordOptions::new(r)).ok().flatten()),
            SelectionRequest::All => term.select_all().ok().flatten(),
        };
        let _ = term.set_selection(selection.as_ref());
    }

    fn selection_text(&mut self) -> Option<String> {
        let bytes = self
            .term
            .format_selection_alloc(FormatOptions::new().with_trim(true))
            .ok()
            .flatten()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn text(&mut self, scope: TextScope) -> String {
        match scope {
            TextScope::Screen => {
                let frame = self.frame();
                let mut out = String::new();
                for (i, row) in frame.lines.iter().enumerate() {
                    if i > 0 {
                        out.push('\n');
                    }
                    let line: String = row.runs.iter().map(|r| r.text.as_str()).collect();
                    out.push_str(line.trim_end());
                }
                out
            }
            TextScope::ScreenAndScrollback => {
                let Ok(mut formatter) = Formatter::new(
                    &self.term,
                    // Soft-wrapped rows are joined back into their lines.
                    FormatterOptions::new().with_format(Format::Plain).with_trim(true).with_unwrap(true),
                ) else {
                    return String::new();
                };
                formatter
                    .format_alloc()
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default()
            }
        }
    }

    fn title(&self) -> String {
        self.term.title().unwrap_or_default().to_string()
    }

    fn screen_text(&self) -> String {
        let (cols, rows) = self.size();
        let at = |x: u16, y: u16| self.term.grid_ref(Point::Active(PointCoordinate { x, y: u32::from(y) }));
        let (Ok(start), Ok(end)) = (at(0, 0), at(cols - 1, rows - 1)) else {
            return String::new();
        };
        let selection = Selection::new(start, end, false);
        let options = FormatOptions::new()
            .with_emit_format(Format::Plain)
            .with_unwrap(false)
            .with_trim(true)
            .with_selection(&selection);
        self.term
            .format_selection_alloc(options)
            .ok()
            .flatten()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
    }

    fn search(&mut self, query: &SearchQuery) -> Found {
        let pattern = match Pattern::new(query) {
            Ok(Some(pattern)) => pattern,
            Ok(None) => return Found::default(),
            Err(_) => return Found { invalid: true, ..Found::default() },
        };
        let mut found = Found::default();
        let mut reader = Reader::new(&mut self.term);
        let total = reader.total;
        found.truncated = !reader.find(&pattern, 0, total, &mut found.matches);
        found
    }

    fn set_highlight(&mut self, query: Option<SearchQuery>) {
        self.highlight = query.and_then(|q| Pattern::new(&q).ok().flatten());
    }

    fn clear(&mut self) {
        // Rows go: what was found is stale.
        self.output += 1;
        // Erase the scrollback (ED 3) and the screen (ED 2), cursor home. This
        // only changes local state: nothing is sent to the program.
        self.term.vt_write(b"\x1b[3J\x1b[2J\x1b[H");
        self.drain_events();
    }

    fn write_notice(&mut self, notice: &str) {
        if self.alt_screen() {
            return;
        }
        let (Ok(column), Ok(bottom)) = (self.term.cursor_x(), self.term.cursor_y()) else {
            return;
        };
        let mut top = bottom;
        while top > 0 && self.continues_the_row_above(top) {
            top -= 1;
        }
        // Rows of the prompt above the cursor's row.
        let above = bottom - top;
        let prompt = self.styled_line(top, bottom);

        // Back to the prompt's first row, clear it and everything below,
        // write the notice there and start a fresh line for the prompt.
        let mut head = String::from("\r");
        if above > 0 {
            head.push_str(&format!("\x1b[{above}A"));
        }
        head.push_str("\x1b[J");
        head.push_str(notice);
        head.push_str("\x1b[0m\r\n");
        // Make room for every row of the prompt first, so that writing it
        // cannot scroll and its first row stays where the cursor is now.
        if above > 0 {
            head.push_str(&"\n".repeat(usize::from(above)));
            head.push_str(&format!("\x1b[{above}A"));
        }
        self.term.vt_write(head.as_bytes());
        let first = self.term.cursor_y().unwrap_or(0);
        self.term.vt_write(&prompt);

        // The cursor goes back to its row of the prompt and its column.
        let wanted = first.saturating_add(above);
        let now = self.term.cursor_y().unwrap_or(wanted);
        let mut tail = String::from("\x1b[0m");
        if now < wanted {
            tail.push_str(&format!("\x1b[{}B", wanted - now));
        } else if now > wanted {
            tail.push_str(&format!("\x1b[{}A", now - wanted));
        }
        tail.push_str(&format!("\x1b[{}G", column + 1));
        self.term.vt_write(tail.as_bytes());
        self.drain_events();
    }

    fn set_colors(&mut self, colors: &TerminalColors) {
        let mut palette = self.base_palette;
        for (slot, c) in palette.iter_mut().zip(colors.ansi.iter()) {
            *slot = ghostty_rgb(*c);
        }
        let _ = self.term.set_default_color_palette(Some(Palette(palette)));
        let _ = self.term.set_default_fg_color(Some(ghostty_rgb(colors.foreground)));
        let _ = self.term.set_default_bg_color(Some(ghostty_rgb(colors.background)));
        let _ = self.term.set_default_cursor_color(Some(ghostty_rgb(colors.cursor)));
    }

    fn mouse_reporting(&self) -> bool {
        self.term.is_mouse_tracking().unwrap_or(false)
    }

    fn alt_screen(&self) -> bool {
        matches!(self.term.active_screen(), Ok(Screen::Alternate))
    }

    fn at_bottom(&self) -> bool {
        match self.term.scrollbar() {
            Ok(sb) => sb.offset + sb.len >= sb.total,
            Err(_) => true,
        }
    }
}
