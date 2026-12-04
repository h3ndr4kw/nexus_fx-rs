//! Box-drawing (U+2500–257F) and block-element (U+2580–259F) characters as
//! geometry sized to the terminal cell, ported from the Dart
//! `packages/xterm/lib/src/ui/box_drawing.dart`.
//!
//! Font glyphs for these characters assume a line height of 1.0, so with extra
//! line spacing they leave gaps between rows. Drawing them as rectangles that
//! fill the cell keeps borders and block art continuous.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeF {
    pub width: f32,
    pub height: f32,
}

/// Edges in pixels: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoxShape {
    /// A filled rectangle; `alpha` scales the foreground alpha (shades).
    Rect { rect: RectF, alpha: f32 },
    /// A rounded corner stroked `width` wide: a line from `from` to
    /// `curve_start`, a quadratic curve through `control` to `curve_end`,
    /// then a line to `to`.
    Rounded { from: PointF, curve_start: PointF, control: PointF, curve_end: PointF, to: PointF, width: f32 },
}

/// The shapes for `c` in a cell at the origin, or `None` to use the font glyph.
/// The painter uses [`box_glyph_at`]; this form keeps the tests readable.
#[cfg(test)]
pub fn box_glyph(c: char, cell: SizeF) -> Option<Vec<BoxShape>> {
    box_glyph_at(c, PointF { x: 0.0, y: 0.0 }, cell)
}

/// Like [`box_glyph`] for a cell at `o`; centre lines snap to whole pixels in
/// absolute coordinates like the Dart painter.
pub fn box_glyph_at(c: char, o: PointF, cell: SizeF) -> Option<Vec<BoxShape>> {
    let code = c as u32;
    if !(0x2500..=0x259F).contains(&code) {
        return None;
    }
    if code >= 0x2580 {
        return Some(block(code, o, cell));
    }
    if (0x256D..=0x2570).contains(&code) {
        return Some(vec![rounded(code, o, cell)]);
    }
    line_spec(code).map(|spec| lines(spec, o, cell))
}

/// Whether `c` is drawn as geometry rather than with the font.
pub fn handles(c: char) -> bool {
    let code = c as u32;
    (0x2580..=0x259F).contains(&code) || (0x256D..=0x2570).contains(&code) || line_spec(code).is_some()
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> BoxShape {
    BoxShape::Rect { rect: RectF { l, t, r, b }, alpha: 1.0 }
}

// ---------------------------------------------------------------------------
// Block elements

const UL: u8 = 1;
const UR: u8 = 2;
const LL: u8 = 4;
const LR: u8 = 8;

/// ▖ ▗ ▘ ▙ ▚ ▛ ▜ ▝ ▞ ▟
const QUADRANTS: [u8; 10] =
    [LL, LR, UL, UL | LL | LR, UL | LR, UL | UR | LL, UL | UR | LR, UR, UR | LL, UR | LL | LR];

fn block(code: u32, o: PointF, cell: SizeF) -> Vec<BoxShape> {
    let (w, h) = (cell.width, cell.height);
    let f = |l: f32, t: f32, r: f32, b: f32| rect(o.x + l, o.y + t, o.x + r, o.y + b);
    match code {
        0x2580 => vec![f(0.0, 0.0, w, h / 2.0)],
        0x2581..=0x2588 => {
            let n = (code - 0x2580) as f32;
            vec![f(0.0, h - h * n / 8.0, w, h)]
        }
        0x2589..=0x258F => {
            let n = (0x2590 - code) as f32;
            vec![f(0.0, 0.0, w * n / 8.0, h)]
        }
        0x2590 => vec![f(w / 2.0, 0.0, w, h)],
        0x2591..=0x2593 => {
            let alpha = (code - 0x2590) as f32 * 0.25;
            vec![BoxShape::Rect { rect: RectF { l: o.x, t: o.y, r: o.x + w, b: o.y + h }, alpha }]
        }
        0x2594 => vec![f(0.0, 0.0, w, h / 8.0)],
        0x2595 => vec![f(w - w / 8.0, 0.0, w, h)],
        _ => {
            let q = QUADRANTS[(code - 0x2596) as usize];
            let (cx, cy) = (w / 2.0, h / 2.0);
            let mut out = Vec::with_capacity(3);
            if q & UL != 0 {
                out.push(f(0.0, 0.0, cx, cy));
            }
            if q & UR != 0 {
                out.push(f(cx, 0.0, w, cy));
            }
            if q & LL != 0 {
                out.push(f(0.0, cy, cx, h));
            }
            if q & LR != 0 {
                out.push(f(cx, cy, w, h));
            }
            out
        }
    }
}

// ---------------------------------------------------------------------------
// Lines

fn light_width(cell: SizeF) -> f32 {
    (cell.width / 8.0).round().max(1.0)
}

/// Arm weights as "URDL" digits: 0 none, 1 light, 2 heavy, 3 double.
fn line_spec(code: u32) -> Option<&'static [u8; 4]> {
    match code {
        0x2500..=0x254B => LINES_2500[(code - 0x2500) as usize],
        0x2550 => Some(b"0303"),
        0x2551 => Some(b"3030"),
        0x2574..=0x257F => Some(LINES_2574[(code - 0x2574) as usize]),
        _ => None,
    }
}

