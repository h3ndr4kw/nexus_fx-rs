//! The parts the rows of the Settings page are made of.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, BoxShadow, ClickEvent, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement,
    Pixels, Point, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder, px, svg,
};
use nexus_core::settings::TabStyle;

use crate::assets::IconName;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::{AppPalette, Cf, Rgba8};
use crate::widgets::key_focus::{KeyStop, key_stop};

/// Width of a row's label (`SizedBox(width: 140)`).
pub const LABEL_WIDTH: f32 = 140.0;
/// Width of a dropdown (`SizedBox(width: 280)`).
pub const CONTROL_WIDTH: f32 = 280.0;

/// `SizedBox(height: ..)` between the parts of the page.
pub fn space(height: f32) -> Div {
    div().h(px(height)).flex_shrink_0()
}

/// `_buildSettingsSection`: the title and the line under it, across the
/// page.
pub fn section_title(title: &'static str, p: &AppPalette) -> impl IntoElement {
    div()
        .debug_selector(move || format!("settings_section:{title}"))
        .flex()
        .flex_col()
        .flex_shrink_0()
        .child(div().text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(p.primary.hsla()).child(title))
        .child(div().mt(px(4.0)).h(px(1.0)).w_full().bg(p.input_border.hsla()))
}

/// The label in front of a control.
pub fn row_label(label: &'static str, p: &AppPalette) -> Div {
    div().w(px(LABEL_WIDTH)).flex_shrink_0().text_size(px(12.0)).text_color(p.text.hsla()).child(label)
}

/// A label and a 280 px control (a `Row` of two `SizedBox`).
pub fn control_row(label: &'static str, selector: &'static str, control: impl IntoElement, p: &AppPalette) -> Div {
    div().flex().flex_row().items_center().flex_shrink_0().child(row_label(label, p)).child(
        div().debug_selector(move || selector.to_string()).w(px(CONTROL_WIDTH)).flex_shrink_0().child(control),
    )
}

/// A sentence under a section title or a control (11 px, muted).
pub fn note(text: impl Into<SharedString>, p: &AppPalette) -> Div {
    div().flex_shrink_0().text_size(px(11.0)).text_color(p.muted().hsla()).child(text.into())
}

/// `next` of `_stepperRow`: within the range, and rounded to two decimals
/// so that repeated steps do not drift.
pub fn stepped(value: f64, delta: f64, min: f64, max: f64) -> f64 {
    ((value + delta).clamp(min, max) * 100.0).round() / 100.0
}

pub fn can_step_down(value: f64, min: f64) -> bool {
    value > min + 0.001
}

pub fn can_step_up(value: f64, max: f64) -> bool {
    value < max - 0.001
}

/// `_percent`.
pub fn percent(value: f64) -> String {
    format!("{}%", (value * 100.0).round() as i64)
}

/// `availableFontSizes`.
pub const FONT_SIZES: [f64; 14] = [9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 32.0];

/// The sizes the font size list offers: Dart's, and the size in use at
/// its place when it is none of them.
pub fn font_size_choices(current: f64) -> Vec<f64> {
    let mut sizes = FONT_SIZES.to_vec();
    if !sizes.contains(&current) {
        sizes.push(current);
        sizes.sort_by(f64::total_cmp);
    }
    sizes
}

/// `itemLabel` of the font size list (`toInt`).
pub fn font_size_label(size: &f64) -> String {
    format!("{} pt", *size as i64)
}

/// The bordered 28 px button beside a value (an `InkWell` around a
/// `Container`). At a bound it looks the same and does nothing.
pub fn square_button(
    selector: &'static str,
    icon: IconName,
    tooltip: &'static str,
    enabled: bool,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    p: &AppPalette,
) -> KeyStop {
    let button = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .w(px(28.0))
        .h(px(28.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .bg(p.surface.hsla())
        .border_1()
        .border_color(p.input_border.hsla())
        .tooltip(dart_tooltip(tooltip))
        .when(enabled, |d| d.cursor_pointer().on_click(move |_: &ClickEvent, window, cx| on_press(window, cx)))
        .child(svg().path(icon.path()).size(px(14.0)).text_color(p.text.hsla()));
    key_stop(selector, button)
}

/// Material's `IconButton` at compact density with a 14 px icon: 32 px,
/// a round highlight under the pointer; dimmed and dead when disabled.
fn icon_button(
    selector: String,
    icon: IconName,
    tooltip: &'static str,
    enabled: bool,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    p: &AppPalette,
) -> KeyStop {
    let id = SharedString::from(selector.clone());
    let hover = p.ink().with_alpha(0.08);
    let colour = if enabled { p.text } else { p.primary_text().with_alpha(0.38) };
    let button = div()
        .id(id.clone())
        .debug_selector(move || selector.clone())
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .tooltip(dart_tooltip(tooltip))
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |s| s.bg(hover.hsla())).on_click(move |_: &ClickEvent, window, cx| on_press(window, cx))
        })
        .child(svg().path(icon.path()).size(px(14.0)).text_color(colour.hsla()));
    key_stop(id, button)
}

