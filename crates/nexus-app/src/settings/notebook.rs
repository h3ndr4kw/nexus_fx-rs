//! The "Notebook Typography" section (`_buildNotebookTypography`): the fonts
//! and sizes of a notebook, its column width, and a sample of them.

use gpui::{
    App, ClickEvent, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, div, px, relative,
};
use nexus_core::runbook::typography::{NotebookFont, NotebookTypography};
use nexus_core::settings::Settings;

use super::{SettingsPage, dropdown, select};
use crate::settings::controls::{note, row_label, section_title, space, text_button};
use crate::terminal::view::terminal_font_family;
use crate::theme::Theme;
use crate::theme::palette::AppPalette;
use crate::widgets::field::checkbox;
use crate::widgets::fuzzy_dropdown::FuzzyDropdown;

const SIZES: [f64; 15] = [9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 32.0, 36.0];
const LINE_HEIGHTS: [f64; 7] = [1.2, 1.3, 1.4, 1.5, 1.6, 1.8, 2.0];
/// 0 is the full width.
const MAX_WIDTHS: [f64; 5] = [0.0, 640.0, 760.0, 900.0, 1100.0];
const FONT_WIDTH: f32 = 280.0;
const SIZE_WIDTH: f32 = 100.0;

/// The list, with the value of the file in it when it is none of these.
fn with_current(options: &[f64], current: f64) -> Vec<f64> {
    let mut all = options.to_vec();
    if !all.contains(&current) {
        all.push(current);
        all.sort_by(f64::total_cmp);
    }
    all
}

fn size_label(size: &f64) -> String {
    format!("{size} pt")
}

fn line_label(height: &f64) -> String {
    format!("{height:.1}×")
}

fn width_label(width: &f64) -> String {
    if *width == 0.0 { "Full width".to_string() } else { format!("{width} px") }
}

fn font(stored: &str) -> NotebookFont {
    // A name the app does not know draws as the default does.
    NotebookFont::parse(stored).unwrap_or(NotebookFont::SegoeUi)
}

fn code_font(stored: &str) -> NotebookFont {
    NotebookFont::parse(stored).unwrap_or(NotebookFont::SameAsTerminal)
}

pub(super) struct NotebookFields {
    heading_font: Entity<FuzzyDropdown<NotebookFont>>,
    heading_size: Entity<FuzzyDropdown<f64>>,
    text_font: Entity<FuzzyDropdown<NotebookFont>>,
    text_size: Entity<FuzzyDropdown<f64>>,
    line_height: Entity<FuzzyDropdown<f64>>,
    code_font: Entity<FuzzyDropdown<NotebookFont>>,
    code_size: Entity<FuzzyDropdown<f64>>,
    max_width: Entity<FuzzyDropdown<f64>>,
}

impl NotebookFields {
    pub(super) fn new(s: &Settings, this: &WeakEntity<SettingsPage>, cx: &mut App) -> NotebookFields {
        let fonts = &NotebookFont::ALL;
        let label: fn(&NotebookFont) -> String = |f| f.label().to_string();
        NotebookFields {
            heading_font: dropdown(fonts, label, &font(&s.notebook_heading_font), this, |p, f, cx| p.save(move |s| s.notebook_heading_font = f.name().into(), cx), cx),
            heading_size: dropdown(&with_current(&SIZES, s.notebook_heading_size), size_label, &s.notebook_heading_size, this, SettingsPage::pick_heading_size, cx),
            text_font: dropdown(fonts, label, &font(&s.notebook_text_font), this, |p, f, cx| p.save(move |s| s.notebook_text_font = f.name().into(), cx), cx),
            text_size: dropdown(&with_current(&SIZES, s.notebook_text_size), size_label, &s.notebook_text_size, this, |p, v, cx| p.save(move |s| s.notebook_text_size = v, cx), cx),
            line_height: dropdown(&with_current(&LINE_HEIGHTS, s.notebook_text_line_height), line_label, &s.notebook_text_line_height, this, |p, v, cx| p.save(move |s| s.notebook_text_line_height = v, cx), cx),
            code_font: dropdown(fonts, label, &code_font(&s.notebook_code_font), this, |p, f, cx| p.save(move |s| s.notebook_code_font = f.name().into(), cx), cx),
            code_size: dropdown(&with_current(&SIZES, s.notebook_code_size), size_label, &s.notebook_code_size, this, |p, v, cx| p.save(move |s| s.notebook_code_size = v, cx), cx),
            max_width: dropdown(&with_current(&MAX_WIDTHS, s.notebook_max_width), width_label, &s.notebook_max_width, this, |p, v, cx| p.save(move |s| s.notebook_max_width = v, cx), cx),
        }
    }

