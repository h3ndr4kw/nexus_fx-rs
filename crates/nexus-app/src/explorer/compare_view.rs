//! The side-by-side compare dialog (`FileExplorerCompareDialog`, commit
//! eec7d17), modelled on VS Code's diff editor: removed lines red on the
//! left, added lines green on the right, changed characters highlighted
//! inside paired lines, stripes where a side has no line. `F7` /
//! `Shift+F7` (or `Alt+Down` / `Alt+Up`) step through the changes.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Render, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div,
    pattern_slash, prelude::FluentBuilder, px, svg,
};
use nexus_core::files::diff::{DiffLine, DiffRow, RowKind, TextDiff, compute_text_diff};

use crate::assets::IconName;
use crate::explorer::view::MONO;
use crate::shell::title_bar::dart_tooltip;
use crate::terminal::view::WHEEL_PX_PER_LINE;
use crate::theme::Theme;
use crate::theme::palette::Rgba8;
use crate::widgets::app_dialog::{AppDialogSpec, dialog_shell};
use crate::widgets::dialog::{ModalOptions, open_modal_with};

// VS Code dark diff colours, line and character strengths (`_Diff`).
const REMOVED_LINE: Rgba8 = Rgba8 { r: 0xFF, g: 0x00, b: 0x00, a: 0x33 };
const REMOVED_TEXT: Rgba8 = Rgba8 { r: 0xFF, g: 0x3B, b: 0x3B, a: 0x66 };
const ADDED_LINE: Rgba8 = Rgba8 { r: 0x9B, g: 0xB9, b: 0x55, a: 0x33 };
const ADDED_TEXT: Rgba8 = Rgba8 { r: 0x9C, g: 0xCC, b: 0x2C, a: 0x66 };
const REMOVED_MARK: Rgba8 = Rgba8 { r: 0xE0, g: 0x6C, b: 0x75, a: 0xFF };
const ADDED_MARK: Rgba8 = Rgba8 { r: 0x98, g: 0xC3, b: 0x79, a: 0xFF };
const FILLER: Rgba8 = Rgba8 { r: 0x15, g: 0x17, b: 0x1C, a: 0xFF };
const FILLER_STRIPE: Rgba8 = Rgba8 { r: 0x1F, g: 0x22, b: 0x2A, a: 0xFF };
const GUTTER_TEXT: Rgba8 = Rgba8 { r: 0x6E, g: 0x76, b: 0x81, a: 0xFF };

const FONT_SIZE: f32 = 12.0;
const ROW_HEIGHT: f32 = 19.0;
/// A character of Courier New at 12 px (0.6 em).
const CHAR_WIDTH: f32 = 7.2;
const MAX_DISPLAY_CHARS: usize = 5000;
const RULER_WIDTH: f32 = 14.0;

/// One file in a compare: `name` heads the dialog, `location` (node and
/// full path) labels its column.
#[derive(Clone)]
pub(crate) struct CompareSource {
    pub name: String,
    pub location: String,
    pub text: Arc<String>,
}

/// Where the body was drawn last: width, height and top edge.
#[derive(Clone, Copy, Default)]
struct Measured {
    width: f32,
    height: f32,
    top: f32,
}

pub(crate) struct CompareDialog {
    left: CompareSource,
    right: CompareSource,
    ignore_whitespace: bool,
    /// The files are byte for byte the same (the text is read as UTF-8 and
    /// bytes outside it all read alike).
    bytes_equal: bool,
    result: Option<Arc<TextDiff>>,
    /// Widest line number and line (in characters) of each side, once.
    dims: [usize; 4],
    error: Option<SharedString>,
    current: Option<usize>,
    /// Which computation counts: an answer of an older one is dropped.
    token: u64,
    top: f32,
    hx: f32,
    /// A row to bring into view as soon as the body has a size.
    pending_row: Option<usize>,
    measured: Rc<Cell<Measured>>,
    focus: FocusHandle,
}

