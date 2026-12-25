//! The terminal engine interface. The rest of the app never names the
//! emulator behind it, so it can be swapped by changing `new_engine`.

use super::frame::{Frame, GridPoint};
use super::input::{KeyInput, MouseInput};
use super::search::{Found, SearchQuery};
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
    /// The title the program set last; empty when it set none.
    fn title(&self) -> String;
    /// The rows of the live screen, wherever the viewport is (`text` gives
    /// the rows the viewport shows): one line per row, row ends trimmed.
    fn screen_text(&self) -> String;
    /// The matches of `query` in the screen and the scrollback.
    fn search(&mut self, query: &SearchQuery) -> Found;
    /// What the frames highlight from now on.
    fn set_highlight(&mut self, query: Option<SearchQuery>);
    /// Clears the screen and the scrollback, keeping the cursor line.
    fn clear(&mut self);
    /// Shows a one-line notice (SGR colours allowed) without losing the
    /// prompt: the notice takes the place of the prompt's first row, and the
    /// prompt (the soft-wrapped line that holds the cursor, with whatever was
    /// typed) is drawn again below it with its colours, the cursor back in
    /// its column. Nothing is written while the alternate screen is up, as it
    /// would garble a full-screen program.
    fn write_notice(&mut self, notice: &str);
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
    use crate::terminal::search::Match;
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

    fn query(text: &str) -> SearchQuery {
        SearchQuery { text: text.into(), ..SearchQuery::default() }
    }

    fn at(start_row: usize, start_col: u16, end_row: usize, end_col: u16) -> Match {
        Match { start_row, start_col, end_row, end_col }
    }

    #[test]
    fn search_reads_the_scrollback_and_joins_wrapped_rows() {
        let mut e = engine(10, 3);
        e.write(b"needle\r\nabcdefghijKLM\r\n1\r\n2\r\n3\r\nneedle");
        assert_eq!(e.search(&query("needle")).matches, [at(0, 0, 0, 6), at(6, 0, 6, 6)]);
        assert_eq!(e.search(&query("ijkl")).matches, [at(1, 8, 2, 2)]);
        assert_eq!(e.search(&query("absent")).matches, []);
    }

    #[test]
    fn frames_highlight_what_is_on_screen_as_it_scrolls() {
        let mut e = engine(10, 3);
        e.write(b"needle\r\n1\r\n2\r\n3\r\nneedle");
        assert!(e.frame().highlights.is_empty());
        e.set_highlight(Some(query("needle")));
        assert_eq!(e.frame().highlights, [at(4, 0, 4, 6)]);
        e.scroll(Scroll::Top);
        assert_eq!(e.frame().highlights, [at(0, 0, 0, 6)]);
        e.set_highlight(None);
        assert!(e.frame().highlights.is_empty());
    }

    #[test]
    fn a_match_that_wraps_in_from_above_is_highlighted() {
        let mut e = engine(10, 2);
        e.write(b"abcdefghijKLM\r\nx");
        e.set_highlight(Some(query("ijkl")));
        assert_eq!(e.frame().highlights, [at(0, 8, 1, 2)]);
    }

    #[test]
    fn clearing_and_resizing_make_a_search_stale() {
        let mut e = engine(10, 3);
        e.write(b"abc");
        let before = e.frame().output;
        e.resize(10, 3, 8, 16);
        assert_eq!(e.frame().output, before);
        e.resize(12, 3, 8, 16);
        let resized = e.frame().output;
        assert!(resized > before);
        e.clear();
        assert!(e.frame().output > resized);
    }

    #[test]
    fn a_search_leaves_the_view_where_it_was() {
        let mut e = engine(10, 3);
        for i in 0..50 {
            e.write(format!("row{i}\r\n").as_bytes());
        }
        assert_eq!(e.search(&query("row1")).matches.len(), 11);
        assert!(e.frame().at_bottom);
        e.write(b"more\r\n");
        assert!(e.frame().at_bottom, "still following the output");
        e.scroll(Scroll::ToRow(20));
        e.search(&query("row4"));
        assert_eq!(e.frame().scrollbar.offset, 20);
    }

    /// How long a full buffer takes; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn search_time() {
        for lines in [10_000u32, 200_000] {
            let mut e = new_engine(160, 40, lines, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap());
            for i in 0..lines {
                e.write(format!("{i} Interface GigabitEthernet0/0/{i} is up, line protocol is up (connected)\r\n").as_bytes());
            }
            let started = std::time::Instant::now();
            let found = e.search(&query("protocol"));
            println!("{lines} lines: {:?}, {} matches", started.elapsed(), found.matches.len());
            let started = std::time::Instant::now();
            e.search(&query("absent"));
            println!("{lines} lines, no match: {:?}", started.elapsed());
        }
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
        assert!((500..5000).contains(&total), "total rows {total}");
    }

    #[test]
    fn scrollback_line_limit_holds_in_a_wide_window() {
        let mut e = new_engine(300, 5, 1000, &builtin_colors(TerminalThemeMode::AntigravityDark).unwrap());
        let full = "x".repeat(300);
        for _ in 0..3000 {
            e.write(format!("{full}\r\n").as_bytes());
        }
        let total = e.frame().scrollbar.total_rows;
        assert!((1000..3000).contains(&total), "total rows {total}");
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

    fn cursor(e: &mut Box<dyn TerminalEngine>) -> (u16, u16) {
        let c = e.frame().cursor.unwrap();
        (c.col, c.row)
    }

    #[test]
    fn a_notice_goes_above_the_prompt_which_keeps_its_input_and_colours() {
        let mut e = engine(80, 24);
        e.write(b"output line\r\n");
        e.write(b"\x1b[32muser@host\x1b[0m:~$ ls -l");
        // The cursor moved back into the typed text.
        e.write(b"\x1b[2D");
        let (col, row) = cursor(&mut e);
        let green = e.frame().lines[row as usize].runs[0].fg;

        e.write_notice("\x1b[32m\u{2714} Session log now goes to a.log\x1b[0m");

        let f = e.frame();
        assert_eq!(line(&f, 0), "output line");
        assert_eq!(line(&f, 1), "\u{2714} Session log now goes to a.log");
        assert_eq!(line(&f, 2), "user@host:~$ ls -l");
        assert_eq!(cursor(&mut e), (col, row + 1));
        let prompt = &f.lines[2].runs;
        assert_eq!((prompt[0].text.as_str(), prompt[0].fg), ("user@host", green));
        assert_ne!(prompt[1].fg, green, "the rest of the prompt is not green");
        assert!(e.take_replies().is_empty());
    }

    #[test]
    fn a_prompt_that_wraps_over_several_rows_moves_down_whole() {
        let mut e = engine(20, 10);
        let prompt = "[user@very-long-hostname ~]$ ";
        e.write(prompt.as_bytes());
        let (col, row) = cursor(&mut e);
        assert_eq!(row, 1);

        e.write_notice("done");

        let f = e.frame();
        assert_eq!(line(&f, 0), "done");
        assert_eq!(format!("{}{}", line(&f, 1), line(&f, 2)), prompt.trim_end());
        assert_eq!(cursor(&mut e), (col, 2));
        // Still one soft-wrapped line.
        assert_eq!(e.text(TextScope::ScreenAndScrollback).trim_end(), format!("done\n{}", prompt.trim_end()));
    }

    #[test]
    fn a_notice_on_the_last_row_scrolls_the_prompt_down_with_it() {
        let mut e = engine(20, 3);
        e.write(b"a\r\nb\r\n$ ");
        assert_eq!(cursor(&mut e), (2, 2));

        e.write_notice("note");

        let f = e.frame();
        assert_eq!((line(&f, 0), line(&f, 1), line(&f, 2)), ("b".into(), "note".into(), "$".into()));
        assert_eq!(cursor(&mut e), (2, 2));
    }

    #[test]
    fn a_wrapped_prompt_on_the_last_rows_keeps_its_cursor() {
        let mut e = engine(10, 4);
        e.write(b"x\r\ny\r\n0123456789abc");
        e.write(b"\x1b[1D");
        assert_eq!(cursor(&mut e), (2, 3));

        e.write_notice("note");

        let f = e.frame();
        assert_eq!(
            (line(&f, 0), line(&f, 1), line(&f, 2), line(&f, 3)),
            ("y".into(), "note".into(), "0123456789".into(), "abc".into())
        );
        assert_eq!(cursor(&mut e), (2, 3));
    }

    #[test]
    fn a_notice_writes_nothing_over_a_full_screen_program() {
        let mut e = engine(40, 5);
        e.write(b"\x1b[?1049h");
        e.write(b"top screen");
        let before = cursor(&mut e);

        e.write_notice("note");

        let text = e.text(TextScope::Screen);
        assert!(!text.contains("note") && text.contains("top screen"), "{text}");
        assert_eq!(cursor(&mut e), before);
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
