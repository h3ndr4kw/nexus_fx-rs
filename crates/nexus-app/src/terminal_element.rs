//! Paints a terminal frame published by `nexus-core`.
//!
//! Like the Dart painter (packages/xterm), rows are a whole number of pixels
//! high and cell backgrounds are filled edge to edge, so neighbouring cells
//! never show seams.

use std::sync::Arc;

use gpui::{
    App, Bounds, Font, FontStyle, FontWeight, Hsla, IntoElement, Pixels, Rgba, SharedString, Size,
    StrikethroughStyle, Styled, TextAlign, TextRun, UnderlineStyle, Window, canvas, fill, outline, point, px,
    size,
};
use nexus_core::terminal::frame::{Frame, Rgb, Run};
use nexus_core::terminal::theme::TerminalColors;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalMetrics {
    pub cell_width: Pixels,
    pub cell_height: Pixels,
}

/// Row height for a font size and line-height factor, rounded to whole pixels.
pub fn row_height(font_size: f32, line_height: f32) -> Pixels {
    px((font_size * line_height).round().max(1.0))
}

/// Cell size of `font_family` at `font_size`: the advance of "m" and the
/// rounded row height.
pub fn measure_cell(window: &mut Window, font_family: &str, font_size: f32, line_height: f32) -> TerminalMetrics {
    let font = gpui::font(SharedString::from(font_family.to_string()));
    let text_system = window.text_system();
    let id = text_system.resolve_font(&font);
    let cell_width = text_system
        .advance(id, px(font_size), 'm')
        .map(|s| s.width)
        .unwrap_or(px(font_size * 0.6));
    TerminalMetrics { cell_width, cell_height: row_height(font_size, line_height) }
}

/// Columns and rows that fit in `bounds` inside `padding` on every side;
/// at least 1 x 1.
pub fn grid_size(bounds: Size<Pixels>, padding: Pixels, metrics: &TerminalMetrics) -> (u16, u16) {
    let fit = |avail: Pixels, cell: Pixels| -> u16 {
        let avail = (f32::from(avail) - 2.0 * f32::from(padding)).max(0.0);
        let cell = f32::from(cell).max(1.0);
        ((avail / cell).floor() as u32).clamp(1, u16::MAX as u32) as u16
    };
    (fit(bounds.width, metrics.cell_width), fit(bounds.height, metrics.cell_height))
}

fn hsla(c: Rgb, alpha: f32) -> Hsla {
    Rgba { r: c.0 as f32 / 255.0, g: c.1 as f32 / 255.0, b: c.2 as f32 / 255.0, a: alpha }.into()
}

/// East Asian wide and emoji ranges, enough to place glyphs on the grid
/// when a run mixes narrow and wide characters.
fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF |
        0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF |
        0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F |
        0x1F900..=0x1F9FF | 0x20000..=0x3FFFD)
}

fn run_font(base: &Font, run: &Run) -> Font {
    let mut font = base.clone();
    if run.style.bold {
        font.weight = FontWeight::BOLD;
    }
    if run.style.italic {
        font.style = FontStyle::Italic;
    }
    font
}

/// Paints the whole frame: background, cell backgrounds, selection, text,
/// then the block cursor (filled when focused, a 1 px outline when not).
pub fn terminal_element(
    frame: Arc<Frame>,
    colors: TerminalColors,
    metrics: TerminalMetrics,
    focused: bool,
    font: Font,
    font_size: Pixels,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            paint_frame(&frame, &colors, metrics, focused, &font, font_size, bounds, window, cx);
        },
    )
    .size_full()
}

