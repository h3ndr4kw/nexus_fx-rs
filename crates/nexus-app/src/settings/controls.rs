//! The parts the rows of the Settings page are made of.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, ClickEvent, Div, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement,
    Pixels, Point, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use nexus_core::settings::TabStyle;

use crate::assets::IconName;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::{AppPalette, Rgba8};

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
) -> Stateful<Div> {
    div()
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
        .child(svg().path(icon.path()).size(px(14.0)).text_color(p.text.hsla()))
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
) -> Stateful<Div> {
    let hover = p.ink().with_alpha(0.08);
    let colour = if enabled { p.text } else { p.primary_text().with_alpha(0.38) };
    div()
        .id(SharedString::from(selector.clone()))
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
        .child(svg().path(icon.path()).size(px(14.0)).text_color(colour.hsla()))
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
}

/// Material's `ColorScheme.outline` as the app's scheme leaves it: it
/// falls back to `onBackground`, which the app does not set: black with
/// `ColorScheme.light`, white with `ColorScheme.dark`.
fn button_outline(p: &AppPalette) -> Rgba8 {
    if p.is_light { Rgba8::BLACK } else { Rgba8::WHITE }
}

/// What Material 3's text and outlined buttons share at Windows' compact
/// density with the theme's 6 px corners: at least 56 x 32 px, an 11 px
/// medium label in the accent colour, 8 % of that colour laid over the
/// button under the pointer and 10 % while it is pressed, and a 14 px
/// icon with 8 px after it. The content is `<id>_content`. It is pressed
/// by a tap ([`Taps`]).
fn material_button(
    id: &'static str,
    icon: Option<IconName>,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> Stateful<Div> {
    let (hover, pressed) = (p.primary.with_alpha(0.08), p.primary.with_alpha(0.1));
    let (down, up, up_out) = (taps.clone(), taps.clone(), taps.clone());
    let press = Rc::new(on_press);
    let press_out = press.clone();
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
        .rounded(px(6.0))
        .cursor_pointer()
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.primary.hsla())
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
        .child(
            div()
                .debug_selector(move || format!("{id}_content"))
                .flex()
                .flex_row()
                .items_center()
                .when_some(icon, |d, icon| {
                    d.child(svg().path(icon.path()).size(px(14.0)).flex_shrink_0().text_color(p.primary.hsla()))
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
) -> Stateful<Div> {
    material_button(id, icon, label, on_press, taps, p)
        .pl(px(if icon.is_some() { 15.0 } else { 23.0 }))
        .pr(px(23.0))
        .border_1()
        .border_color(button_outline(p).hsla())
}

/// `TextButton`: no outline, 12 px each side.
pub fn text_button(
    id: &'static str,
    label: &'static str,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    taps: &Taps,
    p: &AppPalette,
) -> Stateful<Div> {
    material_button(id, None, label, on_press, taps, p).px(px(12.0))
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
}

/// The line under the title of a folder row.
pub fn folder_label(folder: &str, is_default: bool) -> String {
    if is_default { format!("{folder}  (default)") } else { folder.to_string() }
}

/// `_buildFolderRow`: a `ListTile` of two lines without padding at its
/// sides (64 px high at Windows' compact density): the title over the
/// folder in use, then `Use Default` while a folder is set, 8 px and
/// `Choose Folder…`.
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
                .flex()
                .flex_col()
                // `bodyLarge` and `bodyMedium` give the lines 1.5 and 1.43
                // of the text's size.
                .child(div().text_size(px(12.0)).line_height(px(18.0)).text_color(p.primary_text().hsla()).child(row.title))
                .child(
                    div()
                        .text_size(px(11.0))
                        .line_height(px(15.73))
                        .text_color(p.muted().hsla())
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
pub fn step_row(row: StepRow, on_step: impl Fn(bool, &mut Window, &mut App) + 'static, p: &AppPalette) -> Div {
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
}
