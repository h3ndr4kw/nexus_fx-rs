//! Tab and Shift+Tab between the controls of a form.
//!
//! gpui keeps the order of the tab stops of a window (every handle made with
//! `tab_stop(true)` that is drawn, in the order drawn) but leaves the keys to
//! the window's root. gpui-component's own `Root` binds them; this app has a
//! root of its own, which calls [`advance`].

use std::sync::Arc;

use gpui::{
    App, Bounds, BoxShadow, Div, ElementId, FocusHandle, Global, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, ScrollHandle,
    SharedString, Stateful, Styled, Window, canvas, point, px,
};

use crate::theme::Theme;

/// Space kept between a control scrolled into view and the edge.
const REVEAL_MARGIN: f32 = 8.0;

/// The control Tab has just reached, until the scrolled part of the form it
/// is in has brought it into view.
#[derive(Default)]
struct Reveal {
    wanted: bool,
    at: Option<(FocusHandle, Bounds<Pixels>)>,
}

impl Global for Reveal {}

/// Moves the keyboard to the next (or previous) tab stop inside `container`,
/// going round at the ends. Without one the focus stays where it is.
pub fn advance(container: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    let start = window.focused(cx);
    // gpui walks the stops of the whole window: those behind a dialog are
    // stepped over. Nothing is drawn in between, so they never notice.
    let mut seen = Vec::new();
    loop {
        if forward { window.focus_next(cx) } else { window.focus_prev(cx) }
        let now = window.focused(cx);
        if now.as_ref().is_some_and(|now| container.contains(now, window)) {
            *cx.default_global::<Reveal>() = Reveal { wanted: true, at: None };
            return;
        }
        if seen.contains(&now) {
            if let Some(start) = start {
                window.focus(&start, cx);
            }
            return;
        }
        seen.push(now);
    }
}