impl CompareDialog {
    fn compute(&mut self, cx: &mut Context<Self>) {
        self.token += 1;
        let token = self.token;
        self.result = None;
        self.error = None;
        self.current = None;
        self.top = 0.0;
        self.hx = 0.0;
        self.pending_row = None;
        self.dims = [0; 4];
        let (left, right, ignore) = (self.left.text.clone(), self.right.text.clone(), self.ignore_whitespace);
        cx.spawn(async move |this, cx| {
            let diff = cx.background_spawn(async move { compute_text_diff(&left, &right, ignore, 4, 5000) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.token != token {
                    return;
                }
                let any = !diff.hunks.is_empty();
                let (lm, lc) = widest(&diff.rows, |r| r.left.as_ref());
                let (rm, rc) = widest(&diff.rows, |r| r.right.as_ref());
                this.dims = [lm, lc, rm, rc];
                this.result = Some(Arc::new(diff));
                // Like VS Code, open on the first change.
                if any {
                    this.go_to(0);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn hunk_count(&self) -> usize {
        self.result.as_ref().map(|r| r.hunks.len()).unwrap_or(0)
    }

    fn go_to(&mut self, hunk: usize) {
        let Some(result) = &self.result else { return };
        if result.hunks.is_empty() {
            return;
        }
        let at = hunk % result.hunks.len();
        self.current = Some(at);
        self.pending_row = Some(result.hunks[at].start_row);
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        self.go_to(self.current.map(|c| c + 1).unwrap_or(0));
        cx.notify();
    }

    fn previous(&mut self, cx: &mut Context<Self>) {
        let n = self.hunk_count();
        if n == 0 {
            return;
        }
        self.go_to(match self.current {
            Some(c) if c > 0 => c - 1,
            _ => n - 1,
        });
        cx.notify();
    }

    fn swap(&mut self, cx: &mut Context<Self>) {
        std::mem::swap(&mut self.left, &mut self.right);
        self.compute(cx);
    }

    fn toggle_whitespace(&mut self, cx: &mut Context<Self>) {
        self.ignore_whitespace = !self.ignore_whitespace;
        self.compute(cx);
    }

    fn jump_to_row(&mut self, row: usize) {
        self.pending_row = Some(row);
    }

    #[cfg(test)]
    pub(crate) fn ready(&self) -> bool {
        self.result.is_some() || self.error.is_some()
    }

    #[cfg(test)]
    pub(crate) fn hunks(&self) -> usize {
        self.hunk_count()
    }

    #[cfg(test)]
    pub(crate) fn current_hunk(&self) -> Option<usize> {
        self.current
    }

    #[cfg(test)]
    pub(crate) fn left_name(&self) -> String {
        self.left.name.clone()
    }

    #[cfg(test)]
    pub(crate) fn ignoring(&self) -> bool {
        self.ignore_whitespace
    }

    #[cfg(test)]
    pub(crate) fn identical(&self) -> Option<bool> {
        self.result.as_ref().map(|r| r.identical())
    }

    #[cfg(test)]
    pub(crate) fn step_for_test(&mut self, forward: bool, cx: &mut Context<Self>) {
        if forward { self.next(cx) } else { self.previous(cx) }
    }

    #[cfg(test)]
    pub(crate) fn swap_for_test(&mut self, cx: &mut Context<Self>) {
        self.swap(cx);
    }

    #[cfg(test)]
    pub(crate) fn toggle_for_test(&mut self, cx: &mut Context<Self>) {
        self.toggle_whitespace(cx);
    }
}

/// `text[start..end]` in characters.
fn slice(text: &str, start: usize, end: usize) -> String {
    text.chars().skip(start).take(end.saturating_sub(start)).collect()
}

fn line_color(kind: RowKind, left: bool) -> Option<Rgba8> {
    match kind {
        RowKind::Unchanged => None,
        RowKind::Removed => left.then_some(REMOVED_LINE),
        RowKind::Added => (!left).then_some(ADDED_LINE),
        RowKind::Modified => Some(if left { REMOVED_LINE } else { ADDED_LINE }),
    }
}

/// Diagonal stripes where a side has no line, as in VS Code.
fn filler() -> gpui::Div {
    div()
        .flex_1()
        .h(px(ROW_HEIGHT))
        .relative()
        .bg(FILLER.hsla())
        .child(div().absolute().inset_0().bg(pattern_slash(FILLER_STRIPE.hsla(), 1.5, 8.0)))
}

fn gutter(row: &DiffRow, left: bool, width: f32) -> AnyElement {
    let Some(line) = (if left { &row.left } else { &row.right }) else {
        return filler().w(px(width)).flex_none().into_any_element();
    };
    let changed = row.kind != RowKind::Unchanged;
    let mark = if !changed {
        ""
    } else if left {
        "\u{2212}"
    } else {
        "+"
    };
    div()
        .w(px(width))
        .flex_none()
        .h(px(ROW_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .pr(px(4.0))
        .when_some(line_color(row.kind, left), |d, c| d.bg(c.hsla()))
        .text_color(GUTTER_TEXT.hsla())
        .child(div().flex_1().text_right().child(line.line_number.to_string()))
        .child(div().w(px(14.0)).flex_none().text_center().text_color((if left { REMOVED_MARK } else { ADDED_MARK }).hsla()).child(mark))
        .into_any_element()
}

fn text_cell(row: &DiffRow, left: bool, hx: f32, ink: Rgba8, muted: Rgba8) -> AnyElement {
    let Some(line) = (if left { &row.left } else { &row.right }) else {
        return filler().into_any_element();
    };
    let total = line.text.chars().count();
    let clipped = total > MAX_DISPLAY_CHARS;
    let text: String = if clipped { line.text.chars().take(MAX_DISPLAY_CHARS).collect() } else { line.text.clone() };
    let shown = text.chars().count();

    let mut parts: Vec<AnyElement> = Vec::new();
    if row.kind == RowKind::Modified && !line.changes.is_empty() {
        let highlight = if left { REMOVED_TEXT } else { ADDED_TEXT };
        let mut pos = 0;
        for c in &line.changes {
            let (start, end) = (c.start.min(shown), c.end.min(shown));
            if start > pos {
                parts.push(div().child(slice(&text, pos, start)).into_any_element());
            }
            if end > start {
                parts.push(div().bg(highlight.hsla()).child(slice(&text, start, end)).into_any_element());
            }
            pos = pos.max(end);
        }
        if pos < shown {
            parts.push(div().child(slice(&text, pos, shown)).into_any_element());
        }
    } else {
        parts.push(div().child(text).into_any_element());
    }
    if clipped {
        parts.push(
            div()
                .text_color(muted.hsla())
                .italic()
                .child(format!("  \u{2026} {} more characters", total - MAX_DISPLAY_CHARS))
                .into_any_element(),
        );
    }
    div()
        .flex_1()
        .min_w_0()
        .h(px(ROW_HEIGHT))
        .overflow_hidden()
        .pl(px(8.0))
        .when_some(line_color(row.kind, left), |d, c| d.bg(c.hsla()))
        .text_color(ink.hsla())
        .child(div().relative().left(px(-hx)).h(px(ROW_HEIGHT)).flex().flex_row().flex_none().whitespace_nowrap().items_center().children(parts))
        .into_any_element()
}

fn widest(rows: &[DiffRow], pick: impl Fn(&DiffRow) -> Option<&DiffLine>) -> (usize, usize) {
    let (mut max_line, mut max_chars) = (0, 0);
    for row in rows {
        if let Some(line) = pick(row) {
            max_line = max_line.max(line.line_number);
            max_chars = max_chars.max(line.text.chars().count().min(MAX_DISPLAY_CHARS + 1));
        }
    }
    (max_line, max_chars)
}

impl Render for CompareDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let (secondary, muted, ink) = (p.text, p.muted(), p.primary_text());
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let width = (vw - 32.0).max(600.0);
        let height = (vh - 32.0).max(400.0);
        let measured = self.measured.get();

        // ---- scroll position ----
        let rows_total = self.result.as_ref().map(|r| r.rows.len()).unwrap_or(0);
        let content = rows_total as f32 * ROW_HEIGHT;
        let max_top = (content - measured.height).max(0.0);
        if let Some(row) = self.pending_row.take_if(|_| measured.height > 0.0) {
            self.top = row as f32 * ROW_HEIGHT - measured.height / 3.0;
        }
        self.top = self.top.clamp(0.0, max_top);

        // ---- toolbar ----
        let hunks = self.hunk_count();
        let mut summary: Vec<AnyElement> = Vec::new();
        let plain = |text: String, color: Rgba8| div().text_color(color.hsla()).child(text).into_any_element();
        if let Some(error) = &self.error {
            summary.push(plain(format!("Compare failed: {error}"), p.error));
        } else if let Some(r) = &self.result {
            if r.identical() {
                let text = if r.text_equal && !self.bytes_equal {
                    "No differences in the text (the bytes differ outside UTF-8)"
                } else if r.text_equal {
                    "No differences"
                } else if self.ignore_whitespace {
                    "No differences (ignoring whitespace and line endings)"
                } else {
                    "No differences (line endings or final newline differ)"
                };
                summary.push(plain(text.into(), secondary));
            } else {
                summary.push(plain(format!("{hunks} change{}", if hunks == 1 { "" } else { "s" }), secondary));
                if let Some(c) = self.current {
                    summary.push(plain(format!("  \u{b7}  {} of {hunks}", c + 1), secondary));
                }
                summary.push(plain("    ".into(), secondary));
                summary.push(plain(format!("+{}", r.added_lines), ADDED_MARK));
                summary.push(plain("  ".into(), secondary));
                summary.push(plain(format!("\u{2212}{}", r.removed_lines), REMOVED_MARK));
            }
            if r.timed_out {
                summary.push(plain("    (diff took too long; showing a coarse result)".into(), p.warning));
            }
        } else {
            summary.push(plain("Comparing\u{2026}".into(), secondary));
        }

        let tool = |id: &'static str, glyph: IconName, tip: &'static str, enabled: bool, run: fn(&mut CompareDialog, &mut Context<CompareDialog>)| {
            let color = if enabled { secondary } else { muted.with_alpha(0.4) };
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .size(px(32.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(16.0))
                .when(enabled, |d| {
                    d.cursor_pointer().hover(|h| h.bg(secondary.with_alpha(0.08).hsla())).on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
                })
                .tooltip(dart_tooltip(tip))
                .child(svg().path(glyph.path()).size(px(18.0)).text_color(color.hsla()))
        };
        let ignore_icon = if self.ignore_whitespace { IconName::CheckBox } else { IconName::CheckBoxOutlineBlank };
        let ignore_color = if self.ignore_whitespace { p.primary } else { secondary };
        let toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .pl(px(16.0))
            .pr(px(10.0))
            .py(px(6.0))
            .child(
                div()
                    .id("compare-summary")
                    .debug_selector(|| "compare-summary".to_string())
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .flex()
                    .flex_row()
                    .text_size(px(12.0))
                    .children(summary),
            )
            .child(
                div()
                    .id("compare-ignore")
                    .debug_selector(|| "compare-ignore".to_string())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .h(px(36.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|h| h.bg(secondary.with_alpha(0.08).hsla()))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_whitespace(cx)))
                    .child(svg().path(ignore_icon.path()).size(px(16.0)).text_color(ignore_color.hsla()))
                    .child(div().text_size(px(12.0)).text_color(secondary.hsla()).child("Ignore whitespace")),
            )
            .child(div().w(px(4.0)))
            .child(tool("compare-swap", IconName::SwapHoriz, "Swap Sides", true, |d, cx| d.swap(cx)))
            .child(tool("compare-prev", IconName::ArrowUpward, "Previous Change (Shift+F7)", hunks > 0, |d, cx| d.previous(cx)))
            .child(tool("compare-next", IconName::ArrowDownward, "Next Change (F7)", hunks > 0, |d, cx| d.next(cx)));

        // ---- locations ----
        let eols = self.result.as_ref().map(|r| (r.left_eol, r.right_eol)).unwrap_or((None, None));
        let location = |source: &CompareSource, eol: Option<&'static str>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .px(px(12.0))
                .py(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO)
                        .text_size(px(11.0))
                        .text_color(secondary.hsla())
                        .child(source.location.clone()),
                )
                .when_some(eol, |d, eol| d.child(div().ml(px(8.0)).text_size(px(10.0)).text_color(muted.hsla()).child(eol)))
        };
        let line = || div().h(px(1.0)).w_full().flex_none().bg(p.border_subtle().hsla());
        let locations = div()
            .flex()
            .flex_row()
            .items_center()
            .child(location(&self.left, eols.0))
            .child(div().w(px(1.0)).h(px(24.0)).bg(p.border_subtle().hsla()))
            .child(location(&self.right, eols.1))
            .child(div().w(px(RULER_WIDTH)));

        // ---- body ----
        let editor = p.surface_secondary();
        let measure = self.measured.clone();
        let entity = cx.entity_id();
        let sizer = canvas(
            move |bounds, _, cx| {
                let now = Measured { width: f32::from(bounds.size.width), height: f32::from(bounds.size.height), top: f32::from(bounds.origin.y) };
                let before = measure.get();
                if now.width != before.width || now.height != before.height || now.top != before.top {
                    measure.set(now);
                    cx.defer(move |cx| cx.notify(entity));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let mut body = div()
            .id("compare-body")
            .debug_selector(|| "compare-body".to_string())
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_row()
            .overflow_hidden()
            .bg(editor.hsla())
            .font_family(MONO)
            .text_size(px(FONT_SIZE))
            .child(sizer)
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let (dx, dy) = match e.delta {
                    ScrollDelta::Lines(d) => (-d.x * WHEEL_PX_PER_LINE, -d.y * WHEEL_PX_PER_LINE),
                    ScrollDelta::Pixels(d) => (-f32::from(d.x), -f32::from(d.y)),
                };
                if e.modifiers.shift {
                    this.hx = (this.hx + dy + dx).max(0.0);
                } else {
                    this.top = (this.top + dy).max(0.0);
                    this.hx = (this.hx + dx).max(0.0);
                }
                cx.notify();
            }));

        if let Some(error) = &self.error {
            let _ = error;
            body = body.items_center().justify_center().child(svg().path(IconName::ErrorOutline.path()).size(px(24.0)).text_color(p.error.hsla()));
        } else if let Some(result) = self.result.clone() {
            let rows = &result.rows;
            let [left_max, left_chars, right_max, right_chars] = self.dims;
            let gutter_width = |max: usize| (3usize.max(max.to_string().len()) as f32) * CHAR_WIDTH + 28.0;
            let (lg, rg) = (gutter_width(left_max), gutter_width(right_max));
            let side_width = ((measured.width - RULER_WIDTH - 1.0) / 2.0).max(0.0);
            let max_hx = ((left_chars.max(right_chars) as f32) * CHAR_WIDTH + 32.0 - (side_width - lg.min(rg) - 8.0)).max(0.0);
            self.hx = self.hx.clamp(0.0, max_hx);
            let hx = self.hx;

            let first = (self.top / ROW_HEIGHT).floor() as usize;
            let fit = (measured.height / ROW_HEIGHT).ceil() as usize + 1;
            let last = (first + fit).min(rows.len());
            let shift = self.top - first as f32 * ROW_HEIGHT;
            let side = |is_left: bool, gw: f32| {
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .relative()
                    .overflow_hidden()
                    .child(div().absolute().left_0().right_0().top(px(-shift)).flex().flex_col().children((first..last).map(|i| {
                        div()
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .flex_row()
                            .child(gutter(&rows[i], is_left, gw))
                            .child(text_cell(&rows[i], is_left, hx, ink, muted))
                    })))
            };
            body = body
                .child(side(true, lg))
                .child(div().w(px(1.0)).h_full().flex_none().bg(p.border_subtle().hsla()))
                .child(side(false, rg))
                .child(self.ruler(&result, measured, cx));
        } else {
            body = body.items_center().justify_center().child(svg().path(IconName::Sync.path()).size(px(22.0)).text_color(muted.hsla()));
        }

        let spec = AppDialogSpec { title: format!("{} \u{2194} {}", self.left.name, self.right.name).into(), icon: IconName::CompareArrows, danger: false, width };
        let content = div().flex().flex_col().h(px(height - 100.0)).child(toolbar).child(line()).child(locations).child(line()).child(body);
        let card = dialog_shell(spec, content, Vec::new(), None, cx).track_focus(&self.focus).on_key_down(cx.listener(
            |this, e: &KeyDownEvent, _, cx| {
                let key = e.keystroke.key.as_str();
                let m = e.keystroke.modifiers;
                if key == "f7" && !m.control && !m.alt {
                    if m.shift { this.previous(cx) } else { this.next(cx) }
                    cx.stop_propagation();
                } else if m.alt && !m.control && !m.shift && key == "down" {
                    this.next(cx);
                    cx.stop_propagation();
                } else if m.alt && !m.control && !m.shift && key == "up" {
                    this.previous(cx);
                    cx.stop_propagation();
                }
            },
        ));
        div().size_full().p(px(16.0)).flex().items_center().justify_center().child(card)
    }
}

impl CompareDialog {
    /// The strip right of the panes marking every change over the whole
    /// file, with the visible window outlined; click or drag to jump.
    fn ruler(&self, result: &Arc<TextDiff>, measured: Measured, cx: &mut Context<Self>) -> AnyElement {
        let total = result.rows.len();
        let height = measured.height;
        let origin = measured.top;
        let scale = if total == 0 { 0.0 } else { height / total as f32 };
        let half = RULER_WIDTH / 2.0;
        let mut strip = div()
            .id("compare-ruler")
            .debug_selector(|| "compare-ruler".to_string())
            .w(px(RULER_WIDTH))
            .flex_none()
            .h_full()
            .relative()
            .bg(cx.global::<Theme>().palette().surface.hsla());
        // One mark per run of pixels, however many hunks there are.
        let pixels = height.ceil().max(0.0) as usize;
        let (mut has_left, mut has_right) = (vec![false; pixels], vec![false; pixels]);
        for hunk in &result.hunks {
            let first = (hunk.start_row as f32 * scale) as usize;
            let last = (((hunk.end_row - hunk.start_row) as f32 * scale).max(2.0) as usize + first).min(pixels);
            let rows = &result.rows[hunk.start_row..hunk.end_row];
            let (l, r) = (rows.iter().any(|r| r.left.is_some()), rows.iter().any(|r| r.right.is_some()));
            for px_row in first.min(pixels)..last {
                has_left[px_row] |= l;
                has_right[px_row] |= r;
            }
        }
        for (flags, left_edge, color) in [(&has_left, 1.0, REMOVED_MARK), (&has_right, half, ADDED_MARK)] {
            let mut at = 0;
            while at < pixels {
                if !flags[at] {
                    at += 1;
                    continue;
                }
                let start = at;
                while at < pixels && flags[at] {
                    at += 1;
                }
                strip = strip.child(div().absolute().left(px(left_edge)).top(px(start as f32)).w(px(half - 1.0)).h(px((at - start) as f32)).bg(color.hsla()));
            }
        }
        let content = total as f32 * ROW_HEIGHT;
        if height > 0.0 && content > height {
            let (t, h) = (self.top / content * height, height / content * height);
            strip = strip.child(div().absolute().left_0().top(px(t)).w(px(RULER_WIDTH)).h(px(h)).bg(Rgba8 { r: 255, g: 255, b: 255, a: 0x22 }.hsla()));
        }
        let jump = move |this: &mut CompareDialog, y: f32, cx: &mut Context<CompareDialog>| {
            if total == 0 || height <= 0.0 {
                return;
            }
            let row = ((y - origin) / height * total as f32).clamp(0.0, (total - 1) as f32) as usize;
            this.jump_to_row(row);
            cx.notify();
        };
        strip
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| jump(this, f32::from(e.position.y), cx)))
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    jump(this, f32::from(e.position.y), cx);
                }
            }))
            .into_any_element()
    }
}

/// Shows `left` (original) and `right` (modified) side by side.
pub(super) fn open_compare_dialog(window: &mut Window, cx: &mut App, left: CompareSource, right: CompareSource, bytes_equal: bool) {
    let focus = cx.focus_handle();
    let first = focus.clone();
    let view = cx.new(|cx| {
        let mut dialog = CompareDialog {
            left,
            right,
            ignore_whitespace: true,
            bytes_equal,
            dims: [0; 4],
            result: None,
            error: None,
            current: None,
            token: 0,
            top: 0.0,
            hx: 0.0,
            pending_row: None,
            measured: Rc::new(Cell::new(Measured::default())),
            focus,
        };
        dialog.compute(cx);
        dialog
    });
    open_modal_with(window, cx, view, first, ModalOptions::default());
}