#[rustfmt::skip]
const LINES_2500: [Option<&[u8; 4]>; 76] = [
    Some(b"0101"), Some(b"0202"), Some(b"1010"), Some(b"2020"), // ─ ━ │ ┃
    None, None, None, None, None, None, None, None, // dashed: use font
    Some(b"0110"), Some(b"0210"), Some(b"0120"), Some(b"0220"), // ┌ ┍ ┎ ┏
    Some(b"0011"), Some(b"0012"), Some(b"0021"), Some(b"0022"), // ┐ ┑ ┒ ┓
    Some(b"1100"), Some(b"1200"), Some(b"2100"), Some(b"2200"), // └ ┕ ┖ ┗
    Some(b"1001"), Some(b"1002"), Some(b"2001"), Some(b"2002"), // ┘ ┙ ┚ ┛
    Some(b"1110"), Some(b"1210"), Some(b"2110"), Some(b"1120"), Some(b"2120"), Some(b"2210"), Some(b"1220"), Some(b"2220"), // ├..┣
    Some(b"1011"), Some(b"1012"), Some(b"2011"), Some(b"1021"), Some(b"2021"), Some(b"2012"), Some(b"1022"), Some(b"2022"), // ┤..┫
    Some(b"0111"), Some(b"0112"), Some(b"0211"), Some(b"0212"), Some(b"0121"), Some(b"0122"), Some(b"0221"), Some(b"0222"), // ┬..┳
    Some(b"1101"), Some(b"1102"), Some(b"1201"), Some(b"1202"), Some(b"2101"), Some(b"2102"), Some(b"2201"), Some(b"2202"), // ┴..┻
    Some(b"1111"), Some(b"1112"), Some(b"1211"), Some(b"1212"), Some(b"2111"), Some(b"1121"), Some(b"2121"), Some(b"2112"), // ┼..╃
    Some(b"2211"), Some(b"1122"), Some(b"1221"), Some(b"2212"), Some(b"1222"), Some(b"2122"), Some(b"2221"), Some(b"2222"), // ╄..╋
];

#[rustfmt::skip]
const LINES_2574: [&[u8; 4]; 12] = [
    b"0001", b"1000", b"0100", b"0010", // ╴ ╵ ╶ ╷
    b"0002", b"2000", b"0200", b"0020", // ╸ ╹ ╺ ╻
    b"0201", b"1020", b"0102", b"2010", // ╼ ╽ ╾ ╿
];

