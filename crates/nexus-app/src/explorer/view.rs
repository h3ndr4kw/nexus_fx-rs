//! How the File Explorer page is drawn (`file_explorer_view.dart`,
//! commit eec7d17; the sizes are Dart's).

use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollDelta, ScrollEvent, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::Input;
use nexus_core::files::{ExplorerFont, FileEntry, SortKey, crumbs};
use nexus_core::settings::TabStyle;

use crate::assets::IconName;
use crate::explorer::drop::{FileDrag, can_drop_into};
use crate::explorer::icons::entry_icon;
use crate::explorer::model::{Body, DIVIDER_WIDTH, Pane, Side, column_widths, dual_widths, idle_status, source_label, tab_label, top_for};
use crate::explorer::page::{ExplorerPage, Tone, loading_text};
use crate::nexus::tab_strip::{list_pad_left, tab_metrics, tab_width};
use crate::shell::title_bar::dart_tooltip;
use crate::terminal::view::WHEEL_PX_PER_LINE;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::tab_strip::{TabSlot, close_all_button, tab_frame, tab_slot};

/// `TabStripMetrics` of the File Explorer.
pub const STRIP_HEIGHT: f32 = 38.0;
const NEW_TAB_WIDTH: f32 = 34.0;
/// Dart's `'monospace'`, as the rest of the app draws it.
pub const MONO: &str = crate::theme::MONO;
/// The height of the header's controls.
const CONTROL: f32 = 30.0;

/// The font of names and paths: the chosen one; sans-serif is the
/// interface's.
pub fn name_font(font: ExplorerFont) -> Option<&'static str> {
    (font == ExplorerFont::Monospace).then_some(MONO)
}

fn mono(size: f32) -> Div {
    div().font_family(MONO).text_size(px(size))
}

fn icon(name: IconName, size: f32, color: Rgba8) -> gpui::Svg {
    svg().path(name.path()).size(px(size)).flex_shrink_0().text_color(color.hsla())
}

/// A bordered control of the header.
fn control(id: impl Into<gpui::ElementId>, border: Rgba8, p: &AppPalette) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(CONTROL))
        .flex()
        .flex_row()
        .items_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(border.hsla())
        .bg(p.surface.hsla())
}