#[allow(clippy::too_many_arguments)]
fn paint_frame(
    frame: &Frame,
    colors: &TerminalColors,
    m: TerminalMetrics,
    focused: bool,
    font: &Font,
    font_size: Pixels,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    window.paint_quad(fill(bounds, hsla(colors.background, 1.0)));
    let origin = bounds.origin;
    let cell = |col: u16, row: usize, cells: u16| {
        Bounds::new(
            point(origin.x + m.cell_width * col as f32, origin.y + m.cell_height * row as f32),
            size(m.cell_width * cells as f32, m.cell_height),
        )
    };

    for (row, line) in frame.lines.iter().enumerate() {
        for run in &line.runs {
            if let Some(bg) = run.bg {
                window.paint_quad(fill(cell(run.col, row, run.cells), hsla(bg, 1.0)));
            }
        }
        if let Some((start, end)) = line.selection {
            let tint = hsla(colors.selection, colors.selection_alpha);
            window.paint_quad(fill(cell(start, row, end.saturating_sub(start)), tint));
        }
    }

    if let Some(c) = frame.cursor {
        let bounds = cell(c.col, c.row as usize, 1);
        if focused {
            window.paint_quad(fill(bounds, hsla(colors.cursor, 1.0)));
        } else {
            window.paint_quad(outline(bounds, hsla(colors.cursor, 1.0), gpui::BorderStyle::Solid));
        }
    }

    for (row, line) in frame.lines.iter().enumerate() {
        for run in &line.runs {
            if run.text.trim().is_empty() {
                continue;
            }
            let mut fg = run.fg;
            if focused
                && let Some(c) = frame.cursor
                && c.row as usize == row
                && (run.col..run.col + run.cells).contains(&c.col)
                && run.cells == 1
            {
                // The character under a filled cursor takes the background colour.
                fg = colors.background;
            }
            let alpha = if run.style.faint { 0.6 } else { 1.0 };
            let style = TextRun {
                len: 0,
                font: run_font(font, run),
                color: hsla(fg, alpha),
                background_color: None,
                underline: run.style.underline.then(|| UnderlineStyle {
                    thickness: px(1.0),
                    color: None,
                    wavy: false,
                }),
                strikethrough: run
                    .style
                    .strikethrough
                    .then(|| StrikethroughStyle { thickness: px(1.0), color: None }),
            };
            if run.text.chars().count() == run.cells as usize {
                // All narrow: one shaped line forced onto the cell grid.
                paint_text(&run.text, run.col, row, &style, &cell, m, font_size, window, cx);
            } else {
                // Mixed widths: place each character at its own column.
                let mut col = run.col;
                for ch in run.text.chars() {
                    let mut buf = [0u8; 4];
                    paint_text(ch.encode_utf8(&mut buf), col, row, &style, &cell, m, font_size, window, cx);
                    col += if is_wide(ch) { 2 } else { 1 };
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    text: &str,
    col: u16,
    row: usize,
    style: &TextRun,
    cell: &dyn Fn(u16, usize, u16) -> Bounds<Pixels>,
    m: TerminalMetrics,
    font_size: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let run = TextRun { len: text.len(), ..style.clone() };
    let shaped = window.text_system().shape_line(
        SharedString::from(text.to_string()),
        font_size,
        &[run],
        Some(m.cell_width),
    );
    let _ = shaped.paint(cell(col, row, 1).origin, m.cell_height, TextAlign::Left, None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{px, size};

    #[test]
    fn grid_size_subtracts_padding_and_never_returns_zero() {
        let m = TerminalMetrics { cell_width: px(8.0), cell_height: px(17.5) };
        assert_eq!(grid_size(size(px(816.0), px(366.0)), px(8.0), &m), (100, 20));
        assert_eq!(grid_size(size(px(0.0), px(0.0)), px(8.0), &m), (1, 1));
        assert_eq!(grid_size(size(px(823.9), px(373.0)), px(8.0), &m), (100, 20), "partial cells are dropped");
    }

    #[test]
    fn row_height_is_a_whole_number_of_pixels() {
        assert_eq!(row_height(14.0, 1.25), px(18.0));
        assert_eq!(row_height(15.0, 1.25), px(19.0));
        assert_eq!(row_height(0.0, 1.25), px(1.0));
    }

    #[test]
    fn wide_characters_are_recognised() {
        assert!(is_wide('日'));
        assert!(is_wide('한'));
        assert!(!is_wide('a'));
        assert!(!is_wide('─'));
    }
}