/// How far the mouse may be let go from where it went down
/// (`kTouchSlop`).
const TAP_SLOP: f32 = 18.0;

/// Flutter's tap, for the Material buttons of the page: the mouse let go
/// within [`TAP_SLOP`] of where it went down on the button, wherever the
/// button is by then. gpui's click wants the button under the pointer at
/// both ends, and a button can move during the press: the press takes the
/// focus from a text field, the field is saved, and `Use Default` comes
/// or goes beside `Browse…`.
#[derive(Clone, Default)]
pub struct Taps(Rc<Cell<Option<Press>>>);

/// The button the mouse went down on, and where.
type Press = (&'static str, Point<Pixels>);

impl Taps {
    fn down(&self, id: &'static str, at: Point<Pixels>) {
        self.0.set(Some((id, at)));
    }

    /// The mouse was let go at `at`: whether that ends a tap on `id`.
    fn up(&self, id: &'static str, at: Point<Pixels>) -> bool {
        match self.0.get() {
            Some((pressed, down)) if pressed == id => {
                self.0.set(None);
                let (dx, dy) = (f32::from(at.x - down.x), f32::from(at.y - down.y));
                dx * dx + dy * dy <= TAP_SLOP * TAP_SLOP
            }
            _ => false,
        }
    }

    /// The mouse went down: a press left over from before is none. The
    /// page calls it before the buttons hear of the press.
    pub fn forget(&self) {
        self.0.set(None);
    }

    /// The mouse moved to `at`: past the slop the tap is given up, though
    /// the mouse comes back (`TapGestureRecognizer` rejects it at the
    /// move).
    pub fn moved(&self, at: Point<Pixels>) {
        if let Some((_, down)) = self.0.get() {
            let (dx, dy) = (f32::from(at.x - down.x), f32::from(at.y - down.y));
            if dx * dx + dy * dy > TAP_SLOP * TAP_SLOP {
                self.0.set(None);
            }
        }
    }
}

/// Material's `ColorScheme.outline` as the app's scheme leaves it: it
/// falls back to `onBackground`, which the app does not set: black with
/// `ColorScheme.light`, white with `ColorScheme.dark`.
fn button_outline(p: &AppPalette) -> Rgba8 {
    if p.is_light { Rgba8::BLACK } else { Rgba8::WHITE }
}

/// How a Material button draws.
#[derive(Clone, Copy)]
struct Look {
    /// The size of the label.
    text: f32,
    /// The size of the icon.
    icon: f32,
    radius: f32,
    /// The colour of the label, of the icon and of the overlays.
    foreground: Rgba8,
    /// The fill of an elevated button.
    fill: Option<Rgba8>,
}

impl Look {
    /// A label of `TextStyle(fontSize: 11)` and a 14 px icon in the accent
    /// colour, with the theme's 6 px corners.
    fn small(p: &AppPalette) -> Look {
        Look { text: 11.0, icon: 14.0, radius: 6.0, foreground: p.primary, fill: None }
    }

    /// A label of the button's own style (`labelLarge`, 14 px) and a 16 px
    /// icon, with 4 px corners.
    fn large(foreground: Rgba8, fill: Option<Rgba8>) -> Look {
        Look { text: 14.0, icon: 16.0, radius: 4.0, foreground, fill }
    }

    /// The background at rest, under the pointer and while pressed: the
    /// foreground at 8 % and at 10 %, laid over the fill when there is one.
    fn backgrounds(self) -> (Option<Rgba8>, Rgba8, Rgba8) {
        let overlay = |alpha: f32| match self.fill {
            Some(fill) => Cf::from(self.foreground).with_alpha(f64::from(alpha)).over(fill.into()).to_rgba8(),
            None => self.foreground.with_alpha(alpha),
        };
        (self.fill, overlay(0.08), overlay(0.1))
    }
}

/// What Material 3's buttons share at Windows' compact density: at least
/// 56 x 32 px, a medium label, the overlays of [`Look::backgrounds`], and
/// 8 px after an icon. The content is `<id>_content`. It is pressed by a
/// tap ([`Taps`]).
fn material_button(
    id: &'static str,
    icon: Option<IconName>,
    label: &'static str,
    look: Look,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
) -> Stateful<Div> {
    let (fill, hover, pressed) = look.backgrounds();
    let (down, up, up_out) = (taps.clone(), taps.clone(), taps.clone());
    let press = Rc::new(on_press);
    let (press_out, press_key) = (press.clone(), press.clone());
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .h(px(32.0))
        .min_w(px(56.0))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(look.radius))
        .cursor_pointer()
        .text_size(px(look.text))
        .font_weight(FontWeight::MEDIUM)
        .text_color(look.foreground.hsla())
        .when_some(fill, |d, fill| d.bg(fill.hsla()))
        .hover(move |s| s.bg(hover.hsla()))
        .active(move |s| s.bg(pressed.hsla()))
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, _| down.down(id, event.position))
        // The mouse is let go on the button, or off it.
        .on_mouse_up(MouseButton::Left, move |event: &MouseUpEvent, window, cx| {
            if up.up(id, event.position) {
                press(window, cx);
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |event: &MouseUpEvent, window, cx| {
            if up_out.up(id, event.position) {
                press_out(window, cx);
            }
        })
        // Enter and Space; the mouse is the taps' business.
        .on_click(move |event: &ClickEvent, window, cx| {
            if event.is_keyboard() {
                press_key(window, cx);
            }
        })
        .child(
            div()
                .debug_selector(move || format!("{id}_content"))
                .flex()
                .flex_row()
                .items_center()
                .when_some(icon, |d, icon| {
                    d.child(svg().path(icon.path()).size(px(look.icon)).flex_shrink_0().text_color(look.foreground.hsla()))
                        .child(div().w(px(8.0)).flex_shrink_0())
                })
                .child(label),
        )
}

/// `OutlinedButton` and `OutlinedButton.icon`: a 1 px outline; 16 px
/// before an icon and 24 px after the label, 24 px each side without one.
/// Flutter paints the outline over the button and measures the padding
/// from the edge of the box: here the outline's 1 px comes off the
/// padding.
pub fn outlined_button(
    id: &'static str,
    icon: Option<IconName>,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> KeyStop {
    let button = material_button(id, icon, label, Look::small(p), on_press, taps)
        .pl(px(if icon.is_some() { 15.0 } else { 23.0 }))
        .pr(px(23.0))
        .border_1()
        .border_color(button_outline(p).hsla());
    key_stop(id, button)
}

/// `OutlinedButton.icon` styled in the accent colour: its outline too,
/// with 4 px corners and the button's own 14 px label.
pub fn accent_outlined_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> KeyStop {
    let button = material_button(id, Some(icon), label, Look::large(p.primary, None), on_press, taps)
        .pl(px(15.0))
        .pr(px(23.0))
        .border_1()
        .border_color(p.primary.hsla());
    key_stop(id, button)
}

/// `OutlinedButton.icon` with an 11 px label and a 14 px icon (the one of
/// Keyboard Shortcuts & Assistance), outlined in the input border colour.
pub fn outlined_small_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> KeyStop {
    let button = material_button(id, Some(icon), label, Look::small(p), on_press, taps)
        .pl(px(15.0))
        .pr(px(23.0))
        .border_1()
        .border_color(p.input_border.hsla());
    key_stop(id, button)
}

/// `ElevatedButton.icon` filled with the accent colour, with a white label
/// and 4 px corners: 16 px before the icon and 24 px after the label, and
/// the shadow of Material 3's first elevation.
pub fn filled_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> KeyStop {
    let shadow = |alpha: u8, blur: f32, spread: f32| BoxShadow {
        color: Rgba8 { r: 0, g: 0, b: 0, a: alpha }.hsla(),
        offset: point(px(0.0), px(1.0)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    };
    let button = material_button(id, Some(icon), label, Look::large(Rgba8::WHITE, Some(p.primary)), on_press, taps)
        .pl(px(16.0))
        .pr(px(24.0))
        // 30 % and 15 % of black.
        .shadow(vec![shadow(0x4D, 2.0, 0.0), shadow(0x26, 3.0, 1.0)]);
    key_stop(id, button)
}

/// The `TextButton` of a `_stepperRow` (`Reset`): the button's own 14 px
/// label, 12 px each side.
pub fn reset_button(id: &'static str, on_press: impl Fn(&mut Window, &mut App) + 'static, taps: &Taps, p: &AppPalette) -> KeyStop {
    let look = Look { text: 14.0, icon: 16.0, radius: 6.0, foreground: p.primary, fill: None };
    let button = material_button(id, None, "Reset", look, on_press, taps).px(px(12.0));
    key_stop(id, button)
}

/// `TextButton`: no outline, 12 px each side.
pub fn text_button(
    id: &'static str,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> KeyStop {
    let button = material_button(id, None, label, Look::small(p), on_press, taps).px(px(12.0));
    key_stop(id, button)
}

/// What a `_buildFolderRow` shows.
pub struct FolderRow {
    /// The Dart key of the row. The two lines are `<key>_text`.
    pub key: &'static str,
    /// `<key>_choose`.
    pub choose: &'static str,
    /// `<key>_reset`.
    pub reset: &'static str,
    pub title: &'static str,
    /// The folder in use.
    pub folder: String,
    /// The setting is empty: the folder is the app's own.
    pub is_default: bool,
    /// Where the two lines begin, for the font of the page.
    pub lines: TileLines,
}

/// Height of the title's line: `bodyLarge` gives a line 1.5 of the text's
/// 12 px.
const TITLE_LINE: f32 = 18.0;
/// Height of the folder's line: `bodyMedium` gives 1.43 of its 11 px.
const FOLDER_LINE: f32 = 15.73;

/// What of a font places the two lines of a `ListTile`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileFont {
    /// The font's ascent over its ascent and descent together. Flutter
    /// shares the height of a line out above and below the baseline in
    /// that proportion.
    pub ratio: f32,
    /// Ascent and descent of the title's line as gpui lays it out. gpui
    /// puts what is left of the line's height half above them and half
    /// below.
    pub title: (f32, f32),
    /// The same of the folder's line.
    pub folder: (f32, f32),
}

/// Where the two lines of a tile begin under its top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileLines {
    pub title: f32,
    pub folder: f32,
}

/// `_RenderListTile._computeSizes` for a tile of two lines at Windows'
/// compact density. The lines are not put in the middle: the title's
/// baseline is 32 px under the tile's top and the subtitle's 48 px (52,
/// less 4 at that density), and lines that overlap are moved apart by
/// half the overlap each. (With these line heights no font brings the
/// lines within the 8 px a tile keeps free at its top and bottom, so the
/// tile stays 64 px.) The tops are those of gpui's lines, which carry
/// their baseline elsewhere than Flutter's.
pub fn tile_lines(font: TileFont) -> TileLines {
    let overlap = (TITLE_LINE - 16.0 - (TITLE_LINE - FOLDER_LINE) * font.ratio).max(0.0);
    let drawn = |height: f32, (ascent, descent): (f32, f32)| (height - ascent - descent) / 2.0 + ascent;
    TileLines {
        title: 32.0 - overlap / 2.0 - drawn(TITLE_LINE, font.title),
        folder: 48.0 + overlap / 2.0 - drawn(FOLDER_LINE, font.folder),
    }
}

/// The line under the title of a folder row.
pub fn folder_label(folder: &str, is_default: bool) -> String {
    if is_default { format!("{folder}  (default)") } else { folder.to_string() }
}

/// `_buildFolderRow`: a `ListTile` of two lines without padding at its
/// sides (64 px high at Windows' compact density): the title over the
/// folder in use, each on its baseline ([`tile_lines`]), then `Use
/// Default` while a folder is set, 8 px and `Choose Folder…`.
pub fn folder_row(
    row: FolderRow,
    on_choose: impl Fn(&mut Window, &mut App) + 'static,
    on_reset: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> Div {
    let key = row.key;
    div()
        .debug_selector(move || key.to_string())
        .h(px(64.0))
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .child(
            div()
                .debug_selector(move || format!("{key}_text"))
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .child(
                    tile_line(row.lines.title, 12.0, TITLE_LINE, p.primary_text())
                        .debug_selector(move || format!("{key}_title"))
                        .child(row.title),
                )
                .child(
                    tile_line(row.lines.folder, 11.0, FOLDER_LINE, p.muted())
                        .debug_selector(move || format!("{key}_subtitle"))
                        .truncate()
                        .child(folder_label(&row.folder, row.is_default)),
                ),
        )
        // `horizontalTitleGap` (16 px), less 4 px at compact density.
        .child(div().w(px(12.0)).flex_shrink_0())
        .when(!row.is_default, |d| d.child(text_button(row.reset, "Use Default", on_reset, taps, p)))
        .child(div().w(px(8.0)).flex_shrink_0())
        .child(outlined_button(row.choose, Some(IconName::FolderOpen), "Choose Folder…", on_choose, taps, p))
}

/// A line of a tile, `top` px under the tile's top and across the text's
/// column.
fn tile_line(top: f32, size: f32, height: f32, colour: Rgba8) -> Div {
    div().absolute().top(px(top)).left_0().right_0().text_size(px(size)).line_height(px(height)).text_color(colour.hsla())
}

/// What a `_stepperRow` shows.
pub struct StepRow {
    /// The Dart id: the buttons are `settings_<id>_minus` and `_plus`.
    pub id: &'static str,
    pub label: &'static str,
    pub value: String,
    pub can_down: bool,
    pub can_up: bool,
    pub hint: Option<String>,
}

/// `_stepperRow`: the label, "−", the value in 52 px, "+" and a hint, with
/// 8 px under the row. `on_step` hears `true` for "+".
/// `reset` is the `Reset` of a row that has one, between "+" and the hint.
pub fn step_row(
    row: StepRow,
    on_step: impl Fn(bool, &mut Window, &mut App) + 'static,
    reset: Option<KeyStop>,
    p: &AppPalette,
) -> Div {
    let id = row.id;
    let down = Rc::new(on_step);
    let up = down.clone();
    div()
        .pb(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .child(row_label(row.label, p))
        .child(icon_button(
            format!("settings_{id}_minus"),
            IconName::Remove,
            "Decrease",
            row.can_down,
            move |window, cx| down(false, window, cx),
            p,
        ))
        .child(
            div()
                .debug_selector(move || format!("settings_{id}_value"))
                .w(px(52.0))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .text_size(px(12.0))
                .text_color(p.primary_text().hsla())
                .child(row.value),
        )
        .child(icon_button(
            format!("settings_{id}_plus"),
            IconName::Add,
            "Increase",
            row.can_up,
            move |window, cx| up(true, window, cx),
            p,
        ))
        .when_some(reset, |d, reset| d.child(reset))
        .when_some(row.hint, |d, hint| {
            d.child(note(hint, p).debug_selector(move || format!("settings_{id}_hint")).ml(px(12.0)).flex_1().min_w_0())
        })
}

/// `itemLabel` of the Tab Width dropdown.
pub fn tab_width_label(width: &i64) -> String {
    if *width == 0 { "Auto (fit label)".to_string() } else { format!("Fixed {width} px") }
}

/// The sentence under "Session Tabs" that describes the style in use.
pub fn tab_style_note(style: TabStyle) -> &'static str {
    match style {
        TabStyle::Pill => {
            "Tab aktif memakai pill terangkat. Tombol tutup (×) pada tab tidak aktif hanya muncul saat hover agar bar tetap bersih."
        }
        TabStyle::Classic => "Tab datar dengan garis bawah berwarna pada tab aktif dan tombol tutup (×) di setiap tab.",
        TabStyle::Attached => {
            "Tab aktif menyatu langsung dengan area di bawahnya, sedangkan tombol Close All dibuat netral agar tidak tertekan tidak sengaja."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_widths_are_darts() {
        assert_eq!((LABEL_WIDTH, CONTROL_WIDTH), (140.0, 280.0));
    }

    #[test]
    fn a_tab_width_reads_as_dart_shows_it() {
        assert_eq!(tab_width_label(&0), "Auto (fit label)");
        assert_eq!(tab_width_label(&200), "Fixed 200 px");
    }

    #[test]
    fn each_tab_style_has_darts_sentence() {
        assert_eq!(
            tab_style_note(TabStyle::Pill),
            "Tab aktif memakai pill terangkat. Tombol tutup (×) pada tab tidak aktif hanya muncul saat hover agar bar tetap bersih."
        );
        assert_eq!(
            tab_style_note(TabStyle::Classic),
            "Tab datar dengan garis bawah berwarna pada tab aktif dan tombol tutup (×) di setiap tab."
        );
        assert_eq!(
            tab_style_note(TabStyle::Attached),
            "Tab aktif menyatu langsung dengan area di bawahnya, sedangkan tombol Close All dibuat netral agar tidak tertekan tidak sengaja."
        );
    }

    // `_stepperRow` `next`.
    #[test]
    fn a_step_is_clamped_and_does_not_drift() {
        assert_eq!(stepped(1.2, 0.05, 0.8, 2.0), 1.25);
        let mut value = 0.8;
        for _ in 0..20 {
            value = stepped(value, 0.05, 0.8, 2.0);
        }
        assert_eq!(value, 1.8);
        assert_eq!(stepped(2.0, 0.05, 0.8, 2.0), 2.0);
        assert_eq!(stepped(100.0, -100.0, 100.0, 900.0), 100.0);
        assert_eq!(stepped(0.5, -0.25, 0.25, 4.0), 0.25);
        // A value typed into the file steps from where it is.
        assert_eq!(stepped(450.0, 100.0, 100.0, 900.0), 550.0);
    }

    #[test]
    fn a_bound_ends_the_steps_in_its_direction() {
        assert!(!can_step_up(2.0, 2.0));
        assert!(can_step_up(1.95, 2.0));
        assert!(!can_step_down(0.8, 0.8));
        assert!(!can_step_down(0.8004, 0.8));
        assert!(can_step_down(0.85, 0.8));
    }

    #[test]
    fn a_factor_reads_as_a_percentage() {
        assert_eq!(percent(1.25), "125%");
        assert_eq!(percent(0.25), "25%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(percent(0.85), "85%");
    }

    #[test]
    fn the_font_sizes_are_darts_and_hold_the_size_in_use() {
        assert_eq!(FONT_SIZES, [9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 32.0]);
        assert_eq!(font_size_choices(13.0), FONT_SIZES);
        let with_17 = font_size_choices(17.0);
        assert_eq!(with_17.len(), 15);
        assert_eq!(with_17[7..10], [16.0, 17.0, 18.0]);
        assert_eq!(font_size_choices(36.0).last(), Some(&36.0));
        assert_eq!(font_size_choices(8.0).first(), Some(&8.0));
        // `toInt`.
        assert_eq!(font_size_label(&14.0), "14 pt");
        assert_eq!(font_size_label(&17.5), "17 pt");
    }

    #[test]
    fn the_outline_of_a_button_is_material_s_on_background() {
        use crate::theme::palette::{Rgba8, palette};
        use nexus_core::settings::AppTheme;
        for light in [AppTheme::Light, AppTheme::Light2026, AppTheme::LightModern] {
            assert_eq!(button_outline(palette(light)), Rgba8::rgb(0, 0, 0), "{light:?}");
        }
        for dark in [AppTheme::Dracula, AppTheme::DarkModern, AppTheme::Nord] {
            assert_eq!(button_outline(palette(dark)), Rgba8::rgb(255, 255, 255), "{dark:?}");
        }
    }

    #[test]
    fn a_tap_ends_within_the_slop_of_where_it_began() {
        use gpui::point;
        let at = |x: f32, y: f32| point(px(x), px(y));
        let taps = Taps::default();
        // No press: no tap.
        assert!(!taps.up("a", at(10.0, 10.0)));
        taps.down("a", at(10.0, 10.0));
        // Another button hears the mouse let go: the press stays.
        assert!(!taps.up("b", at(10.0, 10.0)));
        // 18 px away is a tap (`kTouchSlop`), and it is one tap.
        assert!(taps.up("a", at(28.0, 10.0)));
        assert!(!taps.up("a", at(28.0, 10.0)));
        // Further is none, in any direction.
        for far in [at(29.0, 10.0), at(10.0, -9.0), at(23.0, 23.0)] {
            taps.down("a", at(10.0, 10.0));
            assert!(!taps.up("a", far), "{far:?}");
            assert!(!taps.up("a", at(10.0, 10.0)), "the press ended");
        }
        // A press forgotten (the mouse went down elsewhere since).
        taps.down("a", at(10.0, 10.0));
        taps.forget();
        assert!(!taps.up("a", at(10.0, 10.0)));
    }

    #[test]
    fn a_folder_row_names_the_folder_in_use() {
        // `'$effective  (default)'`: two spaces.
        assert_eq!(folder_label(r"C:\Users\u\Documents\NexusFX\logs", true), r"C:\Users\u\Documents\NexusFX\logs  (default)");
        assert_eq!(folder_label(r"D:\Logs", false), r"D:\Logs");
    }

    #[test]
    fn a_press_that_strays_is_forgotten() {
        let at = |x: f32, y: f32| gpui::point(px(x), px(y));
        let taps = Taps::default();
        // Within the slop the press holds.
        taps.down("a", at(10.0, 10.0));
        taps.moved(at(28.0, 10.0));
        assert!(taps.up("a", at(10.0, 10.0)));
        // Past it the tap is given up, though the mouse comes back
        // (`TapGestureRecognizer` rejects it at the move).
        taps.down("a", at(10.0, 10.0));
        taps.moved(at(29.0, 10.0));
        assert!(!taps.up("a", at(10.0, 10.0)));
        // With no press there is nothing to give up.
        taps.moved(at(500.0, 500.0));
        taps.down("a", at(10.0, 10.0));
        assert!(taps.up("a", at(10.0, 10.0)));
    }

    #[test]
    fn the_lines_of_a_tile_sit_on_flutter_s_baselines() {
        // Segoe UI: ascent 2210 and descent 514 of 2048 units, no line gap.
        let (ascent, descent) = (2210.0 / 2048.0, 514.0 / 2048.0);
        let font = TileFont {
            ratio: ascent / (ascent + descent),
            title: (12.0 * ascent, 12.0 * descent),
            folder: (11.0 * ascent, 11.0 * descent),
        };
        let lines = tile_lines(font);
        // gpui draws the baseline half the spare height and the ascent
        // under the top of a line.
        let base = |top: f32, height: f32, (a, d): (f32, f32)| top + (height - a - d) / 2.0 + a;
        let (title, folder) = (base(lines.title, 18.0, font.title), base(lines.folder, 15.73, font.folder));
        // `_computeSizes`: 32 px and 52 - 4 px under the tile's top, each
        // moved by half of what the lines overlap by.
        let half = (18.0 - 16.0 - (18.0 - 15.73) * font.ratio) / 2.0;
        assert!(half > 0.0 && (title - (32.0 - half)).abs() < 0.001 && (folder - (48.0 + half)).abs() < 0.001, "{title} {folder}");
        // In numbers: the lines begin about 18 and 35.7 px down. Two lines
        // in the middle of the 64 px would begin at 15.1 and 33.1 px.
        assert!((lines.title - 17.95).abs() < 0.01 && (lines.folder - 35.66).abs() < 0.01, "{lines:?}");

        // Lines that do not overlap stay on 32 and 48 px.
        let apart = tile_lines(TileFont { ratio: 0.9, title: (12.0, 3.0), folder: (11.0, 2.75) });
        assert!((apart.title - 18.5).abs() < 0.001 && (apart.folder - 36.01).abs() < 0.001, "{apart:?}");
    }

    #[test]
    fn the_overlays_of_a_button_are_the_foreground_over_its_fill() {
        use crate::theme::palette::{Rgba8, palette};
        use nexus_core::settings::AppTheme;
        let p = palette(AppTheme::Dracula);
        // No fill: the foreground at 8 % and 10 %.
        let plain = Look::small(p);
        assert_eq!(plain.backgrounds(), (None, p.primary.with_alpha(0.08), p.primary.with_alpha(0.1)));
        // A fill: white at 8 % and 10 % laid over it, opaque.
        let filled = Look::large(Rgba8::WHITE, Some(Rgba8::rgb(12, 101, 202)));
        assert_eq!(
            filled.backgrounds(),
            (Some(Rgba8::rgb(12, 101, 202)), Rgba8::rgb(31, 113, 206), Rgba8::rgb(36, 116, 207))
        );
        // `TextStyle(fontSize: 11)` with a 14 px icon and the theme's
        // corners; `labelLarge` with a 16 px icon and 4 px corners.
        assert_eq!((plain.text, plain.icon, plain.radius), (11.0, 14.0, 6.0));
        assert_eq!((filled.text, filled.icon, filled.radius), (14.0, 16.0, 4.0));
    }
}
