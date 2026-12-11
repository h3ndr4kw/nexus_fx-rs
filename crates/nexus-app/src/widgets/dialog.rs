//! The draggable dialog frame and the modal stack (`draggable_dialog.dart`,
//! `showDialog`).

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, BoxShadow, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, SharedString, Size,
    StatefulInteractiveElement, Styled, Subscription, Window, div, point, px, size, svg,
};

use crate::assets::IconName;
use crate::shell::root::Root;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::Theme;
use crate::theme::palette::Rgba8;

/// Keyboard step, and the larger step with Shift (`_onHeaderKey`).
const STEP: f32 = 16.0;
const STEP_SHIFT: f32 = 64.0;
/// `insetPadding` of the Dart dialog, on every side.
const INSET: f32 = 20.0;
/// Title bar height.
const HEADER_HEIGHT: f32 = 38.0;

/// How far the dialog may move from centre on each axis: it stays inside
/// the window (a dialog larger than the window cannot move).
fn limits(window: Size<f32>, dialog: Size<f32>) -> (f32, f32) {
    (((window.width - dialog.width) / 2.0).max(0.0), ((window.height - dialog.height) / 2.0).max(0.0))
}

fn clamp_offset(offset: Point<f32>, window: Size<f32>, dialog: Size<f32>) -> Point<f32> {
    let (x, y) = limits(window, dialog);
    point(offset.x.clamp(-x, x), offset.y.clamp(-y, y))
}

/// Whether `key` is one the title bar moves the dialog with.
fn is_move_key(key: &str) -> bool {
    matches!(key, "left" | "right" | "up" | "down" | "home")
}

/// The new offset of a dialog moved with the keyboard (Alt+arrows, Alt+Home).
/// `key` is the gpui key name; `offset` is from the centred position.
pub fn move_dialog(offset: Point<f32>, key: &str, shift: bool, window: Size<f32>, dialog: Size<f32>) -> Point<f32> {
    let step = if shift { STEP_SHIFT } else { STEP };
    let moved = match key {
        "left" => point(offset.x - step, offset.y),
        "right" => point(offset.x + step, offset.y),
        "up" => point(offset.x, offset.y - step),
        "down" => point(offset.x, offset.y + step),
        "home" => point(0.0, 0.0),
        _ => return offset,
    };
    clamp_offset(moved, window, dialog)
}

/// The dialog's size in a window: the maximum, shrunk to fit the window
/// minus the inset, but never below the minimum.
fn dialog_size(viewport: Size<f32>, min: Size<f32>, max: Size<f32>) -> Size<f32> {
    size(
        (viewport.width - 2.0 * INSET).min(max.width).max(min.width),
        (viewport.height - 2.0 * INSET).min(max.height).max(min.height),
    )
}

/// What is behind an open modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// Black at 0.54 (`Colors.black54`), for dialogs.
    Dim,
    /// Nothing drawn, for popup menus.
    Clear,
}

/// How a modal behaves; the default is Dart's `showDialog`.
#[derive(Clone)]
pub struct ModalOptions {
    pub backdrop: Backdrop,
    /// A click on the barrier closes the modal (`barrierDismissible`).
    pub dismiss_on_barrier: bool,
    /// Focus to give back when the modal closes; `open_modal_with` fills in
    /// the focus at the time it opened.
    pub restore_focus: Option<FocusHandle>,
    /// Called after Escape or a click on the barrier closed the modal (not
    /// when the modal closed itself with `close_modal`).
    pub on_dismiss: Option<CloseCallback>,
}

impl Default for ModalOptions {
    fn default() -> Self {
        ModalOptions { backdrop: Backdrop::Dim, dismiss_on_barrier: true, restore_focus: None, on_dismiss: None }
    }
}

struct ModalEntry {
    view: AnyView,
    focus: FocusHandle,
    options: ModalOptions,
}

/// The dialogs open over the window, newest last. Held by `Root`, which
/// draws the top one above the body and focuses it.
#[derive(Default)]
pub struct ModalStack {
    entries: Vec<ModalEntry>,
    pending_focus: Option<FocusHandle>,
}

impl ModalStack {
    #[cfg(test)]
    pub fn push(&mut self, view: AnyView, focus: FocusHandle) {
        self.push_with(view, focus, ModalOptions::default());
    }

