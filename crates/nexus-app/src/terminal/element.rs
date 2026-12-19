//! Paints a terminal frame published by `nexus-core`.
//!
//! Like the Dart painter (packages/xterm), rows are a whole number of pixels
//! high and cell backgrounds are filled edge to edge, so neighbouring cells
//! never show seams.

use std::sync::Arc;

use gpui::{
    App, Bounds, Font, FontStyle, FontWeight, Hsla, IntoElement, Pixels, Rgba, SharedString,
    PathBuilder, StrikethroughStyle, Styled, TextAlign, TextRun, UnderlineStyle, Window, canvas, fill, outline, point, px,
    size,
};
use nexus_core::terminal::search::Match;
use nexus_core::terminal::frame::{Frame, Rgb, Run};

use super::box_drawing::{self, BoxShape, PointF, SizeF};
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

/// The font's own cell width times the "Cell Width" setting (Dart
/// `TerminalStyle.cellWidth`).
pub fn scaled_cell_width(natural: Pixels, factor: f32) -> Pixels {
    natural * factor
}

/// Cell size of `font` (the normal, not the bold, weight) at `font_size`:
/// the advance of "m" times `cell_width`, and the rounded row height.
pub fn measure_cell(
    window: &mut Window,
    font: &Font,
    font_size: f32,
    line_height: f32,
    cell_width: f32,
) -> TerminalMetrics {
    let text_system = window.text_system();
    let id = text_system.resolve_font(font);
    let natural = text_system
        .advance(id, px(font_size), 'm')
        .map(|s| s.width)
        .unwrap_or(px(font_size * 0.6));
    TerminalMetrics {
        cell_width: scaled_cell_width(natural, cell_width),
        cell_height: row_height(font_size, line_height),
    }
}

fn hsla(c: Rgb, alpha: f32) -> Hsla {
    Rgba { r: c.0 as f32 / 255.0, g: c.1 as f32 / 255.0, b: c.2 as f32 / 255.0, a: alpha }.into()
}

/// `base` carries the normal weight; bold runs take `bold`.
fn run_font(base: &Font, run: &Run, bold: FontWeight) -> Font {
    let mut font = base.clone();
    if run.style.bold {
        font.weight = bold;
    }
    if run.style.italic {
        font.style = FontStyle::Italic;
    }
    font
}

/// Paints the whole frame: background, cell backgrounds, selection, text,
/// then the block cursor (filled when focused, a 1 px outline when not).
#[allow(clippy::too_many_arguments)]
pub fn terminal_element(
    frame: Arc<Frame>,
    colors: TerminalColors,
    metrics: TerminalMetrics,
    focused: bool,
    font: Font,
    bold: FontWeight,
    font_size: Pixels,
    current: Option<Match>,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            paint_frame(&frame, &colors, metrics, focused, &font, bold, font_size, bounds, window, cx);
            paint_matches(&frame, &colors, metrics, current, bounds, window);
        },
    )
    .size_full()
}

/// The rows of the viewport a match covers, each with its first column and
/// the one after its last.
fn match_spans(m: &Match, offset: usize, rows: usize, cols: u16) -> Vec<(usize, u16, u16)> {
    (m.start_row.max(offset)..(m.end_row + 1).min(offset + rows))
        .map(|row| {
            let start = if row == m.start_row { m.start_col } else { 0 };
            let end = if row == m.end_row { m.end_col } else { cols };
            (row - offset, start, end.min(cols))
        })
        .collect()
}