    pub(super) fn sync(&self, s: &Settings, cx: &mut App) {
        let fonts = &NotebookFont::ALL;
        select(&self.heading_font, fonts, &font(&s.notebook_heading_font), cx);
        select(&self.text_font, fonts, &font(&s.notebook_text_font), cx);
        select(&self.code_font, fonts, &code_font(&s.notebook_code_font), cx);
        for (field, options, value) in [
            (&self.heading_size, &SIZES[..], s.notebook_heading_size),
            (&self.text_size, &SIZES[..], s.notebook_text_size),
            (&self.line_height, &LINE_HEIGHTS[..], s.notebook_text_line_height),
            (&self.code_size, &SIZES[..], s.notebook_code_size),
            (&self.max_width, &MAX_WIDTHS[..], s.notebook_max_width),
        ] {
            let items = with_current(options, value);
            let at = items.iter().position(|v| *v == value);
            field.update(cx, |d, cx| d.set_items(items, at, cx));
        }
    }
}

fn row(label: &'static str, selector: &'static str, first: impl IntoElement, second: Option<gpui::AnyElement>, p: &AppPalette) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(px(10.0))
        .child(row_label(label, p))
        .child(div().debug_selector(move || selector.to_string()).w(px(FONT_WIDTH)).flex_shrink_0().child(first))
        .children(second.map(|s| div().w(px(SIZE_WIDTH)).flex_shrink_0().child(s)))
}

impl SettingsPage {
    pub(crate) fn pick_heading_size(&mut self, size: f64, cx: &mut Context<Self>) {
        self.save(move |s| s.notebook_heading_size = size, cx);
    }

    /// "Render Markdown in text blocks".
    pub(crate) fn toggle_render_markdown(&mut self, cx: &mut Context<Self>) {
        let on = !self.stored.notebook_render_markdown;
        self.stored.notebook_render_markdown = on;
        self.save(move |s| s.notebook_render_markdown = on, cx);
    }

    /// "Reset to defaults": fonts, sizes, width, zoom and Markdown.
    pub(crate) fn reset_notebook_typography(&mut self, cx: &mut Context<Self>) {
        self.save(
            |s| {
                let d = Settings::default();
                s.notebook_heading_font = d.notebook_heading_font;
                s.notebook_heading_size = d.notebook_heading_size;
                s.notebook_text_font = d.notebook_text_font;
                s.notebook_text_size = d.notebook_text_size;
                s.notebook_text_line_height = d.notebook_text_line_height;
                s.notebook_code_font = d.notebook_code_font;
                s.notebook_code_size = d.notebook_code_size;
                s.notebook_max_width = d.notebook_max_width;
                s.notebook_zoom = d.notebook_zoom;
                s.notebook_render_markdown = d.notebook_render_markdown;
            },
            cx,
        );
    }