    pub fn push_with(&mut self, view: AnyView, focus: FocusHandle, options: ModalOptions) {
        self.pending_focus = Some(focus.clone());
        self.entries.push(ModalEntry { view, focus, options });
    }

    /// Closes the top modal; focus goes back to where it was when that modal
    /// opened, or to the modal below.
    pub fn pop(&mut self) {
        if let Some(popped) = self.entries.pop() {
            self.pending_focus = popped.options.restore_focus.or_else(|| self.entries.last().map(|e| e.focus.clone()));
        }
    }

    /// Closes `view` wherever it is in the stack (a dialog the core withdrew).
    /// Focus moves only when it was the top modal: to where it was when it
    /// opened, the modal below, or `fallback`.
    pub fn remove(&mut self, view: &AnyView, fallback: FocusHandle) {
        let Some(i) = self.entries.iter().position(|e| e.view.entity_id() == view.entity_id()) else {
            return;
        };
        let was_top = i + 1 == self.entries.len();
        let removed = self.entries.remove(i);
        // Modals above that would hand focus back to the removed one hand it
        // to where the removed one would have.
        for upper in &mut self.entries[i..] {
            if upper.options.restore_focus.as_ref() == Some(&removed.focus) {
                upper.options.restore_focus = removed.options.restore_focus.clone();
            }
        }
        if was_top {
            self.pending_focus =
                Some(removed.options.restore_focus.or_else(|| self.entries.last().map(|e| e.focus.clone())).unwrap_or(fallback));
        }
    }

