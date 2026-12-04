//! The confirm dialog: Dart's `AlertDialog` with a Cancel text button and an
//! elevated confirm button (`main_screen.dart` `_confirmAndExit`).

use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, BoxShadow, Context, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, SharedString, Styled, Window, div, point, px,
};

use crate::theme::Theme;
use crate::theme::palette::Rgba8;
use crate::widgets::dialog::{close_modal, open_modal};
use crate::widgets::field::{ButtonKind, dialog_button};

struct ConfirmDialog {
    title: SharedString,
    body: SharedString,
    confirm_label: SharedString,
    destructive: bool,
    on_confirm: Rc<dyn Fn(&mut Window, &mut App)>,
    focus: FocusHandle,
}

impl Render for ConfirmDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let on_confirm = self.on_confirm.clone();
        let kind = if self.destructive { ButtonKind::Danger } else { ButtonKind::Primary };
        div().size_full().flex().items_center().justify_center().child(
            div()
                .id("confirm-dialog")
                .track_focus(&self.focus)
                .min_w(px(280.0))
                .max_w(px(560.0))
                .p(px(24.0))
                .flex()
                .flex_col()
                .rounded(px(28.0))
                .bg(p.surface.hsla())
                .shadow(vec![BoxShadow {
                    color: Rgba8 { r: 0, g: 0, b: 0, a: 0x4D }.hsla(),
                    offset: point(px(0.0), px(6.0)),
                    blur_radius: px(12.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                // Clicks inside never reach the barrier.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // `headlineSmall`: 24 px on `onSurface`.
                .child(div().text_size(px(24.0)).text_color(p.ink().hsla()).child(self.title.clone()))
                .child(div().mt(px(16.0)).text_size(px(13.0)).text_color(p.text.hsla()).child(self.body.clone()))
                .child(
                    div()
                        .mt(px(24.0))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(dialog_button("confirm-cancel", ButtonKind::Secondary, "Cancel", close_modal))
                        .child(dialog_button("confirm-ok", kind, self.confirm_label.clone(), move |window, cx| {
                            close_modal(window, cx);
                            on_confirm(window, cx);
                        })),
                ),
        )
    }
}

/// Asks the user to confirm. Cancel, Escape and a click outside close it
/// without calling `on_confirm`; `destructive` paints the confirm button in
/// the error colour.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    confirm_label: impl Into<SharedString>,
    destructive: bool,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) {
    let focus = cx.focus_handle();
    let view: AnyView = cx
        .new(|_| ConfirmDialog {
            title: title.into(),
            body: body.into(),
            confirm_label: confirm_label.into(),
            destructive,
            on_confirm: Rc::new(on_confirm),
            focus: focus.clone(),
        })
        .into();
    open_modal(window, cx, view, focus);
}