impl ExplorerPage {
    fn tab_strip(&self, style: TabStyle, width_setting: i64, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let measured = self.strip_width.clone();
        let strip_width = measured.get();
        let view = cx.entity_id();
        let sizer = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if width != measured.get() {
                    measured.set(width);
                    cx.defer(move |cx| cx.notify(view));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let pad = list_pad_left(style);
        let width = tab_width(width_setting, strip_width, self.tabs.len(), pad);
        let this = cx.entity().downgrade();
        let tabs: Vec<AnyElement> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let (id, active) = (tab.id, i == self.active);
                let remote = !tab.named_for.is_local();
                let look = tab_metrics(style, active, self.hovered_tab == Some(id), p, p.background);
                let tint = match (active, remote) {
                    (true, true) => p.warning,
                    (true, false) => p.primary,
                    (false, _) => p.text.with_alpha(0.7),
                };
                let lead = if remote { IconName::CloudOutlined } else { IconName::ComputerRounded };
                let closer = this.clone();
                tab_slot(TabSlot {
                    ids: [("fe-tab", id).into(), ("fe-tab-box", id).into(), ("fe-tab-close", id).into()],
                    selectors: [format!("fe-tab-{i}"), format!("fe-tab-close-{i}")],
                    look,
                    style,
                    width,
                    lead: icon(lead, 13.0, tint).mr(px(6.0)).into_any_element(),
                    title: tab_label(&tab.named_for).into(),
                    trail: None,
                    close_tooltip: Some("Close Tab (Ctrl+W)"),
                    on_close: Rc::new(move |window, cx| {
                        let _ = closer.update(cx, |this, cx| {
                            if let Some(i) = this.tabs.iter().position(|t| t.id == id) {
                                this.close_tab(i, window, cx);
                            }
                        });
                    }),
                })
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    let next = if *hovered {
                        Some(id)
                    } else if this.hovered_tab == Some(id) {
                        None
                    } else {
                        this.hovered_tab
                    };
                    if next != this.hovered_tab {
                        this.hovered_tab = next;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| this.select_tab(i, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.tab_menu(i, e.position, window, cx);
                    }),
                )
                .into_any_element()
            })
            .collect();
        let new_tab = div()
            .debug_selector(|| "fe-new-tab".to_string())
            .id("fe-new-tab")
            .flex_shrink_0()
            .h(px(STRIP_HEIGHT))
            .w(px(NEW_TAB_WIDTH))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
            .tooltip(dart_tooltip("New File Explorer Tab (Ctrl+T)"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_for_new_tab(window, cx)))
            .child(icon(IconName::Add, 18.0, p.text.with_alpha(0.8)));
        let list = div()
            .debug_selector(|| "fe-tab-list".to_string())
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .flex()
            .flex_row()
            .items_stretch()
            .child(sizer)
            .child(
                div()
                    .id("fe-tab-scroll")
                    .flex_initial()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_row()
                    .items_stretch()
                    .overflow_x_scroll()
                    .pl(px(pad))
                    .children(tabs),
            )
            .child(new_tab);
        let row = div().size_full().flex().flex_row().child(list).when(self.tabs.len() > 1, |d| {
            let this = this.clone();
            d.child(close_all_button("fe-close-all", style, STRIP_HEIGHT, "Close all File Explorer tabs", p, move |window, cx| {
                let _ = this.update(cx, |this, cx| this.close_all_tabs(window, cx));
            }))
        });
        tab_frame(style, STRIP_HEIGHT, p, row)
    }

    fn header(&self, side: Side, pane: &Pane, active: bool, pane_width: f32, p: &'static AppPalette, cx: &mut Context<Self>) -> Div {
        let accent = if pane.is_remote() { p.success } else { p.primary };
        let family = name_font(self.prefs.font);
        let lead = if pane.is_remote() { IconName::CloudOutlined } else { IconName::StorageRounded };
        let steps = crumbs(&pane.path, cfg!(windows) && !pane.is_remote());
        let posix_root = steps.first().is_some_and(|c| c.label == "/");
        let last = steps.len().saturating_sub(1);
        let mut trail: Vec<AnyElement> = Vec::new();
        for (i, crumb) in steps.into_iter().enumerate() {
            // The POSIX root "/" reads as the slash before the first folder.
            if i > 1 || (i == 1 && !posix_root) {
                trail.push(div().flex_shrink_0().text_size(px(12.0)).text_color(p.muted().hsla()).child("/").into_any_element());
            }
            let strong = i == last && active;
            let path = crumb.path;
            trail.push(
                div()
                    .id(("fe-crumb", i))
                    .flex_shrink_0()
                    .px(px(3.0))
                    .py(px(4.0))
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .whitespace_nowrap()
                    .when(strong, |d| d.font_weight(FontWeight::BOLD))
                    .text_color(if strong { p.primary_text() } else { p.text }.hsla())
                    .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.crumb_clicked(side, path.clone(), cx)))
                    .child(crumb.label)
                    .into_any_element(),
            );
        }
        // The deepest folder stays in sight.
        pane.crumb_scroll.scroll_to_item(trail.len().saturating_sub(1));
        let path_bar = control(("fe-path", side.index()), if active { accent.with_alpha(0.4) } else { p.input_outline() }, p)
            .debug_selector(move || format!("fe-path-{}", side.name()))
            .flex_1()
            .min_w(px(84.0))
            .pl(px(10.0))
            .child(icon(lead, 16.0, if active { accent } else { p.muted() }))
            .child(
                div()
                    .id(("fe-crumbs", side.index()))
                    .ml(px(6.0))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .overflow_x_scroll()
                    .track_scroll(&pane.crumb_scroll)
                    .when_some(family, |d, f| d.font_family(f))
                    .children(trail),
            )
            .child(
                div()
                    .id(("fe-type-path", side.index()))
                    .debug_selector(move || format!("fe-type-path-{}", side.name()))
                    .size(px(28.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
                    .tooltip(dart_tooltip("Type a path"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.ask_path(side, window, cx)))
                    .child(icon(IconName::EditOutlined, 14.0, p.muted())),
            );
        // The arrow and the CLI button are not drawn while a terminal is shown.
        let buttons = if self.tab().cli.shown { 0.0 } else { 2.0 * (CONTROL + 6.0) };
        let source = control(("fe-source", side.index()), accent.with_alpha(0.4), p)
            .debug_selector(move || format!("fe-source-{}", side.name()))
            .ml(px(6.0))
            .flex_shrink_0()
            .max_w(px((pane_width - 84.0 - 90.0 - 24.0 - buttons).max(40.0)))
            .px(px(8.0))
            .cursor_pointer()
            .tooltip(dart_tooltip("Change source (local or SSH host)"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_for_pane(side, window, cx)))
            .child(icon(lead, 14.0, accent))
            .child(
                mono(11.0)
                    .ml(px(6.0))
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.primary_text().hsla())
                    .child(source_label(&pane.target, &pane.path)),
            )
            .child(icon(IconName::ArrowDropDown, 16.0, p.muted()));
        let refresh = control(("fe-refresh", side.index()), p.input_outline(), p)
            .debug_selector(move || format!("fe-refresh-{}", side.name()))
            .ml(px(6.0))
            .w(px(CONTROL))
            .flex_shrink_0()
            .justify_center()
            .cursor_pointer()
            .tooltip(dart_tooltip("Refresh"))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.activate(side, cx);
                this.refresh(side, cx);
            }))
            .child(icon(IconName::Refresh, 16.0, p.text));
        // Open this folder in the other pane: the arrow points at it.
        let (arrow, arrow_id) = match side {
            Side::Left => (IconName::ArrowForward, "fe-mirror-left"),
            Side::Right => (IconName::ArrowBack, "fe-mirror-right"),
        };
        let mirror = control(("fe-mirror", side.index()), p.input_outline(), p)
            .debug_selector(move || arrow_id.to_string())
            .ml(px(6.0))
            .w(px(CONTROL))
            .flex_shrink_0()
            .justify_center()
            .cursor_pointer()
            .tooltip(dart_tooltip("Open this folder in the other pane"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.mirror_to_other_pane(side, window, cx)))
            .child(icon(arrow, 16.0, p.text));
        let cli_id = match side {
            Side::Left => "fe-cli-left",
            Side::Right => "fe-cli-right",
        };
        let terminal = control(("fe-cli-button", side.index()), p.input_outline(), p)
            .debug_selector(move || cli_id.to_string())
            .ml(px(6.0))
            .w(px(CONTROL))
            .flex_shrink_0()
            .justify_center()
            .cursor_pointer()
            .tooltip(dart_tooltip("CLI here, in the other pane's folder"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_cli(side, window, cx)))
            .child(icon(IconName::Terminal, 16.0, p.text));
        let shown = self.tab().cli.shown;
        div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .child(path_bar)
            .child(source)
            .when(!shown, |d| d.child(mirror).child(terminal))
            .child(refresh)
    }

    fn filter_bar(&self, side: Side, pane: &Pane, p: &'static AppPalette, cx: &mut Context<Self>) -> Div {
        div()
            .debug_selector(move || format!("fe-filter-{}", side.name()))
            .flex_shrink_0()
            .mb(px(6.0))
            .px(px(8.0))
            .py(px(2.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(2.0))
            .border_1()
            .border_color(p.success.hsla())
            .bg(p.surface_secondary().hsla())
            .child(mono(12.0).flex_shrink_0().font_weight(FontWeight::BOLD).text_color(p.success.hsla()).child("Filter: "))
            .child(
                mono(12.0)
                    .flex_1()
                    .min_w_0()
                    .text_color(p.primary_text().hsla())
                    .child(Input::new(&pane.filter_input).appearance(false).bordered(false).focus_bordered(false)),
            )
            .child(
                div()
                    .id(("fe-filter-clear", side.index()))
                    .flex_shrink_0()
                    .p(px(4.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
                    .tooltip(dart_tooltip("Clear filter [Esc]"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.clear_filter_clicked(side, window, cx)))
                    .child(icon(IconName::Close, 14.0, p.muted())),
            )
    }

    fn table_head(&self, side: Side, p: &'static AppPalette, cx: &mut Context<Self>) -> Div {
        let density = self.prefs.density;
        let size = density.font_size() - 1.0;
        let (size_w, modified_w) = column_widths(density);
        let (sorted, descending) = self.prefs.sort;
        let column = |key: SortKey, cx: &mut Context<Self>| {
            let on = key == sorted;
            let name = key.label().to_lowercase();
            let tip = if on {
                format!("Sorted by {name}, {}. Click to reverse.", if descending { "descending" } else { "ascending" })
            } else {
                format!("Sort by {name}")
            };
            let color = if on { p.primary } else { p.muted() };
            let arrow = on.then(|| icon(if descending { IconName::ArrowDownward } else { IconName::ArrowUpward }, 12.0, color));
            let label = mono(size).font_weight(FontWeight::SEMIBOLD).text_color(color.hsla()).child(key.label());
            let right = key != SortKey::Name;
            let cell = div()
                .id(("fe-sort", side.index() * 3 + key as usize))
                .debug_selector(move || format!("fe-sort-{}-{}", side.name(), name))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .cursor_pointer()
                .tooltip(dart_tooltip(tip))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.sort_by(key, cx)));
            // The arrow follows the label of Name and leads the labels
            // that stand on the right.
            if right { cell.justify_end().children(arrow).child(label) } else { cell.child(label).children(arrow) }
        };
        div()
            .flex_shrink_0()
            .pl(px(4.0))
            .pt(px(6.0))
            .pr(px(4.0))
            .pb(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .child(div().w(px(22.0 + density.icon_size() + 6.0)).flex_shrink_0())
            .child(div().flex_1().min_w_0().flex().child(column(SortKey::Name, cx)))
            .child(div().w(px(size_w)).flex_shrink_0().flex().justify_end().child(column(SortKey::Size, cx)))
            .child(div().w(px(modified_w)).flex_shrink_0().flex().justify_end().child(column(SortKey::Modified, cx)))
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, side: Side, index: usize, entry: &FileEntry, pane: &Pane, active: bool, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let density = self.prefs.density;
        let (size_w, modified_w) = column_widths(density);
        let small = density.font_size() - 1.0;
        let family = name_font(self.prefs.font);
        let marked = pane.state.is_selected(entry);
        let cursor = active && pane.state.cursor() == Some(index);
        let (fill, name_color, column_color) = if marked {
            (Some(p.success.with_alpha(if p.is_light { 0.10 } else { 0.16 })), p.success, p.success)
        } else if cursor {
            (Some(p.primary.with_alpha(if p.is_light { 0.08 } else { 0.16 })), p.primary, p.primary)
        } else if entry.is_parent() {
            (None, p.primary, p.muted())
        } else {
            (None, if entry.is_dir { p.primary_text() } else { p.text }, p.muted())
        };
        let (glyph, tint) = entry_icon(entry, self.prefs.icons);
        let glyph_color = if marked { p.success } else { tint.color(p) };
        let icons = self.prefs.icons;
        let drag = self.drag_of(side, entry);
        // A folder takes what is dropped on it; `..` leads to its parent.
        let folder = entry.is_dir.then(|| {
            let name = if entry.is_parent() { "Parent Folder (..)".to_string() } else { entry.name.clone() };
            (entry.path.clone(), name, pane.target.clone())
        });
        let drop_on = folder.as_ref().map(|(dir, name, _)| {
            let (dir, name) = (dir.clone(), name.clone());
            cx.listener(move |this, drag: &FileDrag, window, cx| this.dropped(drag, side, dir.clone(), name.clone(), window, cx))
        });
        div()
            .id(("fe-row", side.index() * 1_000_000 + index))
            .when_some(drag, move |d, drag| d.on_drag(drag, move |drag, _, _, cx| drag.chip(cx, icons)))
            .when_some(folder.zip(drop_on), move |d, ((dir, _, target), on_drop)| {
                d.can_drop(move |any, _, _| any.downcast_ref::<FileDrag>().is_some_and(|drag| can_drop_into(drag, &target, &dir)))
                    .drag_over::<FileDrag>(move |s, _, _, _| {
                        s.bg(p.primary.with_alpha(0.2).hsla()).border_1().border_color(p.primary.hsla()).rounded(px(2.0))
                    })
                    .on_drop(on_drop)
            })
            .debug_selector(move || format!("fe-row-{}-{index}", side.name()))
            .h(px(density.row_height()))
            .flex_shrink_0()
            .px(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(p.border_subtle().with_alpha(0.45).hsla())
            .when_some(fill, |d, c| d.bg(c.hsla()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.row_down(side, index, e.modifiers, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.row_menu(side, index, e.position, window, cx);
                }),
            )
            .child(
                div()
                    .id(("fe-mark", side.index() * 1_000_000 + index))
                    .debug_selector(move || format!("fe-mark-{}-{index}", side.name()))
                    .w(px(22.0))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .when_some(family, |d, f| d.font_family(f))
                    .text_size(px(small))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.success.hsla())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.mark_down(side, index, window, cx);
                        }),
                    )
                    .when(marked, |d| d.child("[*]")),
            )
            .child(icon(glyph, density.icon_size(), glyph_color).mr(px(6.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when_some(family, |d, f| d.font_family(f))
                    .text_size(px(density.font_size()))
                    .when(cursor, |d| d.font_weight(FontWeight::BOLD))
                    .text_color(name_color.hsla())
                    .child(SharedString::from(entry.name.clone())),
            )
            .child(
                mono(small)
                    .w(px(size_w))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .whitespace_nowrap()
                    .text_color(column_color.hsla())
                    .child(if entry.is_parent() { String::new() } else { entry.size_text() }),
            )
            .child(
                mono(small)
                    .w(px(modified_w))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .whitespace_nowrap()
                    .text_color(column_color.hsla())
                    .child(entry.modified_shown()),
            )
            .into_any_element()
    }

    fn list(&self, side: Side, pane: &Pane, active: bool, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let measured = pane.body_height.clone();
        let view = cx.entity_id();
        let sizer = canvas(
            move |bounds, _, cx| {
                let height = f32::from(bounds.size.height);
                if height != measured.get() {
                    measured.set(height);
                    cx.defer(move |cx| cx.notify(view));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let shown = pane.state.shown();
        let row_height = self.prefs.density.row_height();
        let fit = (pane.body_height.get() / row_height).floor() as usize;
        let top = top_for(pane.top, None, fit, shown.len());
        // One more than fit whole: the row cut by the bottom edge.
        let end = (top + fit.max(1) + 1).min(shown.len());
        let body = div()
            .id(("fe-list", side.index()))
            .debug_selector(move || format!("fe-list-{}", side.name()))
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(sizer)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| this.blank_down(side, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| this.blank_menu(side, e.position, window, cx)),
            )
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                // gpui gives positive y for scrolling up; Flutter's dy is
                // the opposite.
                let dy = match e.delta {
                    ScrollDelta::Lines(d) => -d.y * WHEEL_PX_PER_LINE,
                    ScrollDelta::Pixels(d) => -f32::from(d.y),
                };
                this.wheel(side, dy, e.modifiers.shift, cx);
            }));
        if shown.is_empty() {
            return body
                .items_center()
                .justify_center()
                .child(mono(12.0).text_color(p.muted().hsla()).child("(Empty folder)"))
                .into_any_element();
        }
        body.children((top..end).map(|i| self.row(side, i, &shown[i], pane, active, p, cx))).into_any_element()
    }

    fn loading(&self, pane: &Pane, p: &'static AppPalette) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(icon(IconName::Sync, 20.0, p.primary))
            .child(mono(12.0).mt(px(8.0)).font_weight(FontWeight::BOLD).text_color(p.primary.hsla()).child(loading_text(pane)))
            .child(mono(10.0).mt(px(4.0)).text_color(p.muted().hsla()).child(SharedString::from(pane.path.clone())))
            .into_any_element()
    }

    fn failed(&self, side: Side, pane: &Pane, text: SharedString, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let button = |id: &'static str, label: &'static str, glyph: IconName, fill: Rgba8, ink: Rgba8| {
            div()
                .id((id, side.index()))
                .debug_selector(move || format!("{id}-{}", side.name()))
                .px(px(12.0))
                .py(px(7.0))
                .flex()
                .flex_row()
                .items_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(p.input_outline().hsla())
                .bg(fill.hsla())
                .cursor_pointer()
                .child(icon(glyph, 14.0, ink))
                .child(mono(11.0).ml(px(6.0)).text_color(ink.hsla()).child(label))
        };
        let retry = button("fe-retry", "Retry", IconName::Refresh, p.surface, p.primary_text())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.retry(side, cx)));
        let credentials = pane.is_remote().then(|| {
            button("fe-credentials", "Edit Credentials", IconName::Key, p.primary, p.on_primary())
                .ml(px(10.0))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.ask_credentials(side, window, cx)))
        });
        div()
            .debug_selector(move || format!("fe-error-{}", side.name()))
            .flex_1()
            .min_h_0()
            .p(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(icon(IconName::ErrorOutline, 36.0, p.error))
            .child(mono(12.0).mt(px(12.0)).text_center().text_color(p.error.hsla()).child(text))
            .child(div().mt(px(16.0)).flex().flex_row().child(retry).children(credentials))
            .into_any_element()
    }

    fn footer(&self, pane: &Pane, p: &'static AppPalette) -> Div {
        let chosen = pane.state.has_chosen();
        let (glyph, ink) =
            if chosen { (IconName::CheckCircleOutline, p.primary) } else { (IconName::RadioButtonUnchecked, p.muted()) };
        div()
            .flex_shrink_0()
            .pt(px(6.0))
            .px(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .border_t_1()
            .border_color(p.border_subtle().hsla())
            .child(icon(glyph, 13.0, ink))
            .child(mono(11.0).ml(px(6.0)).flex_shrink_0().text_color(ink.hsla()).child(pane.state.selection_text()))
            .child(mono(11.0).flex_shrink_0().whitespace_nowrap().text_color(p.border_subtle().hsla()).child("\u{a0}\u{a0}|\u{a0}\u{a0}"))
            .child(mono(11.0).flex_1().min_w_0().truncate().text_color(p.muted().hsla()).child(pane.state.total_text()))
            .when(pane.is_remote(), |d| {
                d.child(
                    mono(11.0)
                        .ml(px(8.0))
                        .flex_shrink_0()
                        .text_color(p.muted().hsla())
                        .child(format!("Server: {}", pane.target.label())),
                )
            })
    }

    fn pane(&self, side: Side, width: Option<f32>, pane_width: f32, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab();
        let pane = tab.pane(side);
        let active = tab.active == side;
        let body = match pane.body() {
            Body::Loading => self.loading(pane, p),
            Body::Error => self.failed(side, pane, pane.error.clone().unwrap_or_default(), p, cx),
            Body::List => self.list(side, pane, active, p, cx),
        };
        div()
            .id(("fe-pane", side.index()))
            .debug_selector(move || format!("fe-pane-{}", side.name()))
            .h_full()
            .map(|d| match width {
                Some(width) => d.w(px(width)).flex_shrink_0(),
                None => d.flex_1().min_w_0(),
            })
            .px(px(8.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| this.pane_pressed(side, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _: &MouseDownEvent, window, cx| this.pane_pressed(side, window, cx)))
            .can_drop({
                let (target, dir) = (pane.target.clone(), pane.path.clone());
                move |any, _, _| any.downcast_ref::<FileDrag>().is_some_and(|drag| drag.side != side || can_drop_into(drag, &target, &dir))
            })
            .drag_over::<FileDrag>(move |s, _, _, _| s.bg(p.primary.with_alpha(0.08).hsla()).border_1().border_color(p.primary.with_alpha(0.6).hsla()))
            .on_drop({
                let dir = pane.path.clone();
                cx.listener(move |this, drag: &FileDrag, window, cx| this.dropped(drag, side, dir.clone(), dir.clone(), window, cx))
            })
            .child(self.header(side, pane, active, pane_width, p, cx))
            .child(div().h(px(6.0)).flex_shrink_0())
            .when(pane.state.filtering(), |d| d.child(self.filter_bar(side, pane, p, cx)))
            .child(self.table_head(side, p, cx))
            .child(div().h(px(1.0)).flex_shrink_0().bg(p.border_subtle().hsla()))
            .child(body)
            .child(self.footer(pane, p))
            .into_any_element()
    }

    /// A press on a file pane: it becomes the active one and, if a terminal
    /// had the keyboard, the files get it back.
    fn pane_pressed(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(side, cx);
        // Only a terminal that has the keyboard gives it up: a click into the filter field keeps its own.
        if self.cli_has_keyboard(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    /// One side of the panes: its file pane, or the terminal in its place.
    fn slot(&self, side: Side, width: Option<f32>, pane_width: f32, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let cli = &self.tab().cli;
        if cli.shown && cli.side == side {
            self.cli_pane(width, p, cx)
        } else {
            self.pane(side, width, pane_width, p, cx)
        }
    }

    /// The terminals (`ExplorerCliPane`): a strip of tabs over the active one.
    fn cli_pane(&self, width: Option<f32>, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let cli = &self.tab().cli;
        let active = cli.tabs.get(cli.active).map(|t| t.view.clone());
        div()
            .id(("fe-cli", cli.side.index()))
            .debug_selector(|| "fe-cli".to_string())
            .h_full()
            .map(|d| match width {
                Some(width) => d.w(px(width)).flex_shrink_0(),
                None => d.flex_1().min_w_0(),
            })
            .flex()
            .flex_col()
            .child(self.cli_strip(p, cx))
            .child(div().flex_1().min_h_0().children(active))
            .into_any_element()
    }

    fn cli_strip(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> Div {
        let cli = &self.tab().cli;
        let mut tabs: Vec<AnyElement> = Vec::new();
        for (i, tab) in cli.tabs.iter().enumerate() {
            let selected = i == cli.active;
            let up = matches!(self.workspace.status(tab.id), Some(nexus_core::connection::ConnectionStatus::Connected { .. }));
            tabs.push(
                div()
                    .id(("fe-cli-tab", i))
                    .debug_selector(move || format!("fe-cli-tab-{i}"))
                    .max_w(px(180.0))
                    .flex_shrink_0()
                    .mx(px(2.0))
                    .my(px(4.0))
                    .pl(px(10.0))
                    .pr(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(if selected { p.input_outline().hsla() } else { gpui::transparent_black() })
                    .when(selected, |d| d.bg(p.surface_secondary().hsla()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.cli_select(i, window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| this.cli_tab_menu(i, e.position, window, cx)),
                    )
                    .child(div().size(px(8.0)).flex_shrink_0().rounded_full().bg(if up { p.success } else { p.muted() }.hsla()))
                    .child(
                        div()
                            .ml(px(6.0))
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(if selected { p.primary_text() } else { p.muted() }.hsla())
                            .child(tab.label.clone()),
                    )
                    .child(
                        div()
                            .id(("fe-cli-close", i))
                            .debug_selector(move || format!("fe-cli-close-{i}"))
                            .ml(px(4.0))
                            .p(px(2.0))
                            .flex_shrink_0()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.cli_close(i, window, cx)))
                            .child(icon(IconName::Close, 13.0, p.muted())),
                    )
                    .into_any_element(),
            );
        }
        let new_tab = div()
            .id("fe-cli-new")
            .debug_selector(|| "fe-cli-new".to_string())
            .size(px(28.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
            .tooltip(dart_tooltip("New tab in the folder of the file pane"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.cli_new_tab(window, cx)))
            .child(icon(IconName::Add, 16.0, p.text));
        let files = div()
            .id("fe-cli-files")
            .debug_selector(|| "fe-cli-files".to_string())
            .px(px(8.0))
            .py(px(6.0))
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|s| s.bg(p.text.with_alpha(0.06).hsla()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.show_files(window, cx)))
            .child(icon(IconName::FolderOutlined, 15.0, p.primary))
            .child(div().text_size(px(12.0)).text_color(p.primary.hsla()).child("Files"));
        div()
            .debug_selector(|| "fe-cli-strip".to_string())
            .h(px(36.0))
            .flex_shrink_0()
            .px(px(4.0))
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(p.border_subtle().hsla())
            .child(
                div()
                    .id("fe-cli-tabs")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .overflow_x_scroll()
                    .children(tabs)
                    .child(new_tab),
            )
            .child(files)
    }

    fn divider(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let lit = self.divider_hover || self.drag.is_some();
        div()
            .id("fe-divider")
            .debug_selector(|| "fe-divider".to_string())
            .w(px(DIVIDER_WIDTH))
            .h_full()
            .flex_shrink_0()
            .relative()
            .flex()
            .justify_center()
            .cursor_col_resize()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.divider_hover = *hovered;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.divider_down(e, cx);
                }),
            )
            .child(div().w(px(1.5)).h_full().bg(p.border_subtle().hsla()))
            .when(lit, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(3.0))
                        .bottom(px(3.0))
                        .rounded(px(2.5))
                        .bg(p.primary.with_alpha(0.5).hsla()),
                )
            })
            .into_any_element()
    }

    fn panes(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let measured = self.area_width.clone();
        let view = cx.entity_id();
        let sizer = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if width != measured.get() {
                    measured.set(width);
                    cx.defer(move |cx| cx.notify(view));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let area = div()
            .debug_selector(|| "fe-panes".to_string())
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_row()
            .child(sizer);
        let width = self.area_width.get();
        if !self.tab().dual {
            return area.child(self.slot(Side::Left, None, width, p, cx)).into_any_element();
        }
        let (total, _, left) = dual_widths(width, self.tab().share);
        area.child(self.slot(Side::Left, Some(left), left, p, cx))
            .child(self.divider(p, cx))
            .child(self.slot(Side::Right, None, total - left, p, cx))
            .into_any_element()
    }

    /// The status bar line of a running compress or extract
    /// (`_buildArchiveProgress`): a bar, the verb and the numbers, and the
    /// entry being handled. The bar has no motion: while the total is not
    /// known it is a short block at the start.
    fn archive_row(&self, run: &crate::explorer::archive::ArchiveRun, p: &'static AppPalette) -> gpui::AnyElement {
        const BAR: f32 = 120.0;
        let fraction = run.progress.as_ref().and_then(|progress| progress.fraction());
        let filled = fraction.map_or(BAR * 0.3, |f| BAR * f as f32);
        let text = crate::explorer::archive::progress_text(run.verb, &run.name, run.progress.as_ref());
        let current = run.progress.as_ref().map(|progress| progress.current.clone()).unwrap_or_default();
        div()
            .debug_selector(|| "fe-archive".to_string())
            .mx(px(8.0))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(BAR))
                    .h(px(4.0))
                    .flex_shrink_0()
                    .rounded(px(2.0))
                    .overflow_hidden()
                    .bg(p.border_subtle().hsla())
                    .child(div().debug_selector(|| "fe-archive-bar".to_string()).h_full().w(px(filled)).bg(p.primary.hsla())),
            )
            .child(
                mono(11.0)
                    .debug_selector(|| "fe-archive-text".to_string())
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .text_color(p.primary_text().hsla())
                    .child(text),
            )
            .when(!current.is_empty(), |row| row.child(mono(11.0).flex_1().min_w_0().truncate().text_color(p.muted().hsla()).child(current)))
            .into_any_element()
    }

    fn status_bar(&self, p: &'static AppPalette, cx: &mut Context<Self>) -> Div {
        let tab = self.tab();
        let (text, ink, failed): (SharedString, Rgba8, bool) = match &self.status {
            Some((text, tone)) => {
                let ink = match tone {
                    Tone::Info => p.primary_text(),
                    Tone::Success => p.success,
                    Tone::Error => p.error,
                };
                (text.clone(), ink, *tone == Tone::Error)
            }
            None => (idle_status(tab.active_pane(), self.prefs.status).into(), p.muted(), false),
        };
        let button = |id: &'static str, glyph: IconName, tip: &'static str, on: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_string())
                .size(px(28.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor_pointer()
                .when(on, |d| d.bg(p.primary.with_alpha(0.14).hsla()))
                .when(!on, |d| d.hover(|s| s.bg(p.text.with_alpha(0.06).hsla())))
                .tooltip(dart_tooltip(tip))
                .child(icon(glyph, 16.0, if on { p.primary } else { p.text }))
        };
        let dual = tab.dual;
        div()
            .debug_selector(|| "fe-status".to_string())
            .flex_shrink_0()
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .flex_row()
            .items_center()
            .border_t_1()
            .border_color(p.border_subtle().hsla())
            .bg(p.surface_secondary().hsla())
            .child(div().size(px(8.0)).flex_shrink_0().rounded_full().bg(if failed { p.error } else { p.success }.hsla()))
            .child(match &self.archive {
                Some(run) => self.archive_row(run, p),
                None => mono(11.0)
                    .debug_selector(|| "fe-status-text".to_string())
                    .mx(px(8.0))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink.hsla())
                    .child(text)
                    .into_any_element(),
            })
            .child(
                button(
                    "fe-toggle-dual",
                    if dual { IconName::ViewColumn } else { IconName::ViewAgenda },
                    "Toggle Dual Pane [Ctrl+d]",
                    dual,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_dual(cx))),
            )
            .child(
                button("fe-appearance", IconName::Tune, "Appearance & Font Settings [Ctrl+Shift+S]", false)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.show_appearance(window, cx))),
            )
            .child(
                button("fe-help", IconName::HelpOutline, "Help (Shortcuts) [F1/?]", false)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.show_help(window, cx))),
            )
    }
}

impl Render for ExplorerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_prefs();
        if std::mem::take(&mut self.refocus_files) {
            window.focus(&self.focus, cx);
        }
        if std::mem::take(&mut self.refocus_terminal) {
            self.focus_terminal(window, cx);
        }
        self.cli_keyboard = self.cli_has_keyboard(window, cx);
        self.sync_cli(cx);
        let p = cx.global::<Theme>().palette();
        let (style, width_setting) = {
            let settings = self.workspace.settings();
            let settings = settings.lock().unwrap_or_else(|e| e.into_inner());
            (settings.get().nexus_tab_style, settings.get().nexus_tab_width)
        };
        // A list that got shorter, or a pane that got lower: the cursor
        // row stays in sight.
        for side in [Side::Left, Side::Right] {
            self.show_cursor(side);
        }
        div()
            .id("explorer-page")
            .size_full()
            .flex()
            .flex_col()
            .bg(p.background.hsla())
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.drag_moved(f32::from(e.position.x), e.pressed_button == Some(MouseButton::Left), cx)
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.drag_ended(cx)))
            .child(self.tab_strip(style, width_setting, p, cx))
            .child(self.panes(p, cx))
            .child(self.status_bar(p, cx))
    }
}
