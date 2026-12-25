//! Form fields with the Dart `InputDecoration` look (`app_theme.dart`
//! `inputDecorationTheme`, `checkboxTheme`) and the dialog buttons.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, ElementId, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{Sizable, Size};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::key_focus::reveal_mark;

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
    compact: bool,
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
    TextField {
        state: state.clone(),
        error: false,
        dense: false,
        padding: None,
        text_size: 13.0,
        suffix: None,
        dialog: false,
        compact: false,
    }
}

impl TextField {
    /// Draws the error border.
    #[allow(dead_code)] // an option no form uses at present
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    /// `isDense`: 8 px of vertical padding instead of the theme's 16.
    #[allow(dead_code)] // an option no form uses at present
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

    /// The library's input at its small size: 24 px high with 8 px of its
    /// own at each side, and its text at `text_size`. Otherwise the input
    /// is 32 px high with 10 px at each side and draws 14 px text whatever
    /// `text_size` says.
    pub fn compact(mut self) -> Self {
        self.compact = true;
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
        let handle = self.state.read(cx).focus_handle(cx);
        let focused = handle.contains_focused(window, cx);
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
            .child(div().flex_1().min_w_0().child({
                let input = Input::new(&self.state).appearance(false).bordered(false).focus_bordered(false);
                // The library draws the text at 0.875 of a custom size.
                if self.compact { input.with_size(Size::Size(px(self.text_size / 0.875))) } else { input }
            }))
            .children(self.suffix)
            .child(reveal_mark(&handle))
    }
}

/// `checkboxTheme`: 18 px, radius 4, `inputBorder` outline, primary fill when
/// checked with a white check (`onPrimary` on light themes).
type CheckboxCallback = Rc<dyn Fn(bool, &mut Window, &mut App)>;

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
            // A box that only shows a state (its row toggles it) is no stop.
            .when(on_change.is_some(), |d| d.track_focus(&handle).child(reveal_mark(&handle)))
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
            // gpui also clicks the focused element when Space or Enter is
            // let go; Space has toggled already when it went down.
            .on_click(move |e, window, cx| {
                if !e.is_keyboard() {
                    click(window, cx);
                }
            })
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "space" {
                    toggle(window, cx);
                    cx.stop_propagation();
                }
            })
            .when(checked, |d| d.child(svg().path(IconName::Check.path()).size(px(16.0)).text_color(check.hsla())))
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

    use crate::shell::root::test_support::press_and_release;
    use gpui::{Context, Modifiers, Render, TestAppContext};
    use nexus_core::settings::TerminalThemeMode;
    use std::cell::RefCell;

    /// A box that follows what it is asked, and remembers the requests.
    struct Boxed {
        checked: bool,
        asked: Rc<RefCell<Vec<bool>>>,
    }

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let this = cx.weak_entity();
            let asked = self.asked.clone();
            // A row, so that the selector is as small as the box.
            div().size_full().flex().flex_row().items_start().child(div().debug_selector(|| "box".to_string()).child(checkbox("box", self.checked).on_change(
                move |value, _, cx| {
                    asked.borrow_mut().push(value);
                    let _ = this.update(cx, |b, cx| {
                        b.checked = value;
                        cx.notify();
                    });
                },
            )))
        }
    }

    // gpui clicks the focused element when Space or Enter is let go; the
    // box itself toggles when Space goes down.
    #[gpui::test]
    fn space_toggles_a_focused_box_once(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme });
        });
        let asked: Rc<RefCell<Vec<bool>>> = Rc::default();
        let log = asked.clone();
        let (_view, cx) = cx.add_window_view(|_, _| Boxed { checked: false, asked: log });
        cx.run_until_parked();
        // A click ticks the box and gives it the focus.
        let at = cx.debug_bounds("box").expect("the box").center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        assert_eq!(*asked.borrow(), [true]);

        press_and_release(cx, "space");
        assert_eq!(*asked.borrow(), [true, false]);
        press_and_release(cx, "space");
        assert_eq!(*asked.borrow(), [true, false, true]);
        // Enter is not the box's key.
        press_and_release(cx, "enter");
        assert_eq!(*asked.borrow(), [true, false, true]);
    }
}
