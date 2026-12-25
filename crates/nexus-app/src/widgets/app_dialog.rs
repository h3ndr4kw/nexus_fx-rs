//! The app's dialog (`app_dialog.dart`): the File Explorer frame
//! (`file_explorer_dialog_shell.dart` `_DialogShell`), its one button
//! (`_TerminalButton`) and the yes/no question (`showAppConfirm`).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, App, AppContext, BoxShadow, Context, Div, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, RenderOnce, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window, div, point, prelude::FluentBuilder, px, relative, svg,
};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::theme::palette::{AppPalette, Rgba8};
use crate::widgets::dialog::{ModalOptions, close_modal_view, open_modal_with, swallow_mouse_down};
use crate::widgets::key_focus::reveal_mark;

/// `AppDialog.width`'s default.
pub const DIALOG_WIDTH: f32 = 460.0;

/// The header of an [`app_dialog`].
pub struct AppDialogSpec {
    /// Shown as written: it often carries a session or file name.
    pub title: SharedString,
    pub icon: IconName,
    /// Tints the header icon red, for a destructive question.
    pub danger: bool,
    pub width: f32,
}

/// Dart's `AppDialog`: a bordered card with a header (icon box and title),
/// `content`, and a footer with `footer_leading` on the left and `actions`
/// on the right. The card swallows its own mouse-downs, so a click on it is
/// not a click on the barrier; the caller places it with [`dialog_layer`]
/// and adds its own key handlers.
pub fn app_dialog(
    spec: AppDialogSpec,
    content: impl IntoElement,
    actions: Vec<AnyElement>,
    footer_leading: Option<AnyElement>,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.global::<Theme>().palette();
    // `AppDialog`'s own padding and text style around `content`.
    let body = div()
        .pt(px(16.0))
        .px(px(20.0))
        .pb(px(18.0))
        .text_size(px(13.0))
        .line_height(relative(1.4))
        .text_color(p.primary_text().hsla())
        .child(content);
    dialog_shell(spec, body, actions, footer_leading, cx)
}