fn lines(spec: &[u8; 4], o: PointF, cell: SizeF) -> Vec<BoxShape> {
    let light = light_width(cell);
    let thickness = |weight: u8| match weight {
        1 => light,
        2 => light * 2.0,
        3 => light * 3.0,
        _ => 0.0,
    };
    let [up, right, down, left] = spec.map(|d| d - b'0');
    let (w, h) = (cell.width, cell.height);
    let cx = (o.x + w / 2.0).floor();
    let cy = (o.y + h / 2.0).floor();

    // Arms reach past the centre by half the widest perpendicular stroke so
    // corners and junctions close without notches.
    let v_max = thickness(up.max(down));
    let h_max = thickness(left.max(right));
    let reach_h = if v_max == 0.0 { (light / 2.0).ceil() } else { (v_max / 2.0).ceil() };
    let reach_v = if h_max == 0.0 { (light / 2.0).ceil() } else { (h_max / 2.0).ceil() };

    let mut out = Vec::with_capacity(8);
    let h_arm = |out: &mut Vec<BoxShape>, weight: u8, x0: f32, x1: f32| {
        if weight == 0 {
            return;
        }
        let t = thickness(weight);
        let y = cy - (t / 2.0).floor();
        if weight == 3 {
            out.push(rect(x0, y, x1, y + light));
            out.push(rect(x0, y + t - light, x1, y + t));
        } else {
            out.push(rect(x0, y, x1, y + t));
        }
    };
    let v_arm = |out: &mut Vec<BoxShape>, weight: u8, y0: f32, y1: f32| {
        if weight == 0 {
            return;
        }
        let t = thickness(weight);
        let x = cx - (t / 2.0).floor();
        if weight == 3 {
            out.push(rect(x, y0, x + light, y1));
            out.push(rect(x + t - light, y0, x + t, y1));
        } else {
            out.push(rect(x, y0, x + t, y1));
        }
    };
    // The +1 on the right edge mirrors the cell background overdraw and hides
    // the sub-pixel seam between fractional-width cells.
    h_arm(&mut out, left, o.x, cx + reach_h);
    h_arm(&mut out, right, cx - reach_h, o.x + w + 1.0);
    v_arm(&mut out, up, o.y, cy + reach_v);
    v_arm(&mut out, down, cy - reach_v, o.y + h);
    out
}

