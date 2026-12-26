//! How the File Explorer page is drawn (`file_explorer_view.dart`,
//! commit eec7d17; the sizes are Dart's). The colours are not: the panes are
//! sheets on a desk, as `look.rs` works out (owner, 2026-12-25).

use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollDelta, ScrollEvent, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::Input;
use nexus_core::files::file_type::type_name;
use nexus_core::files::{Density, ExplorerFont, FileEntry, SortKey, crumbs};
use nexus_core::settings::TabStyle;

use crate::assets::IconName;
use crate::explorer::drop::{FileDrag, can_drop_into};
use crate::explorer::icons::entry_icon;
use crate::explorer::look::{Look, SHEET_RADIUS, row_radius};
use crate::explorer::model::{
    Body, DIVIDER_WIDTH, Pane, Side, columns, dual_widths, header_room, idle_status, rows_in_sight, source_label, tab_label,
};
use crate::explorer::page::{ExplorerPage, Tone, loading_text};
use crate::nexus::tab_strip::{list_pad_left, tab_metrics, tab_width};
use crate::shell::resize_handle::PANEL_GAP;
use crate::shell::title_bar::dart_tooltip;
use crate::terminal::view::WHEEL_PX_PER_LINE;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Cf, Rgba8};
use crate::widgets::tab_strip::{TabSlot, close_all_button, new_tab_button, tab_frame, tab_slot};

/// `TabStripMetrics` of the File Explorer.
pub const STRIP_HEIGHT: f32 = 38.0;
const NEW_TAB_WIDTH: f32 = 34.0;
/// Dart's `'monospace'`, as the rest of the app draws it.
pub const MONO: &str = crate::theme::MONO;
/// The height of the header's controls, and the gap between its buttons.
const CONTROL: f32 = 30.0;
const CONTROL_GAP: f32 = 2.0;
/// Between a name and the columns after it.
const NAME_GAP: f32 = 12.0;
/// The room a terminal leaves to the edge of its sheet: its corners are square
/// and would stand over the round ones.
const CLI_INSET: f32 = 4.0;

/// The font of names and paths: the chosen one; sans-serif is the
/// interface's.
pub fn name_font(font: ExplorerFont) -> Option<&'static str> {
    (font == ExplorerFont::Monospace).then_some(MONO)
}

/// A text of the page, in the font chosen under Appearance.
pub fn text_in(font: ExplorerFont, size: f32) -> Div {
    div().when_some(name_font(font), |d, f| d.font_family(f)).text_size(px(size))
}

/// The tick of a marked row.
pub fn tick_size(density: Density) -> f32 {
    if density == Density::Compact { 12.0 } else { 14.0 }
}

fn icon(name: IconName, size: f32, color: Rgba8) -> gpui::Svg {
    svg().path(name.path()).size(px(size)).flex_shrink_0().text_color(color.hsla())
}

/// The place of a button of the header, which does nothing by itself.
fn control_off(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id).h(px(CONTROL)).flex_shrink_0().flex().flex_row().items_center().rounded(px(6.0))
}

/// A button of the header: it lights up under the pointer.
fn control(id: impl Into<gpui::ElementId>, look: &Look) -> Stateful<Div> {
    let hover = look.hover;
    control_off(id).cursor_pointer().hover(move |s| s.bg(hover.hsla()))
}

impl ExplorerPage {
    fn text(&self, size: f32) -> Div {
        text_in(self.prefs.font, size)
    }

    /// The pane whose sheet has the accent edge: of two, the one with the
    /// keyboard, which can be a terminal.
    pub(super) fn lit_side(&self) -> Option<Side> {
        let tab = self.tab();
        tab.dual.then_some(if tab.cli.shown && self.cli_keyboard { tab.cli.side } else { tab.active })
    }