    pub fn is_open(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Every open modal, oldest first: a menu or confirm opened from a
    /// dialog draws above it without hiding it.
    pub fn layers(&self) -> impl Iterator<Item = (&AnyView, &ModalOptions)> {
        self.entries.iter().map(|e| (&e.view, &e.options))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn top(&self) -> Option<(&AnyView, &ModalOptions)> {
        self.entries.last().map(|e| (&e.view, &e.options))
    }

    /// The handle to focus once, after a push or pop.
    pub fn take_focus_request(&mut self) -> Option<FocusHandle> {
        self.pending_focus.take()
    }

    /// Where the focus is about to go: set by a push or a pop and not
    /// carried out yet (that happens when the window is next drawn).
    pub fn queued_focus(&self) -> Option<FocusHandle> {
        self.pending_focus.clone()
    }
}

/// Opens `view` as a dialog on the window's modal stack and focuses `focus`.
pub fn open_modal(window: &mut Window, cx: &mut App, view: impl Into<AnyView>, focus: FocusHandle) {
    open_modal_with(window, cx, view, focus, ModalOptions::default());
}

/// Like [`open_modal`] without dimming the window (popup menus).
pub fn open_clear_modal(window: &mut Window, cx: &mut App, view: impl Into<AnyView>, focus: FocusHandle) {
    open_modal_with(window, cx, view, focus, ModalOptions { backdrop: Backdrop::Clear, ..Default::default() });
}

pub fn open_modal_with(
    window: &mut Window,
    cx: &mut App,
    view: impl Into<AnyView>,
    focus: FocusHandle,
    mut options: ModalOptions,
) {
    let view = view.into();
    if let Some(Some(root)) = window.root::<Root>() {
        // The focus only moves when the window is next drawn. A modal that
        // closed in this same update (a menu whose row opens a dialog, a
        // question followed by a dialog) has queued where the focus goes
        // back to, while the window still names that modal's own handle,
        // which is never drawn again. Giving the focus back to it later
        // would leave the keyboard dead.
        let focused = window.focused(cx);
        root.update(cx, |root, cx| {
            options.restore_focus = options.restore_focus.take().or_else(|| root.queued_modal_focus()).or(focused);
            root.push_modal(view, focus, options, cx)
        });
    }
}

/// Closes the top modal.
pub fn close_modal(window: &mut Window, cx: &mut App) {
    if let Some(Some(root)) = window.root::<Root>() {
        root.update(cx, |root, cx| root.pop_modal(cx));
    }
}

/// Closes `view` wherever it is in the stack; nothing happens when it is
/// not open (any more).
pub fn close_modal_view(window: &mut Window, cx: &mut App, view: &AnyView) {
    if let Some(Some(root)) = window.root::<Root>() {
        root.update(cx, |root, cx| root.remove_modal(view, cx));
    }
}

/// Keeps every mouse button press inside a card from reaching the barrier
/// behind it (which would close the modal).
pub fn swallow_mouse_down<E: InteractiveElement>(element: E) -> E {
    element
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
}

type Action = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A dialog with a draggable title bar. Alt+arrows nudge it (Alt+Shift for
/// bigger steps), Alt+Home and a double click on the title bar recentre it.
pub type CloseCallback = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct DraggableDialog {
    title: SharedString,
    icon: Option<(IconName, Option<Rgba8>)>,
    actions: Vec<Action>,
    content: AnyView,
    on_close: Option<CloseCallback>,
    min: Size<f32>,
    max: Size<f32>,
    /// The card's corner radius.
    radius: f32,
    /// From the centred position.
    offset: Point<f32>,
    /// Pointer and offset when the title bar drag started.
    drag: Option<(Point<Pixels>, Point<f32>)>,
    header_focus: FocusHandle,
    /// Sizes at the last render, for clamping outside of it.
    last_window: Size<f32>,
    last_dialog: Size<f32>,
    _subscriptions: Vec<Subscription>,
}

impl DraggableDialog {
    pub fn new(
        title: impl Into<SharedString>,
        content: impl Into<AnyView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let header_focus = cx.focus_handle().tab_stop(true);
        let subscriptions = vec![
            cx.on_focus(&header_focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&header_focus, window, |_, _, cx| cx.notify()),
        ];
        DraggableDialog {
            title: title.into(),
            icon: None,
            actions: Vec::new(),
            content: content.into(),
            on_close: None,
            min: size(700.0, 500.0),
            max: size(950.0, 650.0),
            radius: 8.0,
            offset: point(0.0, 0.0),
            drag: None,
            header_focus,
            last_window: size(0.0, 0.0),
            last_dialog: size(0.0, 0.0),
            _subscriptions: subscriptions,
        }
    }

    /// The card's corner radius: 8 unless the dialog draws its own card
    /// in Dart (session Properties: 10).
    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    #[cfg(test)]
    pub(crate) fn radius(&self) -> f32 {
        self.radius
    }

    /// Icon before the title, in `color` (default: the primary colour).
    pub fn icon(mut self, icon: IconName, color: Option<Rgba8>) -> Self {
        self.icon = Some((icon, color));
        self
    }

    /// Buttons before the close button.
    #[allow(dead_code)] // an option no dialog uses at present
    pub fn action(mut self, action: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.actions.push(Rc::new(action));
        self
    }

    /// What the close button does; default closes the top modal.
    #[allow(dead_code)] // an option no dialog uses at present
    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.min = size(width, height);
        self
    }

    pub fn max_size(mut self, width: f32, height: f32) -> Self {
        self.max = size(width, height);
        self
    }

    /// The handle to hand to [`open_modal`]: the title bar.
    pub fn focus_handle(&self) -> FocusHandle {
        self.header_focus.clone()
    }

    /// Opens a dialog built by `build`, with the title bar focused.
    #[allow(dead_code)] // the dialogs open themselves through `open_modal`
    pub fn open(window: &mut Window, cx: &mut App, build: impl FnOnce(&mut Window, &mut Context<Self>) -> Self) {
        let dialog: Entity<Self> = cx.new(|cx| build(window, cx));
        let focus = dialog.read(cx).focus_handle();
        open_modal(window, cx, dialog, focus);
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Alt is required: the content uses plain arrows and Home, and the
        // title bar can hold focus when the dialog opens.
        let key = e.keystroke.key.as_str();
        if !self.header_focus.is_focused(window) || !e.keystroke.modifiers.alt || !is_move_key(key) {
            return;
        }
        self.offset = move_dialog(self.offset, key, e.keystroke.modifiers.shift, self.last_window, self.last_dialog);
        cx.stop_propagation();
        cx.notify();
    }

    fn on_header_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        if e.click_count >= 2 {
            self.offset = point(0.0, 0.0);
            self.drag = None;
        } else {
            self.drag = Some((e.position, self.offset));
        }
        cx.notify();
    }

    fn on_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((start, from)) = self.drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let moved = point(from.x + f32::from(e.position.x - start.x), from.y + f32::from(e.position.y - start.y));
        let clamped = clamp_offset(moved, self.last_window, self.last_dialog);
        if clamped != self.offset {
            self.offset = clamped;
            cx.notify();
        }
    }

    fn close(on_close: Option<CloseCallback>, window: &mut Window, cx: &mut App) {
        match on_close {
            Some(f) => f(window, cx),
            None => close_modal(window, cx),
        }
    }

