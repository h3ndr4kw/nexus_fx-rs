//! The compact bar under the Nexus terminals (`nexus_status_bar.dart`,
//! commit b9040a3): the active session's state, its target and whether it
//! is logged.

use gpui::{AnyElement, App, Window, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px, svg};
use nexus_core::connection::ConnectionStatus;
use nexus_core::settings::STATUS_BAR_FONT_SIZE_DEFAULT;
use nexus_core::workspace::SessionTarget;

use crate::assets::IconName;
use crate::shell::title_bar::dart_tooltip;
use crate::theme::palette::{AppPalette, Rgba8};

/// What the dot and the label say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarState {
    Connected,
    Connecting,
    /// A session that was connected and ended (`sessionEnd != null`).
    Ended,
    Disconnected,
}

pub fn bar_state(status: Option<&ConnectionStatus>) -> BarState {
    match status {
        Some(ConnectionStatus::Connected { .. }) => BarState::Connected,
        Some(ConnectionStatus::Connecting) => BarState::Connecting,
        Some(ConnectionStatus::Stopped { .. }) => BarState::Ended,
        Some(ConnectionStatus::Failed { .. }) | None => BarState::Disconnected,
    }
}

impl BarState {
    pub fn label(self) -> &'static str {
        match self {
            BarState::Connected => "Connected",
            BarState::Connecting => "Connecting...",
            BarState::Ended | BarState::Disconnected => "Disconnected",
        }
    }

    pub fn color(self, p: &AppPalette) -> Rgba8 {
        match self {
            BarState::Connected => p.success,
            BarState::Connecting => p.warning,
            BarState::Ended => p.error,
            BarState::Disconnected => p.muted(),
        }
    }
}

/// `_formatTarget`: `Local Shell`, or `user@host:port`, with ` via <jump>`.
pub fn target_text(t: &SessionTarget) -> String {
    if t.is_local {
        return "Local Shell".to_string();
    }
    let user = t.username.trim();
    let prefix = if user.is_empty() { String::new() } else { format!("{user}@") };
    let host_port = format!("{prefix}{}:{}", t.host, t.port);
    match t.jump_host.as_deref().map(str::trim).filter(|j| !j.is_empty()) {
        Some(jump) => format!("{host_port} via {jump}"),
        None => host_port,
    }
}

/// Everything in the bar scales from the configured font size; 11.5 is the
/// size the proportions were drawn at.
fn scale(font_size: f64) -> f32 {
    (font_size / STATUS_BAR_FONT_SIZE_DEFAULT) as f32
}

pub fn bar_height(font_size: f64) -> f32 {
    26.0 * scale(font_size)
}

/// What a bar `width` wide has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarItems {
    pub state_label: bool,
    pub log_badge: bool,
    pub encoding: bool,
}

/// Dart's thresholds: the state label from `300·k`, the Log badge from 380
/// (not scaled), `UTF-8` from `470·k`.
pub fn visible_items(width: f32, font_size: f64, has_log: bool) -> BarItems {
    let k = scale(font_size);
    BarItems { state_label: width >= 300.0 * k, log_badge: has_log && width >= 380.0, encoding: width >= 470.0 * k }
}

