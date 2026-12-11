//! Form fields with the Dart `InputDecoration` look (`app_theme.dart`
//! `inputDecorationTheme`, `checkboxTheme`) and the dialog buttons.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, ElementId, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{Input, InputState};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};

/// Makes gpui-component's inputs (text, caret, selection, hint) paint with
/// the active palette. Call after every change of the app theme.
pub fn sync_component_theme(cx: &mut App) {
    let p = cx.global::<Theme>().palette();
    gpui_component::Theme::update(cx, |theme| {
        theme.colors.foreground = p.primary_text().hsla();
        // `hintStyle`: dimText(0.5).
        theme.colors.muted_foreground = p.dim_text(0.5).hsla();
        theme.colors.caret = p.primary.hsla();
        theme.colors.selection = p.primary.with_alpha(0.3).hsla();
    });
}

/// A text input in a 1.5 px outlined, 4 px radius box: `inputOutline` at
/// rest, the primary colour when focused, the error colour on error.
#[derive(IntoElement)]
pub struct TextField {
    state: Entity<InputState>,
    error: bool,
    dense: bool,
    /// `contentPadding` (horizontal, vertical); overrides `dense`.
    padding: Option<(f32, f32)>,
    text_size: f32,
    suffix: Option<gpui::AnyElement>,
    dialog: bool,
}

/// Border colour and width of a field in an `AppDialog`
/// (`appDialogFieldDecoration`).
pub fn dialog_field_border(error: bool, focused: bool, p: &AppPalette) -> (Rgba8, f32) {
    let colour = if error {
        p.error
    } else if focused {
        p.primary
    } else {
        p.input_outline()
    };
    (colour, if focused { 1.5 } else { 1.0 })
}

/// `state` is the input's [`InputState`], built by the caller with its
/// placeholder and initial value.
pub fn text_field(state: &Entity<InputState>) -> TextField {
    TextField { state: state.clone(), error: false, dense: false, padding: None, text_size: 13.0, suffix: None, dialog: false }
}

impl TextField {
    /// Draws the error border.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    /// `isDense`: 8 px of vertical padding instead of the theme's 16.
    pub fn dense(mut self) -> Self {
        self.dense = true;
        self
    }

    /// An explicit `contentPadding`, horizontal then vertical.
    pub fn padding(mut self, horizontal: f32, vertical: f32) -> Self {
        self.padding = Some((horizontal, vertical));
        self
    }

    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = size;
        self
    }

    /// Dart `appDialogFieldDecoration`: a filled field with 6 px corners and
    /// 12 x 10 px padding that turns accent when focused.
    pub fn dialog_style(mut self) -> Self {
        self.dialog = true;
        self
    }

    /// `suffixIcon`: drawn after the text, inside the box.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let focused = self.state.read(cx).focus_handle(cx).contains_focused(window, cx);
        let border = if self.error {
            p.error
        } else if focused {
            p.primary
        } else {
            p.input_outline()
        };
        let (border, width) = if self.dialog { dialog_field_border(self.error, focused, p) } else { (border, 1.5) };
        let (h, v) = match (self.padding, self.dialog) {
            (Some(padding), _) => padding,
            // Flutter draws the outline over the padding: the text stays put
            // when the border thickens on focus.
            (None, true) => (12.0 - width, 10.0 - width),
            (None, false) => (16.0, if self.dense { 8.0 } else { 16.0 }),
        };
        div()
            .w_full()
            .px(px(h))
            .py(px(v))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(if self.dialog { 6.0 } else { 4.0 }))
            .border(px(width))
            .border_color(border.hsla())
            .when(self.dialog, |d| d.bg(p.surface_secondary().hsla()))
            .text_size(px(self.text_size))
            .child(div().flex_1().min_w_0().child(Input::new(&self.state).appearance(false).bordered(false).focus_bordered(false)))
            .children(self.suffix)
    }
}

/// `checkboxTheme`: 18 px, radius 4, `inputBorder` outline, primary fill when
/// checked with a white check (`onPrimary` on light themes).
type CheckboxCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type ButtonCallback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    on_change: Option<CheckboxCallback>,
}

pub fn checkbox(id: impl Into<ElementId>, checked: bool) -> Checkbox {
    Checkbox { id: id.into(), checked, on_change: None }
}

impl Checkbox {
    /// Called with the requested value on a click or Space.
    pub fn on_change(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

fn focus_key(id: &ElementId) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), SharedString::from("focus"))
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let focus = window.use_keyed_state(focus_key(&self.id), cx, |_, cx| cx.focus_handle().tab_stop(true));
        let handle = focus.read(cx).clone();
        let focused = handle.is_focused(window);
        let check = if p.is_light { p.on_primary() } else { Rgba8::WHITE };
        let (checked, on_change) = (self.checked, self.on_change);
        let toggle = {
            let on_change = on_change.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(f) = &on_change {
                    f(!checked, window, cx);
                }
            }
        };
        let click = toggle.clone();
        div()
            .id(self.id)
            .track_focus(&handle)
            .w(px(18.0))
            .h(px(18.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(if focused { p.primary } else { p.input_border }.hsla())
            .when(checked, |d| d.bg(p.primary.hsla()))
            .cursor_pointer()
            .on_click(move |_, window, cx| click(window, cx))
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "space" {
                    toggle(window, cx);
                    cx.stop_propagation();
                }
            })
            .when(checked, |d| d.child(svg().path(IconName::Check.path()).size(px(16.0)).text_color(check.hsla())))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// `ElevatedButton` in the accent colour.
    Primary,
    /// `TextButton`.
    Secondary,
    /// `ElevatedButton` in the error colour.
    Danger,
    /// `TextButton` in the error colour.
    DangerText,
    /// `TextButton` in the plain text colour (`foregroundColor: textColor`).
    PlainText,
    /// `OutlinedButton`: title-colour text, input-border outline.
    Outlined,
}

