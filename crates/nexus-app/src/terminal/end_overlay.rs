//! What covers an ended session's terminal (`session_end_overlay.dart`,
//! commit b9040a3): a dark scrim with Restart / Close Tab in the middle of
//! the pane and, after a failed connect, the error in a red box above them.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, relative, svg,
};
use nexus_core::connection::end::SessionEnd;
use nexus_core::terminal::input::Mods;

use crate::assets::IconName;
use crate::terminal::view::TerminalView;
use crate::theme::palette::Rgba8;

/// The two choices of the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndChoice {
    Restart,
    CloseTab,
}

/// The choice Enter runs when the overlay appears: Restart after a failed
/// connect (`_onConnectFailure`), Close Tab after a session's end
/// (`_showSessionEndOverlay`).
pub fn default_choice(error: bool) -> EndChoice {
    if error { EndChoice::Restart } else { EndChoice::CloseTab }
}

/// What a key does while the overlay is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndKeyAction {
    Run(EndChoice),
    Select(EndChoice),
}

/// `_handleKeyEvent` while `_isSessionStopped`: Enter, numpad Enter and
/// Space run the chosen button; Left, Right and Tab (without Ctrl or Alt)
/// move the choice; R with no modifier restarts. Everything else is not the
/// overlay's.
pub fn end_key(key: &str, mods: Mods, choice: EndChoice) -> Option<EndKeyAction> {
    let free = !(mods.ctrl || mods.alt);
    match key {
        "enter" | "space" => Some(EndKeyAction::Run(choice)),
        "left" if free => Some(EndKeyAction::Select(EndChoice::Restart)),
        "right" if free => Some(EndKeyAction::Select(EndChoice::CloseTab)),
        "tab" if free => Some(EndKeyAction::Select(match choice {
            EndChoice::Restart => EndChoice::CloseTab,
            EndChoice::CloseTab => EndChoice::Restart,
        })),
        "r" if free && !mods.shift && !mods.meta => Some(EndKeyAction::Run(EndChoice::Restart)),
        _ => None,
    }
}

/// The first button's label: "Reconnect" after a lost connection.
pub fn restart_label(end: Option<&SessionEnd>) -> &'static str {
    if end.is_some_and(SessionEnd::is_connection_lost) { "Reconnect" } else { "Restart" }
}

/// `SessionEndOverlay.errorTitle`: "Login failed" when the server refused
/// the credentials, otherwise "Connection failed" (host unreachable,
/// timeout, host key refused...).
pub fn error_title(message: &str) -> &'static str {
    const AUTH_HINTS: [&str; 6] = ["auth", "password", "permission denied", "publickey", "login", "credential"];
    let message = message.to_lowercase();
    if AUTH_HINTS.iter().any(|hint| message.contains(hint)) { "Login failed" } else { "Connection failed" }
}

/// `SessionEndOverlay.errorRed`.
pub const ERROR_RED: Rgba8 = Rgba8::hex(0xF2777A);
/// The message under the error title, and an idle button's text.
const LIGHT_TEXT: Rgba8 = Rgba8::hex(0xE6E8EB);
/// The theme's body font can be a terminal font; the overlay uses the UI font.
const UI_FONT: &str = "Segoe UI";

/// `_OverlayButton`'s colours. The overlay is the same on every theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonColors {
    pub fill: Rgba8,
    pub border: Rgba8,
    pub text: Rgba8,
}

/// Chosen: accent fill with dark text (the action Enter runs). Otherwise a
/// dark surface, a subtle outline and light text.
pub fn button_colors(chosen: bool) -> ButtonColors {
    if chosen {
        ButtonColors { fill: Rgba8::hex(0xA3C6FF), border: Rgba8::hex(0xA3C6FF), text: Rgba8::hex(0x1B2A44) }
    } else {
        ButtonColors { fill: Rgba8::hex(0x1C1F25), border: Rgba8::hex(0x33373E), text: LIGHT_TEXT }
    }
}

