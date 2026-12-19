//! The Markdown of a notebook text block drawn as elements
//! (`NotebookMarkdownView` in `lib/widgets/notebook_markdown.dart`). The
//! blocks and spans come from `nexus_core::runbook::markdown`.

use std::cell::Cell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use gpui::{AnyElement, App, Div, ElementId, FontStyle, FontWeight, Hsla, InteractiveElement, InteractiveText, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, StrikethroughStyle, Styled, StyledImage, StyledText, TextRun, UnderlineStyle, Window, div, img, prelude::FluentBuilder, px, relative, svg, MouseButton};
use nexus_core::runbook::markdown::{Align, Callout, ListItem, MdBlock, Span, SpanKind, inline, inline_bold, parse};
use nexus_core::runbook::typography::resolve_image;

use crate::assets::IconName;
use crate::theme::palette::{AppPalette, Rgba8};

/// What the renderer needs besides the text.
#[derive(Clone)]
pub struct MdTheme {
    pub palette: &'static AppPalette,
    pub text_font: SharedString,
    pub code_font: SharedString,
    /// The text size, zoom included (`theme.fontSize`).
    pub size: f32,
    pub line_height: f32,
}

type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnTask = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// The renderer's own state while it draws one block: a counter for element ids.
struct Pen<'a> {
    theme: &'a MdTheme,
    base_dir: Option<&'a Path>,
    id: SharedString,
    next: Cell<usize>,
    on_link: OnLink,
    on_task: OnTask,
}

impl Pen<'_> {
    fn element_id(&self) -> ElementId {
        let n = self.next.get();
        self.next.set(n + 1);
        (self.id.clone(), n).into()
    }
}

/// `NotebookMarkdownView`: `source` as elements. `id` keeps the element ids
/// of two blocks apart.
pub fn markdown_view(
    id: impl Into<SharedString>,
    source: &str,
    theme: &MdTheme,
    base_dir: Option<&Path>,
    on_link: impl Fn(&str, &mut Window, &mut App) + 'static,
    on_task: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let pen = Pen { theme, base_dir, id: id.into(), next: Cell::new(0), on_link: Rc::new(on_link), on_task: Rc::new(on_task) };
    blocks(&parse(source), &pen)
}

fn font_for(family: &SharedString, bold: bool, italic: bool) -> gpui::Font {
    let mut font = gpui::font(family.clone());
    if bold {
        font.weight = FontWeight::BOLD;
    }
    if italic {
        font.style = FontStyle::Italic;
    }
    font
}

/// The text of `spans` as one wrapping run of text, links clickable.
fn rich(pen: &Pen, spans: &[Span], color: Hsla, size: f32, bold: bool, dim_strike: bool) -> AnyElement {
    let theme = pen.theme;
    let p = theme.palette;
    let mut text = String::new();
    let mut runs: Vec<TextRun> = Vec::new();
    let mut links: Vec<(Range<usize>, String)> = Vec::new();
    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let start = text.len();
        text.push_str(&span.text);
        let code = span.kind == SpanKind::Code;
        let link = matches!(span.kind, SpanKind::Link(_));
        let family = if code { &theme.code_font } else { &theme.text_font };
        let mut run = TextRun {
            len: span.text.len(),
            font: font_for(family, span.bold || bold, span.italic),
            color,
            background_color: None,
            underline: None,
            strikethrough: (span.strike || dim_strike).then(|| StrikethroughStyle { thickness: px(1.0), color: Some(color) }),
        };
        if code {
            run.color = p.accent.hsla();
            run.background_color = Some(p.input_border.with_alpha(0.35).hsla());
        }
        if link {
            run.color = p.primary.hsla();
            run.underline = Some(UnderlineStyle { thickness: px(1.0), color: Some(p.primary.with_alpha(0.6).hsla()), wavy: false });
        }
        if let SpanKind::Link(url) = &span.kind {
            links.push((start..text.len(), url.clone()));
        }
        runs.push(run);
    }
    if text.is_empty() {
        return div().into_any_element();
    }
    let styled = StyledText::new(text).with_runs(runs);
    let inner = if links.is_empty() {
        styled.into_any_element()
    } else {
        let ranges: Vec<Range<usize>> = links.iter().map(|(r, _)| r.clone()).collect();
        let urls: Vec<String> = links.into_iter().map(|(_, u)| u).collect();
        let on_link = pen.on_link.clone();
        InteractiveText::new(pen.element_id(), styled)
            .on_click(ranges, move |index, window, cx| {
                if let Some(url) = urls.get(index) {
                    on_link(url, window, cx);
                }
            })
            .into_any_element()
    };
    div().w_full().text_size(px(size)).line_height(relative(theme.line_height)).child(inner).into_any_element()
}