    pub(super) fn render_notebook_typography(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p_now = cx.global::<Theme>().palette();
        let s = &self.stored;
        let fields = &self.notebook;
        let this = cx.weak_entity();
        let box_this = this.clone();
        let reset = cx.weak_entity();
        let markdown = div()
            .id("settings-render-markdown-tile")
            .debug_selector(|| "settings_notebook_render_markdown".to_string())
            .py(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .cursor_pointer()
            .on_click(move |_: &ClickEvent, _, cx| {
                let _ = this.update(cx, |page, cx| page.toggle_render_markdown(cx));
            })
            .child(checkbox("settings-render-markdown-box", s.notebook_render_markdown).on_change(move |_, _, cx| {
                cx.stop_propagation();
                let _ = box_this.update(cx, |page, cx| page.toggle_render_markdown(cx));
            }))
            .child(
                div()
                    .ml(px(16.0))
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(12.0)).text_color(p_now.primary_text().hsla()).child("Render Markdown in text blocks"))
                    .child(div().text_size(px(11.0)).text_color(p_now.muted().hsla()).child(
                        "Show bold, italic, `code`, links, lists, checklists, quotes, callouts and tables formatted. Click a block to edit its source; click a checkbox to tick it.",
                    )),
            );

        // The sample, as a notebook would be drawn.
        let terminal = terminal_font_family(s.nexus_terminal_font_family, &self.installed_fonts);
        let t = NotebookTypography::from_settings(s, &terminal);
        let heading = |text: &'static str, level: usize| {
            div()
                .font_family(SharedString::from(t.heading_font.clone()))
                .text_size(px(t.heading_size as f32 * nexus_core::runbook::typography::HEADING_SCALE[level - 1] as f32))
                .text_color(if level == 1 { p.primary } else { p.accent }.hsla())
                .font_weight(FontWeight::BOLD)
                .child(text)
        };
        let preview = div()
            .debug_selector(|| "settings_notebook_preview".to_string())
            .w(px(560.0))
            .flex_shrink_0()
            .p(px(14.0))
            .bg(p.surface.hsla())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(p.input_border.hsla())
            .text_color(p.text.hsla())
            .child(heading("1. Upgrade Firmware", 1))
            .child(heading("1.1 Pre-check", 2))
            .child(
                div()
                    .font_family(SharedString::from(t.text_font.clone()))
                    .text_size(px(t.text_size as f32))
                    .line_height(relative(t.text_line_height as f32))
                    .child("Back up the running config before you start, then check free space on flash."),
            )
            .child(
                div()
                    .w_full()
                    .p(px(8.0))
                    .rounded(px(4.0))
                    .bg(p.background.hsla().opacity(0.5))
                    .border_1()
                    .border_color(p.input_border.hsla())
                    .font_family(SharedString::from(t.code_font.clone()))
                    .text_size(px(t.code_size as f32))
                    .line_height(relative(1.45))
                    .child("show version")
                    .child("dir flash: | include free"),
            );

        let zoom = if s.notebook_zoom == 1.0 { String::new() } else { format!(" (now {}%)", (s.notebook_zoom * 100.0).round()) };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(section_title("Notebook Typography", p))
            .child(space(12.0))
            .child(markdown)
            .child(row("Heading Font:", "settings_notebook_heading_font", fields.heading_font.clone(), Some(fields.heading_size.clone().into_any_element()), p))
            .child(space(10.0))
            .child(row("Text Font:", "settings_notebook_text_font", fields.text_font.clone(), Some(fields.text_size.clone().into_any_element()), p))
            .child(space(10.0))
            .child(row("Line Height:", "settings_notebook_text_line_height", fields.line_height.clone(), None, p))
            .child(space(10.0))
            .child(row("Script Cell Font:", "settings_notebook_code_font", fields.code_font.clone(), Some(fields.code_size.clone().into_any_element()), p))
            .child(space(10.0))
            .child(row("Max Content Width:", "settings_notebook_max_width", fields.max_width.clone(), None, p))
            .child(space(8.0))
            .child(div().flex().child(text_button(
                "settings_notebook_reset",
                "Reset to defaults",
                move |_, cx| {
                    let _ = reset.update(cx, |page, cx| page.reset_notebook_typography(cx));
                },
                &self.taps,
                p,
            )))
            .child(note(format!("Ctrl+= / Ctrl+- zooms an open notebook{zoom}."), p))
            .child(space(10.0))
            .child(preview)
    }
}