/// Dart's `_DialogShell` (`FileExplorerDialogFrame`): the card of
/// [`app_dialog`] with `body` placed as it is, for a dialog that pads and
/// styles its own content.
pub fn dialog_shell(
    spec: AppDialogSpec,
    body: impl IntoElement,
    actions: Vec<AnyElement>,
    footer_leading: Option<AnyElement>,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.global::<Theme>().palette();
    let accent = if spec.danger { p.error } else { p.primary };
    let divider = p.border_subtle().hsla();
    let line = move || div().h(px(1.0)).w_full().flex_none().bg(divider);
    let header = div()
        .debug_selector(|| "app-dialog-header".to_string())
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .size(px(28.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .border_1()
                .border_color(accent.with_alpha(0.35).hsla())
                .bg(accent.with_alpha(0.15).hsla())
                .child(svg().path(spec.icon.path()).size(px(15.0)).text_color(accent.hsla())),
        )
        .child(
            div()
                .ml(px(12.0))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.primary_text().hsla())
                .child(spec.title),
        );
    let footer = div()
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .map(|d| {
            // `Wrap(alignment: end, spacing: 10, runSpacing: 8)`.
            let actions = div().flex().flex_row().flex_wrap().justify_end().gap_x(px(10.0)).gap_y(px(8.0)).children(actions);
            match footer_leading {
                // The text takes what the buttons leave (`Expanded` beside `Flexible(flex: 0)`).
                Some(leading) => {
                    d.child(div().flex_1().min_w_0().mr(px(12.0)).child(leading)).child(actions.flex_none())
                }
                None => d.child(actions.flex_1()),
            }
        });
    swallow_mouse_down(
        div()
            .id("app-dialog")
            .w(px(spec.width))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(10.0))
            .border_1()
            .border_color(divider)
            .bg(p.surface.hsla())
            .shadow(vec![BoxShadow {
                color: Rgba8 { r: 0, g: 0, b: 0, a: 0x80 }.hsla(),
                offset: point(px(0.0), px(10.0)),
                blur_radius: px(20.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(header)
            .child(line())
            .child(body)
            .child(line())
            .child(footer),
    )
}

/// Centres a dialog card in the window, inside Dart's `insetPadding`
/// (40 px at the sides, 24 px above and below).
pub fn dialog_layer(card: impl IntoElement) -> Div {
    div().size_full().px(px(40.0)).py(px(24.0)).flex().items_center().justify_center().child(card)
}

/// What a dialog button is for (`FileExplorerDialogButton.primary` / `.danger`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppButtonKind {
    Plain,
    /// The main action, in the accent colour.
    Primary,
    /// A destructive action, in red.
    Danger,
}

/// How `_TerminalButton` draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonLook {
    pub background: Rgba8,
    /// The background under the pointer.
    pub hover_background: Rgba8,
    pub foreground: Rgba8,
    pub border: Rgba8,
    pub border_width: f32,
    /// Weight 600 instead of 500.
    pub bold: bool,
    pub opacity: f32,
}

pub fn button_look(kind: AppButtonKind, focused: bool, enabled: bool, p: &AppPalette) -> ButtonLook {
    let marked = match kind {
        AppButtonKind::Plain => None,
        AppButtonKind::Primary => Some(p.primary),
        AppButtonKind::Danger => Some(p.error),
    };
    let (background, hover_background, foreground, border) = match marked {
        Some(colour) => (colour.with_alpha(0.15), colour.with_alpha(0.15), colour, colour.with_alpha(0.7)),
        None => (p.surface_secondary(), p.border_subtle(), p.primary_text(), p.input_outline()),
    };
    // A disabled button takes no focus (`ExcludeFocus`).
    let focused = focused && enabled;
    ButtonLook {
        background,
        hover_background,
        foreground,
        border: if focused { p.ink() } else { border },
        border_width: if focused { 2.0 } else { 1.0 },
        bold: marked.is_some(),
        opacity: if enabled { 1.0 } else { 0.45 },
    }
}

type ButtonCallback = Rc<dyn Fn(&mut Window, &mut App)>;

/// The one dialog button of the app (`AppDialogButton`): plain, primary or
/// danger. Enter and Space activate it when it has the focus.
#[derive(IntoElement)]
pub struct AppButton {
    id: ElementId,
    label: SharedString,
    kind: AppButtonKind,
    expand: bool,
    enabled: bool,
    focus: Option<FocusHandle>,
    on_click: ButtonCallback,
}

pub fn app_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AppButton {
    AppButton {
        id: id.into(),
        label: label.into(),
        kind: AppButtonKind::Plain,
        expand: false,
        enabled: true,
        focus: None,
        on_click: Rc::new(on_click),
    }
}

impl AppButton {
    pub fn kind(mut self, kind: AppButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn primary(mut self) -> Self {
        self.kind = AppButtonKind::Primary;
        self
    }

    pub fn danger(mut self) -> Self {
        self.kind = AppButtonKind::Danger;
        self
    }

    /// Fills the available width with the label centred, for a button column.
    pub fn expand(mut self) -> Self {
        self.expand = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Uses the caller's focus handle, so a dialog can give this button the
    /// initial focus. Without it the button keeps a handle of its own.
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
}

impl RenderOnce for AppButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let handle = self.focus.unwrap_or_else(|| {
            let key = ElementId::NamedChild(Arc::new(self.id.clone()), SharedString::from("focus"));
            window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
        });
        let enabled = self.enabled;
        let look = button_look(self.kind, handle.is_focused(window), enabled, p);
        let (click, key) = (self.on_click.clone(), self.on_click);
        let selector = self.id.to_string();
        div()
            .debug_selector(|| selector)
            .id(self.id)
            .when(enabled, |d| d.track_focus(&handle).child(reveal_mark(&handle)))
            .px(px(14.0))
            .py(px(8.0))
            .when(self.expand, |d| d.w_full().flex().justify_center())
            .rounded(px(6.0))
            .border(px(look.border_width))
            .border_color(look.border.hsla())
            .bg(look.background.hsla())
            .text_size(px(12.5))
            .font_weight(if look.bold { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(look.foreground.hsla())
            .opacity(look.opacity)
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(look.hover_background.hsla()))
                    // gpui also clicks the focused element when Enter or
                    // Space is let go; the key has run the button already
                    // when it went down.
                    .on_click(move |e, window, cx| {
                        if !e.is_keyboard() {
                            click(window, cx);
                        }
                    })
                    .on_key_down(move |e: &KeyDownEvent, window, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            // A key still held from the dialog before must
                            // not press this one's focused button.
                            if !e.is_held {
                                key(window, cx);
                            }
                            cx.stop_propagation();
                        }
                    })
            })
            .child(self.label)
    }
}