/// The find's highlights, over the glyphs and so translucent.
fn paint_matches(frame: &Frame, colors: &TerminalColors, m: TerminalMetrics, current: Option<Match>, bounds: Bounds<Pixels>, window: &mut Window) {
    for found in &frame.highlights {
        let tint = if current == Some(*found) { hsla(colors.search_current, 0.6) } else { hsla(colors.search_hit, 0.35) };
        for (row, start, end) in match_spans(found, frame.scrollbar.offset, usize::from(frame.rows), frame.cols) {
            let at = point(bounds.origin.x + m.cell_width * start as f32, bounds.origin.y + m.cell_height * row as f32);
            window.paint_quad(fill(Bounds::new(at, size(m.cell_width * end.saturating_sub(start) as f32, m.cell_height)), tint));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_frame(
    frame: &Frame,
    colors: &TerminalColors,
    m: TerminalMetrics,
    focused: bool,
    font: &Font,
    bold: FontWeight,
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
        let cursor_col = match frame.cursor {
            Some(c) if focused && c.row as usize == row => Some(c.col),
            _ => None,
        };
        for run in &line.runs {
            if run.text.trim().is_empty() {
                continue;
            }
            // Dart's faint factor: the foreground at half opacity.
            let alpha = if run.style.faint { 0.5 } else { 1.0 };
            let style = TextRun {
                len: 0,
                font: run_font(font, run, bold),
                color: hsla(run.fg, alpha),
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
            let step = run_step(run);
            let under_cursor = cursor_col.filter(|c| (run.col..run.col + run.cells).contains(c));
            if under_cursor.is_none() && !run.text.chars().any(box_drawing::handles) {
                // The common case: one shaped line forced onto the cell grid.
                paint_text(&run.text, run.col, step, row, &style, &cell, m, font_size, window, cx);
                continue;
            }
            for seg in segments(run, under_cursor) {
                // The character under a filled cursor takes the background colour.
                let color = if seg.under_cursor { hsla(colors.background, alpha) } else { style.color };
                let text = &run.text[seg.start..seg.end];
                match seg.glyph {
                    Some(ch) => {
                        let o = cell(seg.col, row, 1).origin;
                        let shapes = box_drawing::box_glyph_at(
                            ch,
                            PointF { x: f32::from(o.x), y: f32::from(o.y) },
                            SizeF { width: f32::from(m.cell_width), height: f32::from(m.cell_height) },
                        );
                        for shape in shapes.into_iter().flatten() {
                            paint_box_shape(shape, color, window);
                        }
                    }
                    None => {
                        let style = TextRun { color, ..style.clone() };
                        paint_text(text, seg.col, step, row, &style, &cell, m, font_size, window, cx);
                    }
                }
            }
        }
    }
}

/// Cells per character: 2 in a wide run, else 1 (a run whose text holds
/// combining marks still steps one cell per character it can place).
fn run_step(run: &Run) -> u16 {
    let chars = run.text.chars().count() as u16;
    if run.wide && chars > 0 && run.cells.is_multiple_of(chars) { run.cells / chars } else { 1 }
}

/// A piece of a run painted in one go: plain text, or one box-drawing glyph.
#[derive(Debug, PartialEq)]
struct Segment {
    col: u16,
    /// Byte range in `run.text`.
    start: usize,
    end: usize,
    /// `Some` for a character drawn as geometry.
    glyph: Option<char>,
    under_cursor: bool,
}

/// Splits a run at box-drawing characters and around the cursor column.
fn segments(run: &Run, cursor_col: Option<u16>) -> Vec<Segment> {
    let step = run_step(run);
    let mut out: Vec<Segment> = Vec::new();
    let mut col = run.col;
    for (i, ch) in run.text.char_indices() {
        let end = i + ch.len_utf8();
        let boxed = box_drawing::handles(ch);
        let under_cursor = cursor_col.is_some_and(|c| (col..col + step).contains(&c));
        match out.last_mut() {
            Some(last) if !boxed && last.glyph.is_none() && !last.under_cursor && !under_cursor => last.end = end,
            _ => out.push(Segment { col, start: i, end, glyph: boxed.then_some(ch), under_cursor }),
        }
        col += step;
    }
    out
}

fn paint_box_shape(shape: BoxShape, color: Hsla, window: &mut Window) {
    match shape {
        BoxShape::Rect { rect, alpha } => {
            let b = Bounds::from_corners(point(px(rect.l), px(rect.t)), point(px(rect.r), px(rect.b)));
            window.paint_quad(fill(b, Hsla { a: color.a * alpha, ..color }));
        }
        BoxShape::Rounded { from, curve_start, control, curve_end, to, width } => {
            let p = |q: PointF| point(px(q.x), px(q.y));
            let mut path = PathBuilder::stroke(px(width));
            path.move_to(p(from));
            path.line_to(p(curve_start));
            path.curve_to(p(curve_end), p(control));
            path.line_to(p(to));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    text: &str,
    col: u16,
    step: u16,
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
        Some(m.cell_width * step as f32),
    );
    let _ = shaped.paint(cell(col, row, 1).origin, m.cell_height, TextAlign::Left, None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn the_cell_width_setting_multiplies_the_fonts_own_width() {
        assert_eq!(scaled_cell_width(px(8.0), 1.0), px(8.0));
        assert_eq!(scaled_cell_width(px(8.0), 1.5), px(12.0));
        assert_eq!(scaled_cell_width(px(10.0), 0.8), px(8.0));
        // A wider cell fits fewer columns.
        assert!(600.0 / f32::from(scaled_cell_width(px(8.0), 1.5)) < 600.0 / 8.0);
    }

    #[test]
    fn bold_runs_use_the_bold_weight_and_the_rest_the_normal_one() {
        let mut base = gpui::font("Consolas");
        base.weight = FontWeight(500.0);
        let mut plain = run(0, 1, "a", false);
        assert_eq!(run_font(&base, &plain, FontWeight(800.0)).weight, FontWeight(500.0));
        plain.style.bold = true;
        assert_eq!(run_font(&base, &plain, FontWeight(800.0)).weight, FontWeight(800.0));
    }

    #[test]
    fn row_height_is_a_whole_number_of_pixels() {
        assert_eq!(row_height(14.0, 1.25), px(18.0));
        assert_eq!(row_height(15.0, 1.25), px(19.0));
        assert_eq!(row_height(0.0, 1.25), px(1.0));
    }

    fn run(col: u16, cells: u16, text: &str, wide: bool) -> Run {
        Run {
            col,
            cells,
            text: text.into(),
            fg: Rgb(255, 255, 255),
            bg: None,
            style: Default::default(),
            wide,
        }
    }
    fn seg(col: u16, start: usize, end: usize, glyph: Option<char>, under_cursor: bool) -> Segment {
        Segment { col, start, end, glyph, under_cursor }
    }

    #[test]
    fn wide_runs_step_two_cells_per_character() {
        assert_eq!(run_step(&run(0, 4, "日本", true)), 2);
        assert_eq!(run_step(&run(0, 3, "abc", false)), 1);
    }

    #[test]
    fn box_characters_get_their_own_segments() {
        // "a─b": a at 0, ─ at 1 as geometry, b at 2.
        let r = run(0, 3, "a─b", false);
        assert_eq!(
            segments(&r, None),
            vec![seg(0, 0, 1, None, false), seg(1, 1, 4, Some('─'), false), seg(2, 4, 5, None, false)]
        );
    }

    #[test]
    fn the_cursor_character_is_split_out() {
        let r = run(5, 4, "日本", true);
        assert_eq!(segments(&r, Some(7)), vec![seg(5, 0, 3, None, false), seg(7, 3, 6, None, true)]);
        let r = run(0, 4, "abcd", false);
        assert_eq!(
            segments(&r, Some(1)),
            vec![seg(0, 0, 1, None, false), seg(1, 1, 2, None, true), seg(2, 2, 4, None, false)]
        );
    }
}

#[cfg(test)]
mod match_tests {
    use super::*;

    #[test]
    fn a_match_is_cut_to_the_rows_on_screen() {
        let m = Match { start_row: 9, start_col: 7, end_row: 11, end_col: 2 };
        assert_eq!(match_spans(&m, 10, 5, 10), [(0, 0, 10), (1, 0, 2)]);
        assert_eq!(match_spans(&m, 9, 1, 10), [(0, 7, 10)]);
        assert!(match_spans(&m, 12, 5, 10).is_empty());
    }
}
