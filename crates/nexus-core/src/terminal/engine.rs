//! The terminal engine interface. The rest of the app never names the
//! emulator behind it, so it can be swapped by changing `new_engine`.

use super::frame::{Frame, GridPoint};
use super::input::{KeyInput, MouseInput};
use super::theme::TerminalColors;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scroll {
    /// Negative scrolls up into the scrollback.
    Lines(i32),
    Top,
    Bottom,
    /// Absolute row offset from the top of the scrollback.
    ToRow(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectionRequest {
    Clear,
    /// Character selection between two viewport cells, both inclusive.
    Range { anchor: GridPoint, head: GridPoint },
    Word(GridPoint),
    All,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextScope {
    Screen,
    ScreenAndScrollback,
}

pub trait TerminalEngine {
    /// Feeds output from the program. Split UTF-8 and escape sequences are fine.
    fn write(&mut self, bytes: &[u8]);
    /// Bytes the terminal wants sent back to the program (query replies).
    fn take_replies(&mut self) -> Vec<u8>;
    /// Sizes are clamped to at least one cell and one pixel.
    fn resize(&mut self, cols: u16, rows: u16, cell_width_px: u32, cell_height_px: u32);
    fn size(&self) -> (u16, u16);
    fn frame(&mut self) -> Frame;
    fn scroll(&mut self, scroll: Scroll);
    fn encode_key(&mut self, key: &KeyInput) -> Vec<u8>;
    fn encode_paste(&mut self, text: &str) -> Vec<u8>;
    /// Empty unless the program enabled mouse reporting.
    fn encode_mouse(&mut self, event: &MouseInput) -> Vec<u8>;
    fn select(&mut self, request: SelectionRequest);
    fn selection_text(&mut self) -> Option<String>;
    fn text(&mut self, scope: TextScope) -> String;
    /// Clears the screen and the scrollback, keeping the cursor line.
    fn clear(&mut self);
    fn set_colors(&mut self, colors: &TerminalColors);
    /// Whether the program asked for mouse reports (cheaper than `frame`).
    fn mouse_reporting(&self) -> bool;
    /// Whether the alternate screen is active (cheaper than `frame`).
    fn alt_screen(&self) -> bool;
    /// Whether the viewport shows the bottom of the scrollback.
    fn at_bottom(&self) -> bool;
}

/// Creates a terminal. Call it on the thread that will use the engine: the
/// underlying handles must stay on one thread.
pub fn new_engine(
    cols: u16,
    rows: u16,
    scrollback_lines: u32,
    colors: &TerminalColors,
) -> Box<dyn TerminalEngine> {
    Box::new(super::ghostty::GhosttyEngine::new(
        cols,
        rows,
        scrollback_lines,
        colors,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TerminalThemeMode;
    use crate::terminal::frame::Rgb;
    use crate::terminal::input::{Key, Mods, MouseButton, MouseKind};
    use crate::terminal::theme::builtin_colors;

    fn engine(cols: u16, rows: u16) -> Box<dyn TerminalEngine> {
        new_engine(cols, rows, 10_000, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap())
    }
    fn line(f: &Frame, row: usize) -> String {
        f.lines[row].runs.iter().map(|r| r.text.as_str()).collect::<String>().trim_end().to_string()
    }

    #[test]
    fn antigravity_dark_uses_the_dart_colours() {
        let c = builtin_colors(TerminalThemeMode::AntigravityDark).unwrap();
        assert_eq!(
            (c.background, c.foreground, c.cursor),
            (Rgb(0x0D, 0x0E, 0x12), Rgb(0xE2, 0xE5, 0xEB), Rgb(0x60, 0xA5, 0xFA))
        );
        assert_eq!(c.selection, Rgb(0x60, 0xA5, 0xFA));
        // Dart: Color(0x4760A5FA), alpha byte 0x47.
        assert!((c.selection_alpha - 0x47 as f32 / 255.0).abs() < 1e-6);
        assert!(builtin_colors(TerminalThemeMode::FollowAppTheme).is_none());
    }

    #[test]
    fn plain_text_and_cursor_position() {
        let mut e = engine(80, 24);
        e.write(b"hello\r\nworld");
        let f = e.frame();
        assert_eq!((line(&f, 0), line(&f, 1)), ("hello".into(), "world".into()));
        let c = f.cursor.unwrap();
        assert_eq!((c.col, c.row), (5, 1));
    }

    #[test]
    fn sgr_colours_and_styles_become_runs() {
        let mut e = engine(80, 24);
        e.write(b"a\x1b[1;31mB\x1b[0;4mc\x1b[0m\x1b[38;2;1;2;3md\x1b[0m\x1b[7me");
        let f = e.frame();
        let colors = builtin_colors(TerminalThemeMode::AntigravityDark).unwrap();
        let runs = &f.lines[0].runs;
        let b = runs.iter().find(|r| r.text == "B").unwrap();
        assert!(b.style.bold);
        assert_eq!(b.fg, colors.ansi[1]);
        assert!(runs.iter().find(|r| r.text == "c").unwrap().style.underline);
        assert_eq!(runs.iter().find(|r| r.text == "d").unwrap().fg, Rgb(1, 2, 3));
        let inv = runs.iter().find(|r| r.text == "e").unwrap();
        assert_eq!((inv.fg, inv.bg), (colors.background, Some(colors.foreground)));
    }

    #[test]
    fn mixed_width_row_splits_runs_by_width() {
        let mut e = engine(80, 24);
        e.write("a日b\x1b[31mX".as_bytes());
        let f = e.frame();
        let runs = &f.lines[0].runs;
        // The row still spans exactly 80 cells, with one character fewer.
        assert_eq!(runs.iter().map(|r| r.cells).sum::<u16>(), 80);
        let got: Vec<(u16, u16, &str, bool)> =
            runs[..3].iter().map(|r| (r.col, r.cells, r.text.as_str(), r.wide)).collect();
        assert_eq!(got, vec![(0, 1, "a", false), (1, 2, "日", true), (3, 1, "b", false)]);
        let red = runs.iter().find(|r| r.text == "X").unwrap();
        assert_eq!((red.col, red.wide), (4, false));
        // Neighbouring wide characters share one run.
        e.write("\r\n日本".as_bytes());
        let f = e.frame();
        let r = &f.lines[1].runs[0];
        assert_eq!((r.col, r.cells, r.text.as_str(), r.wide), (0, 4, "日本", true));
    }

    #[test]
    fn split_utf8_and_escape_sequences_across_writes() {
        let mut whole = engine(80, 24);
        whole.write("é\x1b[32mok".as_bytes());
        let mut split = engine(80, 24);
        for chunk in [&b"\xC3"[..], b"\xA9\x1b", b"[3", b"2mo", b"k"] {
            split.write(chunk);
        }
        assert_eq!(line(&split.frame(), 0), line(&whole.frame(), 0));
        assert_eq!(
            split.frame().lines[0].runs.iter().find(|r| r.text.starts_with("ok")).unwrap().fg,
            whole.frame().lines[0].runs.iter().find(|r| r.text.starts_with("ok")).unwrap().fg
        );
    }

    #[test]
    fn resize_reflows_wrapped_lines() {
        let mut e = engine(40, 5);
        e.write(b"line two that is long enough to wrap around the forty column edge");
        e.resize(20, 5, 8, 16);
        let f = e.frame();
        assert_eq!(line(&f, 0), "line two that is lon");
        assert_eq!(line(&f, 1), "g enough to wrap aro");
    }

    #[test]
    fn zero_sized_resize_clamps_to_one_cell() {
        let mut e = engine(80, 24);
        e.resize(0, 0, 0, 0);
        assert_eq!(e.size(), (1, 1));
        e.write(b"x");
        let _ = e.frame();
    }

    #[test]
    fn scrollback_scrolls_and_reports_the_scrollbar() {
        let mut e = engine(20, 5);
        for i in 0..50 {
            e.write(format!("row{i}\r\n").as_bytes());
        }
        let bottom = e.frame();
        assert!(bottom.at_bottom);
        assert_eq!(bottom.scrollbar.viewport_rows, 5);
        assert!(bottom.scrollbar.total_rows >= 50);
        e.scroll(Scroll::Lines(-10));
        let up = e.frame();
        assert!(!up.at_bottom);
        assert!(up.cursor.is_none());
        assert_eq!(up.scrollbar.offset + 10, bottom.scrollbar.offset);
        e.scroll(Scroll::Bottom);
        assert!(e.frame().at_bottom);
    }

    #[test]
    fn scrollback_limit_is_enforced_in_lines() {
        let mut e = new_engine(20, 5, 500, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap());
        for i in 0..5000 {
            e.write(format!("r{i}\r\n").as_bytes());
        }
        let total = e.frame().scrollbar.total_rows;
        assert!(total >= 500 && total < 5000, "total rows {total}");
    }

    #[test]
    fn scrollback_line_limit_holds_in_a_wide_window() {
        let mut e = new_engine(300, 5, 1000, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap());
        let full = "x".repeat(300);
        for _ in 0..3000 {
            e.write(format!("{full}\r\n").as_bytes());
        }
        let total = e.frame().scrollbar.total_rows;
        assert!(total >= 1000 && total < 3000, "total rows {total}");
    }

    #[test]
    fn selection_range_word_and_all() {
        let mut e = engine(40, 5);
        e.write(b"alpha beta gamma\r\nsecond line");
        e.select(SelectionRequest::Range {
            anchor: GridPoint { col: 6, row: 0 },
            head: GridPoint { col: 9, row: 0 },
        });
        assert_eq!(e.selection_text().as_deref(), Some("beta"));
        assert_eq!(e.frame().lines[0].selection, Some((6, 10)));
        e.select(SelectionRequest::Word(GridPoint { col: 12, row: 0 }));
        assert_eq!(e.selection_text().as_deref(), Some("gamma"));
        e.select(SelectionRequest::All);
        assert_eq!(e.selection_text().as_deref(), Some("alpha beta gamma\nsecond line"));
        e.select(SelectionRequest::Clear);
        assert_eq!(e.selection_text(), None);
    }

    #[test]
    fn keys_encode_like_xterm() {
        let mut e = engine(80, 24);
        let k = |key, mods| KeyInput { key, mods, text: None };
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        assert_eq!(e.encode_key(&k(Key::Enter, Mods::default())), b"\r");
        assert_eq!(e.encode_key(&k(Key::Up, Mods::default())), b"\x1b[A");
        assert_eq!(e.encode_key(&k(Key::Char('c'), ctrl)), b"\x03");
        assert_eq!(e.encode_key(&k(Key::F(5), Mods::default())), b"\x1b[15~");
        assert_eq!(
            e.encode_key(&KeyInput { key: Key::Char('a'), mods: Mods::default(), text: Some("a".into()) }),
            b"a"
        );
        e.write(b"\x1b[?1h");
        assert_eq!(e.encode_key(&k(Key::Up, Mods::default())), b"\x1bOA");
    }

    #[test]
    fn paste_is_bracketed_only_when_the_application_asked() {
        let mut e = engine(80, 24);
        assert_eq!(e.encode_paste("ls\n"), b"ls\r");
        e.write(b"\x1b[?2004h");
        assert_eq!(e.encode_paste("ls"), b"\x1b[200~ls\x1b[201~");
    }

    #[test]
    fn mouse_is_encoded_only_while_tracking_is_on() {
        let mut e = engine(80, 24);
        let press = MouseInput {
            kind: MouseKind::Press(MouseButton::Left),
            at: GridPoint { col: 2, row: 1 },
            mods: Mods::default(),
        };
        assert!(e.encode_mouse(&press).is_empty());
        assert!(!e.frame().mouse_reporting);
        e.write(b"\x1b[?1000h\x1b[?1006h");
        assert!(e.frame().mouse_reporting);
        assert_eq!(e.encode_mouse(&press), b"\x1b[<0;3;2M");
    }

    #[test]
    fn device_queries_produce_replies() {
        let mut e = engine(80, 24);
        e.write(b"\x1b[6n");
        assert_eq!(e.take_replies(), b"\x1b[1;1R");
        assert!(e.take_replies().is_empty());
    }

    #[test]
    fn alt_screen_title_text_and_clear() {
        let mut e = engine(20, 5);
        e.write(b"\x1b]0;my title\x07before\r\n");
        assert_eq!(e.frame().title, "my title");
        assert!(e.text(TextScope::ScreenAndScrollback).contains("before"));
        e.write(b"\x1b[?1049h");
        assert!(e.frame().alt_screen);
        e.write(b"\x1b[?1049l");
        e.clear();
        assert!(!e.text(TextScope::ScreenAndScrollback).contains("before"));
    }
}