/// Lies over a tab stop and tells [`reveal_in`] where it is.
pub fn reveal_mark(focus: &FocusHandle) -> impl IntoElement + use<> {
    let focus = focus.clone();
    canvas(
        move |bounds, window, cx| {
            if focus.is_focused(window) && cx.default_global::<Reveal>().wanted {
                *cx.default_global::<Reveal>() = Reveal { wanted: false, at: Some((focus, bounds)) };
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Drawn after a scrolled part of a form (`scroll`, holding `region`): when
/// Tab has reached a control in it that is out of view, scrolls to it.
pub fn reveal_in(region: &FocusHandle, scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let (region, scroll) = (region.clone(), scroll.clone());
    canvas(
        move |_, window, cx| {
            let Some((_, at)) = cx.default_global::<Reveal>().at.take_if(|(focus, _)| region.contains(focus, window)) else { return };
            let (view, margin) = (scroll.bounds(), px(REVEAL_MARGIN));
            let mut offset = scroll.offset();
            if at.top() < view.top() + margin {
                offset.y += view.top() + margin - at.top();
            } else if at.bottom() > view.bottom() - margin {
                offset.y -= at.bottom() - (view.bottom() - margin);
            } else {
                return;
            }
            offset.y = offset.y.clamp(-scroll.max_offset().y, px(0.0));
            if offset != scroll.offset() {
                scroll.set_offset(offset);
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

/// A clickable `div` that Tab stops at. gpui clicks the focused element for
/// Enter and Space, so `on_click` is all it needs; the ring shows only while
/// the keyboard is in use.
#[derive(IntoElement)]
pub struct KeyStop {
    id: ElementId,
    base: Stateful<Div>,
    focus: Option<FocusHandle>,
}

/// `id` is that of `base`.
pub fn key_stop(id: impl Into<ElementId>, base: Stateful<Div>) -> KeyStop {
    KeyStop { id: id.into(), base, focus: None }
}

impl KeyStop {
    /// Uses the caller's handle (one with `tab_stop(true)`).
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
}

impl RenderOnce for KeyStop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = cx.global::<Theme>().palette().primary.hsla();
        let handle = self.focus.unwrap_or_else(|| {
            let key = ElementId::NamedChild(Arc::new(self.id), SharedString::from("focus"));
            window.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone()
        });
        self.base.child(reveal_mark(&handle)).track_focus(&handle).focus_visible(move |s| {
            s.shadow(vec![BoxShadow { color: ring, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }])
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{TestAppContext, VisualTestContext, point, px};

    use crate::assets::IconName;
    use crate::explorer::dialogs::CustomSshDialog;
    use crate::runbook::name_dialog::{NameDialog, NameSpec};
    use crate::shell::root::test_support::{modal_count, press_and_release, root_window};
    use crate::widgets::menu::{MenuItem, show_popup_menu};

    type Typed = Rc<RefCell<Vec<(String, u16, String, String)>>>;

    /// Host, Port, Username, Password, the eye, Cancel, Connect.
    fn custom_ssh(cx: &mut VisualTestContext) -> Typed {
        let typed: Typed = Rc::default();
        let log = typed.clone();
        cx.update(|window, cx| {
            CustomSshDialog::open(window, cx, move |host, port, user, password, _, _| log.borrow_mut().push((host, port, user, password)))
        });
        cx.run_until_parked();
        typed
    }

    #[gpui::test]
    fn tab_goes_from_field_to_field(cx: &mut TestAppContext) {
        let (_root, cx) = root_window(cx);
        let typed = custom_ssh(cx);
        cx.simulate_input("h1");
        cx.simulate_keystrokes("tab ctrl-a");
        cx.simulate_input("2200");
        cx.simulate_keystrokes("tab ctrl-a");
        cx.simulate_input("me");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("pw");
        press_and_release(cx, "enter");
        assert_eq!(*typed.borrow(), [("h1".to_string(), 2200, "me".to_string(), "pw".to_string())]);
    }

    #[gpui::test]
    fn shift_tab_goes_back_and_wraps_to_the_buttons(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let typed = custom_ssh(cx);
        cx.simulate_input("h1");
        cx.simulate_keystrokes("shift-tab shift-tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert!(typed.borrow().is_empty(), "Cancel, not Connect");
    }

    /// Once round the dialog, with the controls of Settings behind it.
    #[gpui::test]
    fn tab_stays_in_the_dialog_on_top(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        root.update(cx, |r, cx| r.toggle_settings(cx));
        cx.run_until_parked();
        let typed = custom_ssh(cx);
        cx.simulate_input("h");
        cx.simulate_keystrokes("tab ctrl-a");
        cx.simulate_input("23");
        for _ in 0..6 {
            cx.simulate_keystrokes("tab");
        }
        cx.simulate_input("1");
        press_and_release(cx, "enter");
        assert_eq!(*typed.borrow(), [("h1".to_string(), 23, "root".to_string(), String::new())]);
    }

    /// A menu has nothing to go to: it keeps the keyboard.
    #[gpui::test]
    fn tab_in_a_menu_changes_nothing(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let picked = Rc::new(RefCell::new(0));
        let log = picked.clone();
        cx.update(|window, cx| {
            let item = MenuItem::Action {
                label: "Open".into(),
                icon: None,
                shortcut: None,
                enabled: true,
                danger: false,
                on_click: Rc::new(move |_, _| *log.borrow_mut() += 1),
            };
            show_popup_menu(window, cx, point(px(100.0), px(100.0)), vec![item]);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab shift-tab down enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert_eq!(*picked.borrow(), 1);
    }

    #[gpui::test]
    fn enter_on_the_cancel_of_a_name_dialog_cancels(cx: &mut TestAppContext) {
        let (root, cx) = root_window(cx);
        let made: Rc<RefCell<Vec<String>>> = Rc::default();
        let log = made.clone();
        cx.update(|window, cx| {
            let spec = NameSpec {
                title: "New Folder",
                icon: IconName::CreateNewFolderOutlined,
                note: "Location: x".into(),
                value: "lab".into(),
                placeholder: "Name",
                suffix: None,
                ok_label: "Create",
                input_key: "name",
            };
            NameDialog::open(window, cx, spec, move |name, _, _| log.borrow_mut().push(name));
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        press_and_release(cx, "enter");
        assert_eq!(modal_count(&root, cx), 0);
        assert!(made.borrow().is_empty());
    }
}