/// A yes/no question (`showAppConfirm`).
#[derive(Clone, Debug)]
pub struct ConfirmSpec {
    pub title: SharedString,
    pub message: SharedString,
    /// A second, quieter paragraph.
    pub detail: Option<SharedString>,
    pub confirm_label: SharedString,
    pub cancel_label: SharedString,
    /// The confirm button is red and Cancel takes the initial focus.
    pub danger: bool,
    pub icon: Option<IconName>,
    /// `y` confirms and `n` cancels.
    pub letters: bool,
}

impl ConfirmSpec {
    pub fn new(title: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        ConfirmSpec {
            title: title.into(),
            message: message.into(),
            detail: None,
            confirm_label: "OK".into(),
            cancel_label: "Cancel".into(),
            danger: false,
            icon: None,
            letters: false,
        }
    }

    pub fn confirm_label(mut self, label: impl Into<SharedString>) -> Self {
        self.confirm_label = label.into();
        self
    }

    pub fn cancel_label(mut self, label: impl Into<SharedString>) -> Self {
        self.cancel_label = label.into();
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn letters(mut self) -> Self {
        self.letters = true;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The header icon: the one given, else a warning for a destructive
    /// question and a question mark otherwise.
    pub fn header_icon(&self) -> IconName {
        self.icon.unwrap_or(if self.danger { IconName::WarningAmberRounded } else { IconName::HelpOutline })
    }
}

type Answer = Rc<dyn Fn(bool, &mut Window, &mut App)>;

pub(crate) struct ConfirmDialog {
    spec: ConfirmSpec,
    cancel: FocusHandle,
    confirm: FocusHandle,
    answer: Answer,
}

#[cfg(test)]
impl ConfirmDialog {
    /// What is being asked (for the tests of what opens it).
    pub(crate) fn spec(&self) -> &ConfirmSpec {
        &self.spec
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let spec = &self.spec;
        let content = div()
            .flex()
            .flex_col()
            .child(div().font_weight(FontWeight::MEDIUM).child(spec.message.clone()))
            .when_some(spec.detail.clone(), |d, detail| {
                d.child(div().mt(px(6.0)).text_size(px(12.0)).text_color(p.text.hsla()).child(detail))
            });
        let (no, yes) = (self.answer.clone(), self.answer.clone());
        // Closed by view, not "the top modal": a second key press before the
        // next frame must not close the dialog underneath.
        let (this, also_this): (AnyView, AnyView) = (cx.entity().into(), cx.entity().into());
        let cancel = app_button("confirm-cancel", spec.cancel_label.clone(), move |window, cx| {
            close_modal_view(window, cx, &this);
            no(false, window, cx);
        })
        .focus(&self.cancel);
        let confirm = app_button("confirm-ok", spec.confirm_label.clone(), move |window, cx| {
            close_modal_view(window, cx, &also_this);
            yes(true, window, cx);
        })
        .focus(&self.confirm);
        let confirm = if spec.danger { confirm.danger() } else { confirm.primary() };
        let header =
            AppDialogSpec { title: spec.title.clone(), icon: spec.header_icon(), danger: spec.danger, width: DIALOG_WIDTH };
        let (first, second) = (self.cancel.clone(), self.confirm.clone());
        let (letters, by_letter) = (spec.letters, self.answer.clone());
        let by_letter_view: AnyView = cx.entity().into();
        dialog_layer(
            app_dialog(header, content, vec![cancel.into_any_element(), confirm.into_any_element()], None, cx)
                // Focus traversal between the two buttons.
                .on_key_down(move |e: &KeyDownEvent, window, cx| {
                    let key = e.keystroke.key.as_str();
                    if letters && !e.is_held && !e.keystroke.modifiers.modified() && matches!(key, "y" | "n") {
                        cx.stop_propagation();
                        close_modal_view(window, cx, &by_letter_view);
                        by_letter(key == "y", window, cx);
                    } else if matches!(key, "left" | "right" | "tab") {
                        let next = if first.is_focused(window) { &second } else { &first };
                        window.focus(next, cx);
                        cx.stop_propagation();
                    }
                }),
        )
    }
}

/// Asks a yes/no question. `on_result` gets `true` for the confirm button
/// and `false` for Cancel, Escape and a click outside; it is called exactly
/// once, after the dialog closed. With `danger` Cancel has the initial
/// focus, so a stray Enter does not confirm.
pub fn app_confirm(
    window: &mut Window,
    cx: &mut App,
    spec: ConfirmSpec,
    on_result: impl Fn(bool, &mut Window, &mut App) + 'static,
) {
    let answered = Cell::new(false);
    let answer: Answer = Rc::new(move |ok, window, cx| {
        if !answered.replace(true) {
            on_result(ok, window, cx);
        }
    });
    let cancel = cx.focus_handle().tab_stop(true);
    let confirm = cx.focus_handle().tab_stop(true);
    let initial = if spec.danger { cancel.clone() } else { confirm.clone() };
    let dismissed = answer.clone();
    let view: AnyView = cx.new(|_| ConfirmDialog { spec, cancel, confirm, answer }).into();
    let options =
        ModalOptions { on_dismiss: Some(Rc::new(move |window, cx| dismissed(false, window, cx))), ..Default::default() };
    open_modal_with(window, cx, view, initial, options);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nexus_core::settings::AppTheme;

    use super::*;
    use crate::shell::root::Root;
    use crate::shell::root::test_support::{modal_count, root_window};
    use crate::theme::palette::palette;

    #[test]
    fn button_colours_follow_darts_terminal_button() {
        let p = palette(AppTheme::Dracula);
        let plain = button_look(AppButtonKind::Plain, false, true, p);
        assert_eq!(plain.background, p.surface_secondary());
        assert_eq!(plain.hover_background, p.border_subtle());
        assert_eq!(plain.foreground, p.primary_text());
        assert_eq!((plain.border, plain.border_width), (p.input_outline(), 1.0));
        assert!(!plain.bold);
        assert_eq!(plain.opacity, 1.0);

        for (kind, colour) in [(AppButtonKind::Primary, p.primary), (AppButtonKind::Danger, p.error)] {
            let look = button_look(kind, false, true, p);
            assert_eq!(look.background, colour.with_alpha(0.15), "{kind:?}");
            // A marked button does not change under the pointer.
            assert_eq!(look.hover_background, look.background, "{kind:?}");
            assert_eq!(look.foreground, colour, "{kind:?}");
            assert_eq!((look.border, look.border_width), (colour.with_alpha(0.7), 1.0), "{kind:?}");
            assert!(look.bold, "{kind:?}");
        }

        // Focus: a 2 px ink border, whatever the kind.
        for kind in [AppButtonKind::Plain, AppButtonKind::Primary, AppButtonKind::Danger] {
            let look = button_look(kind, true, true, p);
            assert_eq!((look.border, look.border_width), (p.ink(), 2.0), "{kind:?}");
        }

        // Disabled: dimmed, and never drawn as focused.
        let off = button_look(AppButtonKind::Primary, true, false, p);
        assert_eq!(off.opacity, 0.45);
        assert_eq!((off.border, off.border_width), (p.primary.with_alpha(0.7), 1.0));
    }

    #[test]
    fn the_confirm_icon_follows_danger_unless_one_is_given() {
        assert_eq!(ConfirmSpec::new("t", "m").header_icon(), IconName::HelpOutline);
        assert_eq!(ConfirmSpec::new("t", "m").danger().header_icon(), IconName::WarningAmberRounded);
        assert_eq!(ConfirmSpec::new("t", "m").danger().icon(IconName::Logout).header_icon(), IconName::Logout);
        let spec = ConfirmSpec::new("t", "m");
        assert_eq!((spec.confirm_label.as_ref(), spec.cancel_label.as_ref(), spec.danger), ("OK", "Cancel", false));
    }

    type Answers = Rc<RefCell<Vec<(bool, usize)>>>;

    /// Opens a confirm; each answer is recorded with the number of modals
    /// open when it arrived.
    fn ask(spec: ConfirmSpec, cx: &mut VisualTestContext) -> Answers {
        let answers: Answers = Rc::default();
        let seen = answers.clone();
        cx.update(|window, cx| {
            app_confirm(window, cx, spec, move |ok, window, cx| {
                let open = window.root::<Root>().flatten().map(|r| r.read(cx).modal_count()).unwrap_or(99);
                seen.borrow_mut().push((ok, open));
            })
        });
        cx.run_until_parked();
        answers
    }

    fn click(selector: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is not drawn")).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn confirm_focuses_cancel_when_dangerous_and_confirm_otherwise(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        // Enter runs the focused button: a stray Enter must not confirm a
        // destructive question.
        let answers = ask(ConfirmSpec::new("Delete 3 sessions?", "They are removed permanently.").danger(), cx);
        assert_eq!(modal_count(&root, cx), 1);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(false, 0)]);

        let answers = ask(ConfirmSpec::new("Open 12 sessions?", "This starts 12 connections at once."), cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(true, 0)]);
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn enter_runs_the_focused_button(cx: &mut TestAppContext) {
        let (_root, cx) = root_window(cx);
        // Right moves from Cancel to the confirm button, Space activates too.
        let answers = ask(ConfirmSpec::new("t", "m").danger(), cx);
        cx.simulate_keystrokes("right space");
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(true, 0)]);
        // Left goes back, Tab moves on.
        let answers = ask(ConfirmSpec::new("t", "m"), cx);
        cx.simulate_keystrokes("left enter");
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(false, 0)]);
        let answers = ask(ConfirmSpec::new("t", "m").danger(), cx);
        cx.simulate_keystrokes("tab enter");
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(true, 0)]);
    }

    #[gpui::test]
    fn escape_and_the_barrier_answer_false_once(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let answers = ask(ConfirmSpec::new("t", "m"), cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(false, 0)], "Escape is a no, told after the dialog closed");
        // Keys after the answer change nothing.
        cx.simulate_keystrokes("enter escape");
        cx.run_until_parked();
        assert_eq!(answers.borrow().len(), 1);

        let answers = ask(ConfirmSpec::new("t", "m"), cx);
        cx.simulate_click(point(px(5.0), px(5.0)), Modifiers::default());
        cx.run_until_parked();
        assert_eq!(*answers.borrow(), vec![(false, 0)], "a click outside is a no");
        assert_eq!(modal_count(&root, cx), 0);
    }

    #[gpui::test]
    fn the_buttons_answer_and_close(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let answers = ask(ConfirmSpec::new("t", "m").danger().confirm_label("Delete"), cx);
        click("confirm-ok", cx);
        assert_eq!(*answers.borrow(), vec![(true, 0)]);
        let answers = ask(ConfirmSpec::new("t", "m"), cx);
        click("confirm-cancel", cx);
        assert_eq!(*answers.borrow(), vec![(false, 0)]);
        // A click on the card itself is not a click outside.
        let answers = ask(ConfirmSpec::new("t", "m"), cx);
        click("app-dialog-header", cx);
        assert!(answers.borrow().is_empty());
        assert_eq!(modal_count(&root, cx), 1);
    }

    #[gpui::test]
    fn footer_text_leaves_the_buttons_their_own_width(cx: &mut TestAppContext) {
        // `_DialogShell`: the leading text is `Expanded`, the actions are
        // `Flexible(flex: 0)`, so the buttons stay on one row at the right.
        struct Host(gpui::FocusHandle);
        impl gpui::Render for Host {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let button = |id: &'static str, label: &'static str| app_button(id, label, |_, _| {}).into_any_element();
                let actions = vec![button("b1", "Keep Both Files"), button("b2", "Replace Everything"), button("b3", "Cancel")];
                let spec = AppDialogSpec { title: "t".into(), icon: IconName::HelpOutline, danger: false, width: 460.0 };
                dialog_layer(
                    app_dialog(spec, gpui::div(), actions, Some(gpui::div().child("Esc").into_any_element()), cx)
                        .track_focus(&self.0),
                )
            }
        }
        let (_root, cx) = root_window(cx);
        let focus = cx.update(|_, cx| cx.focus_handle());
        let view = cx.update(|_, cx| cx.new(|_| Host(focus.clone())));
        cx.update(|window, cx| crate::widgets::dialog::open_modal(window, cx, view, focus));
        cx.run_until_parked();
        let card = cx.debug_bounds("app-dialog-header").expect("the header");
        let [b1, b2, b3] = ["b1", "b2", "b3"].map(|id| cx.debug_bounds(id).expect("a button"));
        assert_eq!((b1.top(), b2.top()), (b2.top(), b3.top()), "one row");
        assert!(b1.right() < b2.left() && b2.right() < b3.left());
        assert_eq!(f32::from(card.right() - b3.right()), 16.0, "right-aligned inside the footer padding");
    }

    #[gpui::test]
    fn a_disabled_button_ignores_clicks_and_keys(cx: &mut TestAppContext) {
        struct Host {
            focus: gpui::FocusHandle,
            taps: Rc<RefCell<Vec<&'static str>>>,
        }
        impl gpui::Render for Host {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let (off, on) = (self.taps.clone(), self.taps.clone());
                let actions = vec![
                    app_button("off", "Off", move |_, _| off.borrow_mut().push("off")).primary().enabled(false).into_any_element(),
                    app_button("on", "On", move |_, _| on.borrow_mut().push("on")).focus(&self.focus).into_any_element(),
                ];
                let spec = AppDialogSpec { title: "t".into(), icon: IconName::HelpOutline, danger: false, width: 460.0 };
                dialog_layer(app_dialog(spec, gpui::div(), actions, None, cx))
            }
        }
        let (_root, cx) = root_window(cx);
        let taps: Rc<RefCell<Vec<&'static str>>> = Rc::default();
        let focus = cx.update(|_, cx| cx.focus_handle().tab_stop(true));
        let view = cx.update(|_, cx| cx.new(|_| Host { focus: focus.clone(), taps: taps.clone() }));
        cx.update(|window, cx| crate::widgets::dialog::open_modal(window, cx, view, focus));
        cx.run_until_parked();
        click("off", cx);
        click("on", cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(*taps.borrow(), vec!["on", "on"]);
    }

    /// A button that stays where it is when pressed, and counts.
    struct Counter(Rc<RefCell<usize>>);

    impl Render for Counter {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let presses = self.0.clone();
            div().size_full().child(app_button("count", "Count", move |_, _| *presses.borrow_mut() += 1))
        }
    }

    // gpui clicks the focused element when Enter or Space is let go; the
    // button itself runs when the key goes down. A button that keeps the
    // focus must still run once.
    #[gpui::test]
    fn a_key_runs_a_button_that_keeps_the_focus_once(cx: &mut TestAppContext) {
        use crate::shell::root::test_support::press_and_release;
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::theme::Theme {
                app: nexus_core::settings::AppTheme::Dracula,
                terminal_mode: nexus_core::settings::TerminalThemeMode::FollowAppTheme,
            });
        });
        let presses: Rc<RefCell<usize>> = Rc::default();
        let count = presses.clone();
        let (_view, cx) = cx.add_window_view(|_, _| Counter(count));
        cx.run_until_parked();
        // A click presses it and gives it the focus.
        click("count", cx);
        assert_eq!(*presses.borrow(), 1);
        press_and_release(cx, "enter");
        assert_eq!(*presses.borrow(), 2);
        press_and_release(cx, "space");
        assert_eq!(*presses.borrow(), 3);
    }
}
