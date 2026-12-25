//! The drawing of a styled tab strip, shared by the Nexus page and the
//! File Explorer (`styled_tab.dart`): a tab's slot, the frame around the
//! strip and the `Close All` button. The measures are worked out in
//! `nexus/tab_strip.rs`.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use nexus_core::settings::TabStyle;

use crate::assets::IconName;
use crate::nexus::tab_strip::{NEW_TAB_BOX, Side, TabLook, close_all_look};
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::AppPalette;

type Callback = Rc<dyn Fn(&mut Window, &mut App)>;

/// One tab to draw.
pub struct TabSlot {
    /// The slot's element id, and the ids of the box and of the close
    /// button inside it.
    pub ids: [ElementId; 3],
    /// The slot's debug selector and the close button's.
    pub selectors: [String; 2],
    pub look: TabLook,
    pub style: TabStyle,
    /// A fixed width, margins included; `None` fits the label.
    pub width: Option<f32>,
    /// What stands before the label, with its own gap.
    pub lead: AnyElement,
    pub title: SharedString,
    /// What stands between the label and the close button, with its own gap.
    pub trail: Option<AnyElement>,
    pub close_tooltip: Option<&'static str>,
    pub on_close: Callback,
}

/// The tab's slot: its whole place in the strip, margins included
/// (Dart's `MouseRegion` and `SizedBox` are around the margin too).
/// Hover and clicks belong to the slot, so a look whose margins change
/// under the pointer cannot lose its own hover: the caller puts its
/// handlers on what this returns.
pub fn tab_slot(tab: TabSlot) -> Stateful<Div> {
    let TabSlot { ids, selectors, look, style, width, lead, title, trail, close_tooltip, on_close } = tab;
    let [slot_id, box_id, close_id] = ids;
    let [selector, close_selector] = selectors;
    let weight = match look.label_weight {
        700 => FontWeight::BOLD,
        600 => FontWeight::SEMIBOLD,
        _ => FontWeight::NORMAL,
    };
    let close = div()
        .debug_selector(move || close_selector)
        .id(close_id)
        .flex_shrink_0()
        .ml(px(look.close_gap))
        .p(px(look.close_pad))
        .rounded(px(4.0))
        .when(!look.close_visible, |d| d.invisible())
        .when_some(look.close_hover, |d, c| d.hover(move |s| s.bg(c.hsla())))
        .cursor_pointer()
        .when_some(close_tooltip, |d, text| d.tooltip(dart_tooltip(text)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_: &ClickEvent, window, cx| on_close(window, cx))
        .child(svg().path(IconName::Close.path()).size(px(look.close_icon_size)).text_color(look.close_color.hsla()));
    let [mt, mr, mb, ml] = look.margin;
    let mut el = div()
        .id(box_id)
        .flex_1()
        .min_w_0()
        .mt(px(mt))
        .mr(px(mr))
        .mb(px(mb))
        .ml(px(ml))
        .pl(px(look.pad_left))
        .pr(px(look.pad_right))
        .pb(px(look.pad_bottom))
        .flex()
        .flex_row()
        .items_center()
        .rounded_tl(px(look.radius_top))
        .rounded_tr(px(look.radius_top))
        .rounded_bl(px(look.radius_bottom))
        .rounded_br(px(look.radius_bottom))
        .when_some(look.background, |d, c| d.bg(c.hsla()));
    el = apply_border(el, style, &look.border);
    div()
        .debug_selector(move || selector)
        .id(slot_id)
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_row()
        .items_stretch()
        .when_some(width, |d, w| d.w(px(w)))
        .child(
            el.child(lead)
                .child(
                    div()
                        .text_size(px(look.label_size))
                        .font_weight(weight)
                        .text_color(look.label_color.hsla())
                        // One line, with an ellipsis when the tab is narrower
                        // than the label; a fixed-width tab keeps the close
                        // button at its right edge.
                        .when(width.is_some(), |d| d.flex_1().min_w_0().truncate())
                        .when(width.is_none(), |d| d.whitespace_nowrap())
                        .child(title),
                )
                .children(trail)
                .child(close),
        )
}

fn apply_border(mut el: Stateful<Div>, style: TabStyle, border: &[Side; 4]) -> Stateful<Div> {
    let [top, right, bottom, left] = *border;
    if style == TabStyle::Pill || (top.is_some() && [right, bottom, left] == [top; 3]) {
        // A pill, or an attached tab hovered into one: a border all round.
        // Flutter keeps a transparent 1 px border on inactive pills.
        let color = top.map_or(gpui::transparent_black(), |(c, _)| c.hsla());
        return el.border_1().border_color(color);
    }
    // Only one colour per element in gpui: every drawn side here shares
    // one, except classic's active underline (handled with a child bar).
    let color = [top, right, left, bottom].iter().flatten().next().map(|(c, _)| c.hsla());
    if let Some(color) = color {
        el = el.border_color(color);
    }
    if top.is_some() {
        el = el.border_t_1();
    }
    if left.is_some() {
        el = el.border_l_1();
    }
    if right.is_some() {
        el = el.border_r_1();
    }
    if let Some((c, w)) = bottom {
        el = el.relative().pb(px(w)).child(div().absolute().left_0().right_0().bottom_0().h(px(w)).bg(c.hsla()));
    }
    el
}

/// `StyledTabBarFrame` around the strip's `row`, `height` tall.
pub fn tab_frame(style: TabStyle, height: f32, p: &AppPalette, row: impl IntoElement) -> AnyElement {
    frame_on(div().bg(p.surface.hsla()), style, height, p, row)
}

/// [`tab_frame`] without a fill, for a strip that lies on the window.
pub fn bare_tab_frame(style: TabStyle, height: f32, p: &AppPalette, row: impl IntoElement) -> AnyElement {
    frame_on(div(), style, height, p, row)
}

fn frame_on(ground: Div, style: TabStyle, height: f32, p: &AppPalette, row: impl IntoElement) -> AnyElement {
    let frame = ground.flex_shrink_0().h(px(height));
    if style == TabStyle::Attached {
        // The edge sits behind the tabs so the active one covers it.
        frame
            .relative()
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.0)).bg(p.input_border.hsla()))
            .child(div().absolute().inset_0().child(row))
            .into_any_element()
    } else {
        frame.border_b_1().border_color(p.input_border.hsla()).child(row).into_any_element()
    }
}