    /// A pane's sheet, `width` wide or as wide as there is room.
    fn sheet(&self, side: Side, width: Option<f32>, look: &Look) -> Div {
        let edge = if self.lit_side() == Some(side) { look.active_edge } else { look.edge };
        div()
            .h_full()
            .map(|d| match width {
                Some(width) => d.w(px(width)).flex_shrink_0(),
                None => d.flex_1().min_w_0(),
            })
            .flex()
            .flex_col()
            .rounded(px(SHEET_RADIUS))
            .border_1()
            .border_color(edge.hsla())
            .bg(look.sheet.hsla())
    }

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
                let look = tab_metrics(style, active, self.hovered_tab == Some(id), p, Look::of(p).desk);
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
        let new_tab =
            new_tab_button("fe-new-tab", (NEW_TAB_WIDTH, STRIP_HEIGHT), 18.0, "New File Explorer Tab (Ctrl+T)", p)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_for_new_tab(window, cx)));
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
        let look = Look::of(p);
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
        let path_bar = div()
            .id(("fe-path", side.index()))
            .debug_selector(move || format!("fe-path-{}", side.name()))
            .h(px(CONTROL))
            .flex_1()
            .min_w(px(84.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(6.0))
            .bg(look.hover.hsla())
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
        // Up, New Folder and Refresh; the arrow and the CLI button are not drawn
        // while a terminal is shown.
        let buttons = if self.tab().cli.shown { 3.0 } else { 5.0 };
        let room = header_room(pane_width, buttons * (CONTROL + CONTROL_GAP));
        // Not in Dart (owner, 2026-12-26): both are in the menu and on a key.
        let up_id = ("fe-up", side.index());
        let up = if pane.parent().is_some() {
            control(up_id, &look)
                .tooltip(dart_tooltip("Parent Folder (Backspace)"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.activate(side, cx);
                    this.go_parent(side, cx);
                }))
                .child(icon(IconName::ArrowUpward, 16.0, p.text))
        } else {
            control_off(up_id).child(icon(IconName::ArrowUpward, 16.0, p.muted().with_alpha(0.4)))
        };
        let up = up.debug_selector(move || format!("fe-up-{}", side.name())).mr(px(CONTROL_GAP)).w(px(CONTROL)).justify_center();
        let new_folder = control(("fe-new-folder", side.index()), &look)
            .debug_selector(move || format!("fe-new-folder-{}", side.name()))
            .ml(px(CONTROL_GAP))
            .map(|d| if room.label { d.px(px(8.0)) } else { d.w(px(CONTROL)).justify_center() })
            .tooltip(dart_tooltip("New Folder (Shift+N)"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.activate(side, cx);
                this.ask_new(side, true, window, cx);
            }))
            .child(icon(IconName::CreateNewFolderOutlined, 16.0, p.text))
            .when(room.label, |d| {
                d.child(
                    self.text(12.0)
                        .debug_selector(move || format!("fe-new-folder-label-{}", side.name()))
                        .ml(px(6.0))
                        .whitespace_nowrap()
                        .text_color(p.text.hsla())
                        .child("New Folder"),
                )
            });
        // Green says that the files are a server's.
        let source_ink = if pane.is_remote() { p.success } else { p.text };
        let source = control(("fe-source", side.index()), &look)
            .debug_selector(move || format!("fe-source-{}", side.name()))
            .ml(px(6.0))
            .max_w(px(room.source))
            .px(px(8.0))
            .tooltip(dart_tooltip("Change source (local or SSH host)"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_for_pane(side, window, cx)))
            .child(icon(lead, 14.0, source_ink))
            .child(
                self.text(11.0)
                    .ml(px(6.0))
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.primary_text().hsla())
                    .child(source_label(&pane.target, &pane.path)),
            )
            .child(icon(IconName::ArrowDropDown, 16.0, p.muted()));
        let refresh = control(("fe-refresh", side.index()), &look)
            .debug_selector(move || format!("fe-refresh-{}", side.name()))
            .ml(px(CONTROL_GAP))
            .w(px(CONTROL))
            .justify_center()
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
        let mirror = control(("fe-mirror", side.index()), &look)
            .debug_selector(move || arrow_id.to_string())
            .ml(px(CONTROL_GAP))
            .w(px(CONTROL))
            .justify_center()
            .tooltip(dart_tooltip("Open this folder in the other pane"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.mirror_to_other_pane(side, window, cx)))
            .child(icon(arrow, 16.0, p.text));
        let cli_id = match side {
            Side::Left => "fe-cli-left",
            Side::Right => "fe-cli-right",
        };
        let terminal = control(("fe-cli-button", side.index()), &look)
            .debug_selector(move || cli_id.to_string())
            .ml(px(CONTROL_GAP))
            .w(px(CONTROL))
            .justify_center()
            .tooltip(dart_tooltip("CLI here, in the other pane's folder"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_cli(side, window, cx)))
            .child(icon(IconName::Terminal, 16.0, p.text));
        let shown = self.tab().cli.shown;
        div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .child(up)
            .child(path_bar)
            .child(new_folder)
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
            .rounded(px(6.0))
            .border_1()
            .border_color(p.primary.hsla())
            .child(self.text(12.0).flex_shrink_0().text_color(p.muted().hsla()).child("Filter: "))
            .child(
                self.text(12.0)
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

    fn table_head(&self, side: Side, pane_width: f32, p: &'static AppPalette, cx: &mut Context<Self>) -> Div {
        let density = self.prefs.density;
        let size = density.font_size() - 1.0;
        let widths = columns(density, pane_width);
        let (sorted, descending) = self.prefs.sort;
        let column = |key: SortKey, cx: &mut Context<Self>| {
            let on = key == sorted;
            let name = key.label().to_lowercase();
            let tip = if on {
                format!("Sorted by {name}, {}. Click to reverse.", if descending { "descending" } else { "ascending" })
            } else {
                format!("Sort by {name}")
            };
            let color = if on { p.primary_text() } else { p.muted() };
            let arrow = on.then(|| icon(if descending { IconName::ArrowDownward } else { IconName::ArrowUpward }, 12.0, color));
            let label = self.text(size).font_weight(FontWeight::SEMIBOLD).text_color(color.hsla()).child(key.label());
            let right = key == SortKey::Size;
            let cell = div()
                .id(("fe-sort", side.index() * SortKey::ALL.len() + key as usize))
                .debug_selector(move || format!("fe-sort-{}-{}", side.name(), name))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .cursor_pointer()
                .tooltip(dart_tooltip(tip))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.sort_by(key, cx)));
            // The arrow follows the label, and leads the one that stands on
            // the right.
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
            .child(div().flex_1().min_w_0().mr(px(NAME_GAP)).flex().child(column(SortKey::Name, cx)))
            .child(div().w(px(widths.modified)).flex_shrink_0().flex().child(column(SortKey::Modified, cx)))
            .when_some(widths.kind, |d, width| d.child(div().w(px(width)).flex_shrink_0().flex().child(column(SortKey::Type, cx))))
            .child(div().w(px(widths.size)).flex_shrink_0().flex().justify_end().child(column(SortKey::Size, cx)))
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, side: Side, index: usize, entry: &FileEntry, pane: &Pane, active: bool, pane_width: f32, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
        let density = self.prefs.density;
        let widths = columns(density, pane_width);
        let small = density.font_size() - 1.0;
        let marked = pane.state.is_selected(entry);
        let cursor = active && pane.state.cursor() == Some(index);
        let look = Look::of(p);
        let paint = look.row(p, entry.is_dir, marked, cursor);
        let (glyph, tint) = entry_icon(entry, self.prefs.icons);
        let prefs = self.prefs;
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
        let takes = folder.map(|(dir, _, target)| {
            move |any: &dyn std::any::Any, _: &mut Window, _: &mut gpui::App| {
                any.downcast_ref::<FileDrag>().is_some_and(|drag| can_drop_into(drag, &target, &dir))
            }
        });
        let group = SharedString::from(format!("fe-row-{}-{index}", side.name()));
        // The highlight is a box of its own under the row's content: it stays
        // clear of the rows beside it, and the whole row takes the click.
        let highlight = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(1.0))
            .bottom(px(1.0))
            .rounded(px(row_radius(density)))
            .border_1()
            .border_color(paint.ring.map_or(gpui::transparent_black(), |c| c.hsla()))
            .when(cursor, |d| d.debug_selector(move || format!("fe-ring-{}", side.name())))
            .when_some(paint.fill, |d, fill| d.bg(fill.hsla()))
            .group_hover(group.clone(), move |s| s.bg(paint.fill.unwrap_or(look.hover).hsla()))
            .when_some(takes.clone(), |d, takes| {
                d.can_drop(takes)
                    .group_drag_over::<FileDrag>(group.clone(), move |s| s.bg(look.marked.hsla()).border_color(look.accent.hsla()))
            });
        // The time and the type, brighter while the row is lit up. A text
        // takes the colour of a group's hover only in an element with an id.
        let column = |id: &'static str, width: f32, text: SharedString| {
            self.text(small)
                .id((id, side.index() * 1_000_000 + index))
                .debug_selector(move || format!("{id}-{}-{index}", side.name()))
                .w(px(width))
                .pr(px(8.0))
                .flex_shrink_0()
                .truncate()
                .text_color(paint.columns.hsla())
                .group_hover(group.clone(), move |s| s.text_color(paint.columns_hovered.hsla()))
                .child(text)
        };
        // The size is as large and as bright as a name (owner, 2026-12-25).
        let size = self
            .text(density.font_size())
            .debug_selector(move || format!("fe-size-{}-{index}", side.name()))
            .w(px(widths.size))
            .flex_shrink_0()
            .flex()
            .justify_end()
            .whitespace_nowrap()
            .text_color(paint.columns_hovered.hsla())
            .child(self.size_text(pane, entry));
        div()
            .id(("fe-row", side.index() * 1_000_000 + index))
            .group(group.clone())
            .relative()
            .when_some(drag, move |d, drag| d.on_drag(drag, move |drag, _, _, cx| drag.chip(cx, prefs)))
            .when_some(takes.zip(drop_on), |d, (takes, on_drop)| d.can_drop(takes).on_drop(on_drop))
            .debug_selector(move || format!("fe-row-{}-{index}", side.name()))
            .h(px(density.row_height()))
            .flex_shrink_0()
            .px(px(4.0))
            .flex()
            .flex_row()
            .items_center()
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
            .child(highlight)
            .child(
                div()
                    .id(("fe-mark", side.index() * 1_000_000 + index))
                    .debug_selector(move || format!("fe-mark-{}-{index}", side.name()))
                    .w(px(22.0))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.mark_down(side, index, window, cx);
                        }),
                    )
                    .when(marked, |d| {
                        d.child(
                            div()
                                .debug_selector(move || format!("fe-tick-{}-{index}", side.name()))
                                .ml(px(3.0))
                                .child(icon(IconName::Check, tick_size(density), look.accent)),
                        )
                    }),
            )
            .child(icon(glyph, density.icon_size(), tint.color(p)).mr(px(6.0)))
            .child(
                self.text(density.font_size())
                    .flex_1()
                    .min_w_0()
                    .mr(px(NAME_GAP))
                    .truncate()
                    .text_color(paint.name.hsla())
                    .child(SharedString::from(entry.name.clone())),
            )
            .child(column("fe-modified", widths.modified, entry.modified_shown().into()))
            .when_some(widths.kind, |d, width| d.child(column("fe-type", width, type_name(entry).into())))
            .child(size)
            .into_any_element()
    }

    fn list(&self, side: Side, pane: &Pane, active: bool, pane_width: f32, p: &'static AppPalette, cx: &mut Context<Self>) -> AnyElement {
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
                .child(self.text(12.0).text_color(p.muted().hsla()).child("(Empty folder)"))
                .into_any_element();
        }
        let rows = rows_in_sight(pane, self.prefs.density.row_height());
        body.children(rows.map(|i| self.row(side, i, &shown[i], pane, active, pane_width, p, cx))).into_any_element()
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
            .child(self.text(12.0).mt(px(8.0)).font_weight(FontWeight::BOLD).text_color(p.primary.hsla()).child(loading_text(pane)))
            .child(self.text(10.0).mt(px(4.0)).text_color(p.muted().hsla()).child(SharedString::from(pane.path.clone())))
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
                .child(self.text(11.0).ml(px(6.0)).text_color(ink.hsla()).child(label))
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
            .child(self.text(12.0).mt(px(12.0)).text_center().text_color(p.error.hsla()).child(text))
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
            .child(icon(glyph, 13.0, ink))
            .child(self.text(11.0).ml(px(6.0)).flex_shrink_0().text_color(ink.hsla()).child(pane.state.selection_text()))
            .child(self.text(11.0).flex_shrink_0().whitespace_nowrap().text_color(p.border_subtle().hsla()).child("\u{a0}\u{a0}|\u{a0}\u{a0}"))
            .child(self.text(11.0).flex_1().min_w_0().truncate().text_color(p.muted().hsla()).child(pane.state.total_text()))
            .when(pane.is_remote(), |d| {
                d.child(
                    self.text(11.0)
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
        let look = Look::of(p);
        // The colour of a drop lies over the sheet, not in its place.
        let drop_fill = Cf::from(p.primary.with_alpha(0.08)).over(look.sheet.into()).to_rgba8();
        let body = match pane.body() {
            Body::Loading => self.loading(pane, p),
            Body::Error => self.failed(side, pane, pane.error.clone().unwrap_or_default(), p, cx),
            Body::List => self.list(side, pane, active, pane_width, p, cx),
        };
        self.sheet(side, width, &look)
            .id(("fe-pane", side.index()))
            .debug_selector(move || format!("fe-pane-{}", side.name()))
            .px(px(8.0))
            .py(px(6.0))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| this.pane_pressed(side, window, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _: &MouseDownEvent, window, cx| this.pane_pressed(side, window, cx)))
            .can_drop({
                let (target, dir) = (pane.target.clone(), pane.path.clone());
                move |any, _, _| any.downcast_ref::<FileDrag>().is_some_and(|drag| drag.side != side || can_drop_into(drag, &target, &dir))
            })
            .drag_over::<FileDrag>(move |s, _, _, _| s.bg(drop_fill.hsla()).border_color(look.active_edge.hsla()))
            .on_drop({
                let dir = pane.path.clone();
                cx.listener(move |this, drag: &FileDrag, window, cx| this.dropped(drag, side, dir.clone(), dir.clone(), window, cx))
            })
            .child(self.header(side, pane, active, pane_width, p, cx))
            .child(div().h(px(6.0)).flex_shrink_0())
            .when(pane.state.filtering(), |d| d.child(self.filter_bar(side, pane, p, cx)))
            .child(self.table_head(side, pane_width, p, cx))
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
        self.sheet(cli.side, width, &Look::of(p))
            .id(("fe-cli", cli.side.index()))
            .debug_selector(|| "fe-cli".to_string())
            .p(px(CLI_INSET))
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
            .min_w_0()
            .relative()
            .flex()
            .flex_row()
            .child(sizer);
        let width = self.area_width.get();
        let area = if self.tab().dual {
            let (total, _, left) = dual_widths(width, self.tab().share);
            area.child(self.slot(Side::Left, Some(left), left, p, cx))
                .child(self.divider(p, cx))
                .child(self.slot(Side::Right, None, total - left, p, cx))
        } else {
            area.child(self.slot(Side::Left, None, width, p, cx))
        };
        // The gap of the app's panels, around the sheets too.
        div().flex_1().min_h_0().flex().flex_row().px(px(PANEL_GAP)).pt(px(PANEL_GAP)).child(area).into_any_element()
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
                self.text(11.0)
                    .debug_selector(|| "fe-archive-text".to_string())
                    .flex_shrink(1.0)
                    .min_w_0()
                    .truncate()
                    .text_color(p.primary_text().hsla())
                    .child(text),
            )
            .when(!current.is_empty(), |row| row.child(self.text(11.0).flex_1().min_w_0().truncate().text_color(p.muted().hsla()).child(current)))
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
            .child(div().size(px(8.0)).flex_shrink_0().rounded_full().bg(if failed { p.error } else { p.success }.hsla()))
            .child(match &self.archive {
                Some(run) => self.archive_row(run, p),
                None => self
                    .text(11.0)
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
        self.want_sizes(cx);
        div()
            .id("explorer-page")
            .size_full()
            .flex()
            .flex_col()
            // Inside the round corners of the page's frame.
            .rounded_b(px(7.0))
            .bg(Look::of(p).desk.hsla())
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                this.drag_moved(f32::from(e.position.x), e.pressed_button == Some(MouseButton::Left), cx)
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.drag_ended(cx)))
            .child(self.tab_strip(style, width_setting, p, cx))
            .child(self.panes(p, cx))
            .child(self.status_bar(p, cx))
    }
}