/// `Broadcast: On (n)` / `Off`, which shows and hides the Command Pane.
pub fn broadcast_control(
    open: bool,
    count: usize,
    font_size: f64,
    p: &AppPalette,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let suffix = if open && count > 0 { format!(" ({count})") } else { String::new() };
    div()
        .debug_selector(|| "nexus-status-broadcast".to_string())
        .id("nexus-status-broadcast")
        .flex_shrink_0()
        .ml(px(12.0))
        .px(px(4.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .text_size(px(font_size as f32))
        .when(open, |d| d.font_weight(FontWeight::SEMIBOLD))
        .text_color(if open { p.primary } else { p.dim_text(0.68) }.hsla())
        .hover(|s| s.bg(p.text.with_alpha(0.08).hsla()))
        .tooltip(dart_tooltip(if open {
            "Hide broadcast command pane (Ctrl+Shift+Space)"
        } else {
            "Show broadcast command pane (Ctrl+Shift+Space)"
        }))
        .on_click(move |_, window, cx| on_toggle(window, cx))
        .child(format!("Broadcast: {}{suffix}", if open { "On" } else { "Off" }))
        .into_any_element()
}

/// The bar for one session. `width` is the bar's own width at the last
/// paint (0 before the first one: everything shows).
pub fn render_status_bar(
    state: BarState,
    target: &SessionTarget,
    log_path: Option<String>,
    font_size: f64,
    width: f32,
    broadcast: AnyElement,
    p: &AppPalette,
) -> AnyElement {
    let k = scale(font_size);
    let fs = px(font_size as f32);
    let items = visible_items(if width > 0.0 { width } else { f32::MAX }, font_size, log_path.is_some());
    let color = state.color(p).hsla();
    let muted = p.dim_text(0.68).hsla();
    let badge = p.dim_text(0.72).hsla();
    // The local shell is always there: no dot and no state for it.
    let local = target.is_local;
    let target = target_text(target);
    let separator = move || div().flex_shrink_0().px(px(7.0)).text_size(px(11.0 * k)).text_color(muted).child("\u{2022}");
    let left = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .when(!local, |d| d.child(
            div()
                .debug_selector(|| "nexus-status-dot".to_string())
                .id("nexus-status-dot")
                .flex_shrink_0()
                .size(px(7.0 * k))
                .rounded_full()
                .bg(color)
                .tooltip(dart_tooltip(state.label())),
        ))
        .when(!local && items.state_label, |d| {
            d.child(
                div()
                    .debug_selector(|| "nexus-status-state".to_string())
                    .flex_shrink_0()
                    .ml(px(6.0))
                    .text_size(fs)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(state.label()),
            )
            .child(separator())
        })
        .when(!local && !items.state_label, |d| d.child(div().flex_shrink_0().w(px(8.0))))
        .child(
            div()
                .debug_selector(|| "nexus-status-target".to_string())
                .id("nexus-status-target")
                .min_w_0()
                .truncate()
                .font_family(crate::theme::MONO)
                .text_size(fs)
                .text_color(p.text.with_alpha(0.88).hsla())
                .tooltip(dart_tooltip(target.clone()))
                .child(target),
        )
        .when_some(log_path.filter(|_| items.log_badge), |d, path| {
            d.child(separator()).child(
                div()
                    .debug_selector(|| "nexus-status-log".to_string())
                    .id("nexus-status-log")
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .tooltip(dart_tooltip(path))
                    .child(svg().path(IconName::ArticleOutlined.path()).size(px(12.0 * k)).mr(px(4.0)).text_color(badge))
                    .child(div().text_size(fs).text_color(badge).child("Log")),
            )
        });
    div()
        .debug_selector(|| "nexus-status-bar".to_string())
        .flex_shrink_0()
        .h(px(bar_height(font_size)))
        .px(px(12.0))
        .flex()
        .flex_row()
        .items_center()
        .bg(p.surface.hsla())
        .border_t_1()
        .border_color(p.input_border.hsla())
        .child(left)
        .child(broadcast)
        .when(items.encoding, |d| {
            d.child(
                div()
                    .debug_selector(|| "nexus-status-encoding".to_string())
                    .flex_shrink_0()
                    .ml(px(12.0))
                    .font_family(crate::theme::MONO)
                    .text_size(px(11.0 * k))
                    .text_color(muted)
                    .child("UTF-8"),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette::palette;
    use nexus_core::connection::end::SessionEnd;
    use nexus_core::settings::AppTheme;

    fn ssh(username: &str, host: &str, port: u16, jump: Option<&str>) -> SessionTarget {
        SessionTarget { is_local: false, username: username.into(), host: host.into(), port, jump_host: jump.map(str::to_owned) }
    }

    #[test]
    fn target_text_formats() {
        let local = SessionTarget { is_local: true, username: String::new(), host: String::new(), port: 0, jump_host: None };
        assert_eq!(target_text(&local), "Local Shell");
        assert_eq!(target_text(&ssh("admin", "10.0.0.5", 22, None)), "admin@10.0.0.5:22");
        assert_eq!(target_text(&ssh("", "10.0.0.5", 2222, None)), "10.0.0.5:2222");
        assert_eq!(target_text(&ssh("  ", "10.0.0.5", 2222, None)), "10.0.0.5:2222");
        assert_eq!(target_text(&ssh("admin", "10.0.0.5", 22, Some("bastion"))), "admin@10.0.0.5:22 via bastion");
        assert_eq!(target_text(&ssh(" admin ", "10.0.0.5", 22, Some("  "))), "admin@10.0.0.5:22");
    }

    #[test]
    fn states_follow_the_connection() {
        let p = palette(AppTheme::Dracula);
        let connected = ConnectionStatus::Connected { used_fallback: false, via: None };
        assert_eq!(bar_state(Some(&connected)), BarState::Connected);
        assert_eq!((BarState::Connected.label(), BarState::Connected.color(p)), ("Connected", p.success));
        assert_eq!(bar_state(Some(&ConnectionStatus::Connecting)), BarState::Connecting);
        assert_eq!((BarState::Connecting.label(), BarState::Connecting.color(p)), ("Connecting...", p.warning));
        // A connect that failed never had a session: muted, like no status.
        let failed = ConnectionStatus::Failed { message: "x".into() };
        assert_eq!(bar_state(Some(&failed)), BarState::Disconnected);
        assert_eq!(bar_state(None), BarState::Disconnected);
        assert_eq!((BarState::Disconnected.label(), BarState::Disconnected.color(p)), ("Disconnected", p.muted()));
    }

    #[test]
    fn an_ended_session_is_disconnected_in_the_error_colour() {
        let p = palette(AppTheme::Dracula);
        let stopped = ConnectionStatus::Stopped { end: SessionEnd::exited(0) };
        assert_eq!(bar_state(Some(&stopped)), BarState::Ended);
        assert_eq!((BarState::Ended.label(), BarState::Ended.color(p)), ("Disconnected", p.error));
    }

    #[test]
    fn narrow_bars_drop_the_label_then_the_badge_then_utf8() {
        let all = BarItems { state_label: true, log_badge: true, encoding: true };
        assert_eq!(visible_items(470.0, 11.5, true), all);
        assert_eq!(visible_items(469.0, 11.5, true), BarItems { encoding: false, ..all });
        assert_eq!(visible_items(379.0, 11.5, true), BarItems { encoding: false, log_badge: false, ..all });
        assert_eq!(visible_items(300.0, 11.5, true), BarItems { encoding: false, log_badge: false, state_label: true });
        assert_eq!(visible_items(299.0, 11.5, true), BarItems { encoding: false, log_badge: false, state_label: false });
        // No log file, no badge.
        assert_eq!(visible_items(1000.0, 11.5, false), BarItems { log_badge: false, ..all });
    }

    #[test]
    fn a_larger_font_moves_the_thresholds() {
        // k = 23 / 11.5 = 2: the label from 600, UTF-8 from 940; the badge's
        // 380 does not scale.
        assert!(!visible_items(599.0, 23.0, true).state_label);
        assert!(visible_items(600.0, 23.0, true).state_label);
        assert!(!visible_items(939.0, 23.0, true).encoding);
        assert!(visible_items(940.0, 23.0, true).encoding);
        assert!(visible_items(380.0, 23.0, true).log_badge);
        assert_eq!(bar_height(11.5), 26.0);
        assert_eq!(bar_height(23.0), 52.0);
    }
}