fn button(
    selector: &'static str,
    session: u64,
    label: &'static str,
    icon: Option<IconName>,
    choice: EndChoice,
    chosen: EndChoice,
    cx: &mut Context<TerminalView>,
) -> impl IntoElement + use<> {
    let colors = button_colors(choice == chosen);
    div()
        .debug_selector(move || selector.to_string())
        .id((selector, session))
        .h_full()
        .px(px(14.0))
        .flex()
        .flex_row()
        .items_center()
        .rounded(px(8.0))
        .border_1()
        .border_color(colors.border.hsla())
        .bg(colors.fill.hsla())
        .cursor_pointer()
        // The mouse moved onto a button: it becomes the chosen one, so mouse
        // and keyboard always agree on what Enter does.
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered {
                this.choose_end(choice, cx);
            }
        }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.run_end_choice(choice, cx)))
        .when_some(icon, |d, icon| d.child(svg().path(icon.path()).size(px(15.0)).mr(px(9.0)).text_color(colors.text.hsla())))
        .child(div().text_size(px(14.0)).font_weight(FontWeight::MEDIUM).text_color(colors.text.hsla()).child(label))
}

fn error_box(message: &str) -> impl IntoElement + use<> {
    div()
        .debug_selector(|| "session-end-error".to_string())
        .max_w(px(560.0))
        .mb(px(28.0))
        .pl(px(14.0))
        .pr(px(16.0))
        .py(px(12.0))
        .flex()
        .flex_row()
        .items_start()
        .rounded(px(8.0))
        .border_1()
        .border_color(ERROR_RED.hsla())
        .child(svg().path(IconName::ErrorOutline.path()).flex_shrink_0().size(px(18.0)).mt(px(1.0)).mr(px(10.0)).text_color(ERROR_RED.hsla()))
        .child(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ERROR_RED.hsla())
                        .child(error_title(message)),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_size(px(13.0))
                        .line_height(relative(1.4))
                        .text_color(LIGHT_TEXT.hsla())
                        .child(message.to_string()),
                ),
        )
}