fn blocks(blocks: &[MdBlock], pen: &Pen) -> AnyElement {
    let gap = pen.theme.size * 0.5;
    let mut column = div().w_full().flex().flex_col();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            column = column.child(div().h(px(gap)));
        }
        column = column.child(block_element(block, pen));
    }
    column.into_any_element()
}

fn block_element(block: &MdBlock, pen: &Pen) -> AnyElement {
    let theme = pen.theme;
    let p = theme.palette;
    let color = p.text.hsla();
    match block {
        MdBlock::Paragraph(text) => rich(pen, &inline(text), color, theme.size, false, false),
        MdBlock::HeadingLine { level, text } => {
            let size = theme.size * if *level <= 2 { 1.2 } else { 1.05 };
            rich(pen, &inline(text), color, size, true, false)
        }
        MdBlock::Image { alt, target } => image(alt, target, pen),
        MdBlock::Rule => div().w_full().h(px(theme.size)).flex().items_center().child(div().w_full().h(px(1.0)).bg(p.input_border.hsla())).into_any_element(),
        MdBlock::List(items) => list(items, pen),
        MdBlock::Quote { callout, children } => quote(*callout, children, pen),
        MdBlock::Table { header, align, rows } => table(header, align, rows, pen),
    }
}

/// Natural size, scaled down to the column and never up. A target that
/// cannot be found shows its path instead.
fn image(_alt: &str, target: &str, pen: &Pen) -> AnyElement {
    let missing = || missing_image(target, pen);
    let theme = pen.theme;
    let resolved = resolve_image(target, pen.base_dir.map(|d| d.to_string_lossy().to_string()).as_deref());
    let Some(resolved) = resolved else { return missing() };
    // No web client here: an address on the web shows the placeholder.
    // A network path (`\\host\share`) is not touched: asking Windows for it blocks the page
    // and tells that server who is reading.
    let network = resolved.starts_with("\\\\") || resolved.starts_with("//");
    if network || nexus_core::runbook::typography::is_url(&resolved) || !Path::new(&resolved).is_file() {
        return missing();
    }
    let fallback_target = target.to_string();
    let palette = theme.palette;
    let (font, size) = (theme.text_font.clone(), theme.size);
    div()
        .debug_selector({
            let key = format!("notebook_image_{target}");
            move || key
        })
        .w_full()
        .flex()
        .flex_row()
        .justify_start()
        .child(
            img(std::path::PathBuf::from(resolved))
                .max_w_full()
                .with_fallback(move || missing_box(&fallback_target, palette, &font, size)),
        )
        .into_any_element()
}

fn missing_image(target: &str, pen: &Pen) -> AnyElement {
    missing_box(target, pen.theme.palette, &pen.theme.text_font, pen.theme.size)
}

fn missing_box(target: &str, p: &'static AppPalette, font: &SharedString, size: f32) -> AnyElement {
    let color = p.dim_text(0.6).hsla();
    let key = format!("notebook_image_missing_{target}");
    div()
        .debug_selector(move || key)
        .flex()
        .flex_row()
        .items_center()
        .child(svg().path(IconName::BrokenImageOutlined.path()).size(px(size * 1.2)).flex_shrink_0().text_color(color))
        .child(
            div()
                .ml(px(size * 0.4))
                .font_family(font.clone())
                .text_size(px(size))
                .italic()
                .text_color(color)
                .child(format!("Image not found: {target}")),
        )
        .into_any_element()
}

fn list(items: &[ListItem], pen: &Pen) -> AnyElement {
    let theme = pen.theme;
    let p = theme.palette;
    let size = theme.size;
    let mut column = div().w_full().flex().flex_col();
    for item in items {
        let marker_width = if item.checked.is_some() { size * 1.7 } else { size * 1.6 };
        let marker: AnyElement = match item.checked {
            Some(checked) => {
                let line = size * theme.line_height;
                let on_task = pen.on_task.clone();
                let source_line = item.line;
                div()
                    .id(pen.element_id())
                    .debug_selector(move || format!("notebook_task_{source_line}"))
                    .cursor_pointer()
                    // The block behind does not take this press as one to select or edit.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on_task(source_line, window, cx)
                    })
                    .h(px(line))
                    .flex()
                    .items_center()
                    .child(
                        svg()
                            .path(if checked { IconName::CheckBox } else { IconName::CheckBoxOutlineBlank }.path())
                            .size(px(size * 1.25))
                            .text_color(if checked { p.success } else { p.dim_text(0.7) }.hsla()),
                    )
                    .into_any_element()
            }
            None => div()
                .w_full()
                .flex()
                .when(item.marker == "•", |d| d.justify_center())
                .when(item.marker != "•", |d| d.justify_end())
                .font_family(theme.text_font.clone())
                .text_size(px(size))
                .line_height(relative(theme.line_height))
                .text_color(p.dim_text(0.7).hsla())
                .child(item.marker.clone())
                .into_any_element(),
        };
        let done = item.checked == Some(true);
        let text_color = if done { p.dim_text(0.6) } else { p.text }.hsla();
        column = column.child(
            div()
                .w_full()
                .pl(px(item.depth as f32 * size * 1.5))
                .pb(px(size * 0.2))
                .flex()
                .flex_row()
                .items_start()
                .child(div().w(px(marker_width)).flex_shrink_0().child(marker))
                .child(div().w(px(size * 0.4)).flex_shrink_0())
                .child(div().flex_1().min_w_0().child(rich(pen, &inline(&item.text), text_color, size, false, done))),
        );
    }
    column.into_any_element()
}