    fn render_header(&self, focused: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.global::<Theme>().palette();
        let ink = p.ink();
        let bar_border = if focused { p.primary } else { p.input_border };
        let this = cx.entity();
        let mut header = div()
            .id("dialog-header")
            .track_focus(&self.header_focus)
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .px(px(14.0))
            .flex()
            .flex_row()
            .items_center()
            .cursor_move()
            .bg(p.surface_secondary().hsla())
            .border_b(px(if focused { 2.0 } else { 1.0 }))
            .border_color(bar_border.hsla())
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.on_key(e, window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| this.on_header_down(e, cx)));
        if let Some((icon, color)) = self.icon {
            header = header.child(
                svg()
                    .path(icon.path())
                    .size(px(16.0))
                    .flex_shrink_0()
                    .mr(px(8.0))
                    .text_color(color.unwrap_or(p.primary).hsla()),
            );
        }
        let actions: Vec<AnyElement> = self.actions.iter().map(|a| a(window, cx)).collect();
        header
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.primary_text().hsla())
                    .child(self.title.clone()),
            )
            .children(actions)
            .child(
                div()
                    .id("dialog-close")
                    .w(px(28.0))
                    .h(px(28.0))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(ink.with_alpha(0.1).hsla()))
                    .tooltip(dart_tooltip("Close"))
                    // The title bar's mouse down must not start a drag.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        let on_close = this.read(cx).on_close.clone();
                        Self::close(on_close, window, cx);
                    })
                    .child(svg().path(IconName::Close.path()).size(px(16.0)).text_color(p.text.hsla())),
            )
    }
}