/// The fill and text colours of a button; `None` fill is a text button.
fn button_colors(kind: ButtonKind, p: &AppPalette) -> (Option<Rgba8>, Rgba8) {
    match kind {
        ButtonKind::Primary => (Some(p.primary), Rgba8::WHITE),
        ButtonKind::Danger => (Some(p.error), Rgba8::WHITE),
        ButtonKind::Secondary => (None, p.primary),
        ButtonKind::DangerText => (None, p.error),
        ButtonKind::PlainText => (None, p.text),
        ButtonKind::Outlined => (None, p.title),
    }
}

/// The outline colour, for `Outlined` only.
fn button_border(kind: ButtonKind, p: &AppPalette) -> Option<Rgba8> {
    (kind == ButtonKind::Outlined).then_some(p.input_border)
}

/// A Material 3 dialog button: 40 px high, stadium shape, 14 px medium text.
#[derive(IntoElement)]
pub struct DialogButton {
    id: ElementId,
    kind: ButtonKind,
    label: SharedString,
    enabled: bool,
    on_click: ButtonCallback,
}

pub fn dialog_button(
    id: impl Into<ElementId>,
    kind: ButtonKind,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> DialogButton {
    DialogButton { id: id.into(), kind, label: label.into(), enabled: true, on_click: Rc::new(on_click) }
}

impl DialogButton {
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl RenderOnce for DialogButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let focus = window.use_keyed_state(focus_key(&self.id), cx, |_, cx| cx.focus_handle().tab_stop(true));
        let handle = focus.read(cx).clone();
        let focused = handle.is_focused(window);
        let (fill, text) = button_colors(self.kind, p);
        let outline = button_border(self.kind, p);
        let enabled = self.enabled;
        let click = self.on_click.clone();
        let key = self.on_click;
        let selector = self.id.to_string();
        div()
            .debug_selector(|| selector)
            .id(self.id)
            .track_focus(&handle)
            .h(px(40.0))
            .px(px(if fill.is_some() || outline.is_some() { 24.0 } else { 12.0 }))
            .when_some(outline, |d, c| d.border_1().border_color(c.hsla()))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(20.0))
            .text_size(px(14.0))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(text.hsla())
            .when_some(fill, |d, fill| d.bg(fill.hsla()))
            .when(focused, |d| d.border_2().border_color(p.ink().with_alpha(0.5).hsla()))
            // Hover and focus overlay: the text colour at 8 %.
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(text.with_alpha(0.08).hsla())))
            .when(!enabled, |d| d.opacity(0.38))
            .when(enabled, |d| {
                d.on_click(move |_, window, cx| click(window, cx)).on_key_down(move |e: &KeyDownEvent, window, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        key(window, cx);
                        cx.stop_propagation();
                    }
                })
            })
            .child(self.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::palette;
    use nexus_core::settings::AppTheme;

    #[test]
    fn a_dialog_field_is_outlined_accent_when_focused_and_red_on_error() {
        // `appDialogFieldDecoration`: border, enabledBorder, focusedBorder,
        // errorBorder, focusedErrorBorder.
        let p = palette(AppTheme::Dracula);
        assert_eq!(dialog_field_border(false, false, p), (p.input_outline(), 1.0));
        assert_eq!(dialog_field_border(false, true, p), (p.primary, 1.5));
        assert_eq!(dialog_field_border(true, false, p), (p.error, 1.0));
        assert_eq!(dialog_field_border(true, true, p), (p.error, 1.5));
    }

    #[test]
    fn button_colours_follow_the_dart_styles() {
        let p = palette(AppTheme::Dracula);
        assert_eq!(button_colors(ButtonKind::Danger, p), (Some(p.error), Rgba8::WHITE));
        assert_eq!(button_colors(ButtonKind::Primary, p), (Some(p.primary), Rgba8::WHITE));
        assert_eq!(button_colors(ButtonKind::Secondary, p), (None, p.primary));
        assert_eq!(button_colors(ButtonKind::DangerText, p), (None, p.error));
        assert_eq!(button_colors(ButtonKind::PlainText, p), (None, p.text));
        assert_eq!(button_colors(ButtonKind::Outlined, p), (None, p.title));
        assert_eq!(button_border(ButtonKind::Outlined, p), Some(p.input_border));
        assert_eq!(button_border(ButtonKind::Secondary, p), None);
    }
}