fn callout_color(kind: Callout, p: &AppPalette) -> Rgba8 {
    match kind {
        Callout::Note => p.primary,
        Callout::Tip => p.success,
        Callout::Important => p.accent,
        Callout::Warning => p.warning,
        Callout::Caution => p.error,
    }
}

fn callout_icon(kind: Callout) -> IconName {
    match kind {
        Callout::Note => IconName::InfoOutline,
        Callout::Tip => IconName::LightbulbOutline,
        Callout::Important => IconName::CampaignOutlined,
        Callout::Warning => IconName::WarningAmberRounded,
        Callout::Caution => IconName::ReportOutlined,
    }
}

fn quote(callout: Option<Callout>, children: &[MdBlock], pen: &Pen) -> AnyElement {
    let theme = pen.theme;
    let p = theme.palette;
    let size = theme.size;
    let color = callout.map_or(p.dim_text(0.45), |k| callout_color(k, p));
    let mut card = div()
        .w_full()
        .flex()
        .flex_col()
        .pl(px(size * 0.8))
        .pr(px(size * 0.6))
        .pt(px(size * 0.4))
        .pb(px(size * 0.4))
        .border_l(px(3.0))
        .border_color(color.hsla());
    if let Some(kind) = callout {
        let key = format!("notebook_callout_{}", kind.key());
        card = card.debug_selector(move || key).bg(color.with_alpha(0.08).hsla()).rounded(px(4.0));
        card = card.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .pb(px(if children.is_empty() { 0.0 } else { size * 0.3 }))
                .child(svg().path(callout_icon(kind).path()).size(px(size * 1.15)).text_color(color.hsla()))
                .child(
                    div()
                        .ml(px(size * 0.4))
                        .font_family(theme.text_font.clone())
                        .text_size(px(size))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color.hsla())
                        .child(kind.label()),
                ),
        );
    }
    if !children.is_empty() {
        card = card.child(self::blocks(children, pen));
    }
    card.into_any_element()
}

fn table(header: &[String], align: &[Align], rows: &[Vec<String>], pen: &Pen) -> AnyElement {
    let theme = pen.theme;
    let p = theme.palette;
    let size = theme.size;
    let columns = rows.iter().map(Vec::len).chain([header.len()]).max().unwrap_or(0);
    let border = p.input_border.hsla();
    let cell = |text: &str, c: usize, head: bool| -> Div {
        let spans = if head { inline_bold(text) } else { inline(text) };
        let align_of = align.get(c).copied().unwrap_or(Align::Left);
        let d = div()
            .px(px(size * 0.6))
            .py(px(size * 0.3))
            .border_b_1()
            .border_color(border)
            .when(head, |d| d.bg(p.input_border.with_alpha(0.25).hsla()))
            .flex()
            .whitespace_nowrap();
        match align_of {
            Align::Left => d.justify_start(),
            Align::Center => d.justify_center(),
            Align::Right => d.justify_end(),
        }
        .child(rich(pen, &spans, p.text.hsla(), size, false, false))
    };
    let pad = |row: &[String], c: usize| row.get(c).map(String::as_str).unwrap_or("").to_string();
    let mut grid = div().flex().flex_row().border_1().border_color(border).debug_selector(|| "notebook_table".to_string());
    for c in 0..columns {
        let mut column = div().flex().flex_col().when(c + 1 < columns, |d| d.border_r_1().border_color(border));
        column = column.child(cell(&pad(header, c), c, true));
        for row in rows {
            column = column.child(cell(&pad(row, c), c, false));
        }
        grid = grid.child(column);
    }
    div().id(pen.element_id()).w_full().overflow_x_scroll().child(grid).into_any_element()
}