impl Render for DraggableDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let viewport = window.viewport_size();
        let viewport = size(f32::from(viewport.width), f32::from(viewport.height));
        let dialog = dialog_size(viewport, self.min, self.max);
        self.last_window = viewport;
        self.last_dialog = dialog;
        // A resize can leave the dialog outside the window.
        self.offset = clamp_offset(self.offset, viewport, dialog);
        let focused = self.header_focus.is_focused(window);

        let card = div()
            .relative()
            .left(px(self.offset.x))
            .top(px(self.offset.y))
            .w(px(dialog.width))
            .h(px(dialog.height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(self.radius))
            .bg(p.surface.hsla())
            .border_1()
            .border_color(p.input_border.hsla())
            .shadow(vec![BoxShadow {
                // Colors.black54
                color: Rgba8 { r: 0, g: 0, b: 0, a: 0x8A }.hsla(),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(2.0),
                inset: false,
            }])
            .child(self.render_header(focused, window, cx))
            .child(div().flex_1().min_h_0().child(self.content.clone()));
        // Clicks inside never reach the barrier.
        let card = swallow_mouse_down(card);

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.on_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point, size};
    use nexus_core::settings::{AppTheme, TerminalThemeMode};

    #[gpui::test]
    fn removing_a_lower_modal_passes_its_restore_focus_up(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let (base, lower, upper, fallback) = (cx.focus_handle(), cx.focus_handle(), cx.focus_handle(), cx.focus_handle());
            let view_a: AnyView = cx.new(|_| gpui::Empty).into();
            let view_b: AnyView = cx.new(|_| gpui::Empty).into();
            let mut stack = ModalStack::default();
            stack.push_with(view_a.clone(), lower.clone(), ModalOptions { restore_focus: Some(base.clone()), ..Default::default() });
            stack.push_with(view_b, upper, ModalOptions { restore_focus: Some(lower), ..Default::default() });
            stack.take_focus_request();
            stack.remove(&view_a, fallback);
            assert!(stack.take_focus_request().is_none(), "focus stays on the top modal");
            assert_eq!(stack.top().and_then(|(_, o)| o.restore_focus.clone()), Some(base));
        });
    }

    const WINDOW: (f32, f32) = (1400.0, 1000.0);
    const DIALOG: (f32, f32) = (300.0, 200.0);

    fn mv(offset: Point<f32>, key: &str, shift: bool) -> Point<f32> {
        move_dialog(offset, key, shift, size(WINDOW.0, WINDOW.1), size(DIALOG.0, DIALOG.1))
    }

    // draggable_dialog_test.dart: Alt+Right moves 16, Shift+Alt+Down 64 more,
    // Alt+Home resets.
    #[test]
    fn alt_arrows_step_16_shift_steps_64_home_resets() {
        let start = point(0.0, 0.0);
        let a = mv(start, "right", false);
        assert_eq!(a, point(16.0, 0.0));
        let b = mv(a, "down", true);
        assert_eq!(b, point(16.0, 64.0));
        assert_eq!(mv(b, "left", false), point(0.0, 64.0));
        assert_eq!(mv(b, "up", true), point(16.0, 0.0));
        assert_eq!(mv(b, "home", false), start);
    }

    #[test]
    fn other_keys_do_not_move() {
        let at = point(10.0, 20.0);
        assert_eq!(mv(at, "a", false), at);
        assert_eq!(mv(at, "enter", true), at);
        assert!(is_move_key("home") && !is_move_key("enter"));
    }

    #[test]
    fn the_dialog_stays_inside_the_window() {
        // Centred 300x200 in 1400x1000: 550 left/right, 400 up/down of room.
        assert_eq!(mv(point(545.0, 0.0), "right", false), point(550.0, 0.0));
        assert_eq!(mv(point(0.0, -395.0), "up", true), point(0.0, -400.0));
        // A dialog bigger than the window cannot move.
        let big = move_dialog(point(0.0, 0.0), "right", false, size(500.0, 400.0), size(900.0, 600.0));
        assert_eq!(big, point(0.0, 0.0));
    }

    #[test]
    fn dialog_size_follows_the_dart_constraints() {
        let (min, max) = (size(700.0, 500.0), size(950.0, 650.0));
        assert_eq!(dialog_size(size(1280.0, 780.0), min, max), size(950.0, 650.0));
        assert_eq!(dialog_size(size(900.0, 600.0), min, max), size(860.0, 560.0));
        // Below the minimum plus inset the minimum wins (the window clips it).
        assert_eq!(dialog_size(size(800.0, 500.0), min, max), size(760.0, 500.0));
    }

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    fn set_theme(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(Theme { app: AppTheme::Dracula, terminal_mode: TerminalThemeMode::FollowAppTheme }));
    }

    // draggable_dialog_test.dart end to end: plain arrows and Home do nothing,
    // Alt+arrows move, Alt+Shift moves further, Alt+Home resets.
    #[gpui::test]
    fn the_title_bar_moves_with_alt_arrows_only(cx: &mut TestAppContext) {
        set_theme(cx);
        let (dialog, cx) = cx.add_window_view(|window, cx| {
            let content = cx.new(|_| Blank);
            DraggableDialog::new("Probe", content, window, cx).min_size(300.0, 200.0).max_size(300.0, 200.0)
        });
        let focus = dialog.read_with(cx, |d, _| d.focus_handle());
        cx.update(|window, cx| window.focus(&focus, cx));
        let offset = |cx: &mut gpui::VisualTestContext| dialog.read_with(cx, |d, _| d.offset);

        cx.simulate_keystrokes("right down home");
        assert_eq!(offset(cx), point(0.0, 0.0));
        cx.simulate_keystrokes("alt-right");
        assert_eq!(offset(cx), point(16.0, 0.0));
        cx.simulate_keystrokes("alt-shift-down");
        assert_eq!(offset(cx), point(16.0, 64.0));
        cx.simulate_keystrokes("alt-home");
        assert_eq!(offset(cx), point(0.0, 0.0));
    }

    #[gpui::test]
    fn the_stack_tracks_open_dialogs_and_asks_for_focus_once(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Blank);
        cx.update(|_, cx| {
            let mut stack = ModalStack::default();
            assert!(!stack.is_open());
            let (view, focus) = (cx.new(|_| Blank), cx.focus_handle());
            stack.push(view.into(), focus.clone());
            assert!(stack.is_open());
            assert!(stack.top().map(|(_, o)| o.backdrop) == Some(Backdrop::Dim));
            assert_eq!(stack.take_focus_request(), Some(focus.clone()));
            assert!(stack.take_focus_request().is_none());
            stack.push_with(
                cx.new(|_| Blank).into(),
                cx.focus_handle(),
                ModalOptions { backdrop: Backdrop::Clear, ..Default::default() },
            );
            assert!(stack.top().map(|(_, o)| o.backdrop) == Some(Backdrop::Clear));
            stack.pop();
            // The dialog below gets its focus back.
            assert_eq!(stack.take_focus_request(), Some(focus.clone()));
            stack.pop();
            assert!(!stack.is_open());
        });
    }
}