/// The "+" after the last tab, a slot of `size`; the caller adds the click.
/// In Dart the whole slot lights up under the pointer, from the panel's top
/// to the strip's edge; here a small square around the icon does, as high as
/// a hovered tab (owner, 2026-12-25).
pub fn new_tab_button(
    id: &'static str,
    size: (f32, f32),
    icon_size: f32,
    tooltip: &'static str,
    p: &AppPalette,
) -> Stateful<Div> {
    let lit = p.text.with_alpha(0.1);
    div()
        .debug_selector(move || id.to_string())
        .id(id)
        .group(id)
        .flex_shrink_0()
        .w(px(size.0))
        .h(px(size.1))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .tooltip(dart_tooltip(tooltip))
        .child(
            div()
                .debug_selector(move || format!("{id}-box"))
                .size(px(NEW_TAB_BOX))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .group_hover(id, move |s| s.bg(lit.hsla()))
                .child(svg().path(IconName::Add.path()).size(px(icon_size)).text_color(p.text.with_alpha(0.8).hsla())),
        )
}

/// `StyledCloseAllButton`.
pub fn close_all_button(
    id: &'static str,
    style: TabStyle,
    height: f32,
    tooltip: &'static str,
    p: &AppPalette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::AnyElement {
    let look = close_all_look(style, p);
    let error = p.error;
    div()
        .flex_shrink_0()
        .h(px(height))
        .pl(px(look.pad.0))
        .pr(px(look.pad.1))
        .flex()
        .items_center()
        .when(look.divider, |d| d.border_l_1().border_color(p.input_border.hsla()))
        .child(
            div()
                .debug_selector(move || id.to_string())
                .id(id)
                .px(px(8.0))
                .py(px(3.5))
                .flex()
                .flex_row()
                .items_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(look.border.hsla())
                .bg(look.fill.hsla())
                .cursor_pointer()
                .hover(move |s| s.bg(error.with_alpha(0.15).hsla()))
                .tooltip(dart_tooltip(tooltip))
                .on_click(move |_: &ClickEvent, window, cx| on_click(window, cx))
                .when(look.icon, |d| {
                    d.child(
                        svg()
                            .path(IconName::DeleteOutlineRounded.path())
                            .size(px(14.0))
                            .mr(px(4.5))
                            .text_color(look.foreground.hsla()),
                    )
                })
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(if look.weight == 600 { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .text_color(look.foreground.hsla())
                        .child("Close All"),
                ),
        )
        .into_any_element()
}