/// The overlay over the terminal of session `session`: a black scrim at
/// 35 %, the optional error box and the two buttons, centred in the pane.
pub fn render_end_overlay(
    session: u64,
    end: Option<&SessionEnd>,
    error: Option<&str>,
    chosen: EndChoice,
    cx: &mut Context<TerminalView>,
) -> AnyElement {
    let buttons = div()
        .h(px(36.0))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_stretch()
        .gap(px(10.0))
        .child(button("session-end-restart", session, restart_label(end), Some(IconName::Refresh), EndChoice::Restart, chosen, cx))
        .child(button("session-end-close", session, "Close Tab", None, EndChoice::CloseTab, chosen, cx));
    div()
        .debug_selector(|| "session-end-overlay".to_string())
        .id(("session-end-overlay", session))
        .absolute()
        .inset_0()
        // Nothing under the overlay is clickable or scrollable; a click on
        // the scrim keeps R / Enter going to this tab.
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(this.focus_handle(), cx);
            }),
        )
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .bg(Rgba8::BLACK.with_alpha(0.35).hsla())
        .font_family(UI_FONT)
        .p(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .when_some(error, |d, message| d.child(error_box(message)))
        .child(buttons)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { ctrl: false, alt: false, shift: false, meta: false };

    #[test]
    fn a_failed_connect_defaults_to_restart_and_an_end_to_close_tab() {
        assert_eq!(default_choice(true), EndChoice::Restart);
        assert_eq!(default_choice(false), EndChoice::CloseTab);
    }

    #[test]
    fn enter_and_space_run_the_choice() {
        for key in ["enter", "space"] {
            assert_eq!(end_key(key, NONE, EndChoice::Restart), Some(EndKeyAction::Run(EndChoice::Restart)));
            assert_eq!(end_key(key, NONE, EndChoice::CloseTab), Some(EndKeyAction::Run(EndChoice::CloseTab)));
        }
        // Dart does not look at the modifiers for these.
        let shift = Mods { shift: true, ..NONE };
        assert_eq!(end_key("enter", shift, EndChoice::CloseTab), Some(EndKeyAction::Run(EndChoice::CloseTab)));
    }

    #[test]
    fn left_right_and_tab_move_the_choice() {
        for from in [EndChoice::Restart, EndChoice::CloseTab] {
            assert_eq!(end_key("left", NONE, from), Some(EndKeyAction::Select(EndChoice::Restart)));
            assert_eq!(end_key("right", NONE, from), Some(EndKeyAction::Select(EndChoice::CloseTab)));
        }
        assert_eq!(end_key("tab", NONE, EndChoice::Restart), Some(EndKeyAction::Select(EndChoice::CloseTab)));
        assert_eq!(end_key("tab", NONE, EndChoice::CloseTab), Some(EndKeyAction::Select(EndChoice::Restart)));
        // Shift+Tab toggles too: there are only two.
        let shift = Mods { shift: true, ..NONE };
        assert_eq!(end_key("tab", shift, EndChoice::Restart), Some(EndKeyAction::Select(EndChoice::CloseTab)));
    }

    #[test]
    fn plain_r_restarts_whatever_the_choice() {
        assert_eq!(end_key("r", NONE, EndChoice::CloseTab), Some(EndKeyAction::Run(EndChoice::Restart)));
        assert_eq!(end_key("r", NONE, EndChoice::Restart), Some(EndKeyAction::Run(EndChoice::Restart)));
        for mods in [Mods { ctrl: true, ..NONE }, Mods { alt: true, ..NONE }, Mods { shift: true, ..NONE }] {
            assert_eq!(end_key("r", mods, EndChoice::CloseTab), None);
        }
        assert_eq!(end_key("x", NONE, EndChoice::CloseTab), None);
        assert_eq!(end_key("escape", NONE, EndChoice::CloseTab), None);
    }

    #[test]
    fn ctrl_or_alt_arrows_are_left_alone() {
        for mods in [Mods { ctrl: true, ..NONE }, Mods { alt: true, ..NONE }] {
            for key in ["left", "right", "tab"] {
                assert_eq!(end_key(key, mods, EndChoice::Restart), None, "{key}");
            }
        }
    }

    // 'auth errors are titled Login failed, others Connection failed'
    #[test]
    fn auth_words_make_it_a_login_failure() {
        assert_eq!(error_title("Permission denied (publickey)."), "Login failed");
        assert_eq!(error_title("All authentication methods failed"), "Login failed");
        assert_eq!(error_title("Wrong PASSWORD"), "Login failed");
        assert_eq!(error_title("Connection refused"), "Connection failed");
        assert_eq!(error_title("Connection timed out"), "Connection failed");
    }

    // 'a dropped connection offers Reconnect'
    #[test]
    fn a_lost_connection_offers_reconnect() {
        assert_eq!(restart_label(Some(&SessionEnd::connection_lost(Some("Broken pipe")))), "Reconnect");
        assert_eq!(restart_label(Some(&SessionEnd::exited(0))), "Restart");
        assert_eq!(restart_label(Some(&SessionEnd::exited(130))), "Restart");
        assert_eq!(restart_label(None), "Restart");
    }

    // 'arrows move the selection, Enter runs it, colours follow'
    #[test]
    fn the_chosen_button_is_filled_with_the_accent() {
        let chosen = button_colors(true);
        assert_eq!((chosen.fill, chosen.border, chosen.text), (Rgba8::hex(0xA3C6FF), Rgba8::hex(0xA3C6FF), Rgba8::hex(0x1B2A44)));
        let idle = button_colors(false);
        assert_eq!((idle.fill, idle.border, idle.text), (Rgba8::hex(0x1C1F25), Rgba8::hex(0x33373E), Rgba8::hex(0xE6E8EB)));
        assert_eq!(ERROR_RED, Rgba8::hex(0xF2777A));
    }
}