fn rounded(code: u32, o: PointF, cell: SizeF) -> BoxShape {
    let t = light_width(cell);
    let (w, h) = (cell.width, cell.height);
    // Same centre line as the straight segments drawn by `lines`.
    let inset = t / 2.0 - (t / 2.0).floor();
    let cx = (o.x + w / 2.0).floor() + inset;
    let cy = (o.y + h / 2.0).floor() + inset;
    let r = w / 2.0;
    let p = |x: f32, y: f32| PointF { x, y };
    // ╭ and ╰ reach right, ╭ and ╮ reach down.
    let (from_x, start_x) = if matches!(code, 0x256D | 0x2570) { (o.x + w + 1.0, cx + r) } else { (o.x, cx - r) };
    let (end_y, to_y) = if matches!(code, 0x256D | 0x256E) { (cy + r, o.y + h) } else { (cy - r, o.y) };
    BoxShape::Rounded {
        from: p(from_x, cy),
        curve_start: p(start_x, cy),
        control: p(cx, cy),
        curve_end: p(cx, end_y),
        to: p(cx, to_y),
        width: t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Dart test font: size 15, height 1.25 -> 19 px rows; ~9 px cells.
    const CELL: SizeF = SizeF { width: 9.0, height: 19.0 };

    fn rects(c: char) -> Vec<RectF> {
        box_glyph(c, CELL)
            .unwrap_or_else(|| panic!("{c} not handled"))
            .into_iter()
            .map(|s| match s {
                BoxShape::Rect { rect, .. } => rect,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }
    fn r(l: f32, t: f32, r: f32, b: f32) -> RectF {
        RectF { l, t, r, b }
    }

    #[test]
    fn light_horizontal_spans_the_cell_on_the_centre_row() {
        // light = round(9/8) = 1; cx = floor(4.5) = 4, cy = floor(9.5) = 9; arms
        // reach 1 px past the centre, the right arm 1 px past the cell.
        assert_eq!(rects('─'), vec![r(0.0, 9.0, 5.0, 10.0), r(3.0, 9.0, 10.0, 10.0)]);
    }

    #[test]
    fn light_vertical_runs_top_to_bottom_without_gaps() {
        assert_eq!(rects('│'), vec![r(4.0, 0.0, 5.0, 10.0), r(4.0, 8.0, 5.0, 19.0)]);
    }

    #[test]
    fn corner_closes_at_the_centre() {
        // ┌: right and down arms.
        assert_eq!(rects('┌'), vec![r(3.0, 9.0, 10.0, 10.0), r(4.0, 8.0, 5.0, 19.0)]);
    }

    #[test]
    fn cross_has_four_arms() {
        assert_eq!(rects('┼').len(), 4);
    }

    #[test]
    fn double_horizontal_is_two_light_strokes() {
        // weight 3 -> t = 3, y = 9 - 1 = 8: strokes at rows 8 and 10.
        assert_eq!(
            rects('═'),
            vec![r(0.0, 8.0, 5.0, 9.0), r(0.0, 10.0, 5.0, 11.0), r(3.0, 8.0, 10.0, 9.0), r(3.0, 10.0, 10.0, 11.0)]
        );
    }

    #[test]
    fn rounded_corner_is_a_stroked_curve() {
        let shapes = box_glyph('╭', CELL).unwrap();
        assert_eq!(
            shapes,
            vec![BoxShape::Rounded {
                from: PointF { x: 10.0, y: 9.5 },
                curve_start: PointF { x: 9.0, y: 9.5 },
                control: PointF { x: 4.5, y: 9.5 },
                curve_end: PointF { x: 4.5, y: 14.0 },
                to: PointF { x: 4.5, y: 19.0 },
                width: 1.0,
            }]
        );
    }

    #[test]
    fn full_block_fills_the_whole_cell() {
        assert_eq!(rects('█'), vec![r(0.0, 0.0, 9.0, 19.0)]);
    }

    #[test]
    fn upper_half_block_stops_at_half_height() {
        assert_eq!(rects('▀'), vec![r(0.0, 0.0, 9.0, 9.5)]);
        assert_eq!(rects('▐'), vec![r(4.5, 0.0, 9.0, 19.0)]);
        assert_eq!(rects('▄'), vec![r(0.0, 9.5, 9.0, 19.0)]);
    }

    #[test]
    fn light_shade_is_a_quarter_alpha_fill() {
        assert_eq!(box_glyph('░', CELL), Some(vec![BoxShape::Rect { rect: r(0.0, 0.0, 9.0, 19.0), alpha: 0.25 }]));
        assert_eq!(box_glyph('▓', CELL), Some(vec![BoxShape::Rect { rect: r(0.0, 0.0, 9.0, 19.0), alpha: 0.75 }]));
    }

    #[test]
    fn quadrants_fill_half_cell_corners() {
        assert_eq!(rects('▚'), vec![r(0.0, 0.0, 4.5, 9.5), r(4.5, 9.5, 9.0, 19.0)]);
    }

    #[test]
    fn dashed_lines_and_text_use_the_font() {
        assert_eq!(box_glyph('┄', CELL), None);
        assert_eq!(box_glyph('╔', CELL), None, "Dart only draws ═ and ║ of the doubles");
        assert_eq!(box_glyph('a', CELL), None);
    }

    #[test]
    fn snapping_uses_absolute_coordinates() {
        // Cell at x = 9.5: centre floor(9.5 + 4.5) = 14.
        let s = box_glyph_at('│', PointF { x: 9.5, y: 0.0 }, CELL).unwrap();
        assert_eq!(s[0], BoxShape::Rect { rect: r(14.0, 0.0, 15.0, 10.0), alpha: 1.0 });
    }
}
