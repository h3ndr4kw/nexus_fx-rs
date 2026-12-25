//! The 38 px title bar with caption buttons (`main_screen.dart`
//! `_buildTitleBar`, `window_caption_buttons.dart`, `sidebar_icon.dart`).

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyView, App, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, div, px, svg,
};
use gpui_component::tooltip::Tooltip;

use crate::assets::IconName;
use crate::shell::resize_handle::PANEL_GAP;
use crate::shell::root::{Page, Root};
use crate::theme::{InterfaceFont, Theme};
use crate::theme::palette::{AppPalette, Rgba8};

/// The page switcher, with the same space above it as below it: the panels
/// begin where the title bar ends.
pub const HEIGHT: f32 = SWITCHER_HEIGHT + 2.0 * PANEL_GAP;
const SWITCHER_HEIGHT: f32 = 28.0;
pub const MINIMIZE_TOOLTIP: &str = "Minimize";
pub const CLOSE_TOOLTIP: &str = "Close";
pub const SESSION_MANAGER_TOOLTIP: &str = "Session Manager";
/// Dart's `Color(0xFFC42B1C)`, the close button hover fill.
const CLOSE_HOVER: Rgba8 = Rgba8::hex(0xC42B1C);
/// Tooltip `waitDuration` of the title bar buttons.
const TOOLTIP_WAIT: Duration = Duration::from_millis(500);

pub fn maximize_button(maximized: bool) -> (IconName, &'static str) {
    if maximized {
        (IconName::FilterNoneOutlined, "Restore")
    } else {
        (IconName::CropSquare, "Maximize")
    }
}

pub fn fullscreen_button(fullscreen: bool) -> (IconName, &'static str) {
    if fullscreen {
        (IconName::FullscreenExit, "Exit Full Screen (F11)")
    } else {
        (IconName::Fullscreen, "Full Screen (F11)")
    }
}

const RUNBOOK_TOOLTIP: &str = "Toggle Runbook Sidebar (Ctrl+Shift+B)";

pub fn sidebar_toggle_tooltip(visible: bool) -> &'static str {
    if visible { "Hide Sidebar (Ctrl+B)" } else { "Show Sidebar (Ctrl+B)" }
}

/// A Material `Tooltip` with Flutter's desktop defaults: white at 0.9 with
/// black text on dark themes, grey[700] at 0.9 with white text on light
/// ones; 12 px text, padding 8 x 4, min height 24, radius 4.
pub fn dart_tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| {
        // The click that opened a menu can come before the tooltip is due,
        // which would then cover the menu.
        if window.root::<Root>().flatten().is_some_and(|root| root.read(cx).menu_open()) {
            return gpui::AppContext::new(cx, |_| gpui::EmptyView).into();
        }
        tooltip_view(text.clone(), window, cx)
    }
}

/// The card of [`dart_tooltip`], also over a menu (for the menu's own buttons).
pub fn tooltip_view(text: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    let light = cx.global::<Theme>().palette().is_light;
    let (bg, fg) = if light {
        (Rgba8::hex(0x616161).with_alpha(0.9), Rgba8::WHITE)
    } else {
        (Rgba8::WHITE.with_alpha(0.9), Rgba8::BLACK)
    };
    // A tooltip is drawn outside the root's tree and so does not
    // inherit the root's font.
    let tooltip = Tooltip::new(text);
    let tooltip = match InterfaceFont::family(cx) {
        Some(family) => tooltip.font_family(family),
        None => tooltip,
    };
    tooltip
        .bg(bg.hsla())
        .text_color(fg.hsla())
        .border_0()
        .shadow_none()
        .rounded(px(4.0))
        .px(px(8.0))
        .py(px(4.0))
        .min_h(px(24.0))
        .text_size(px(12.0))
        .build(window, cx)
}

/// What the title bar shows; read from the root and the window each frame.
pub struct TitleBarState {
    pub title: SharedString,
    pub sidebar_visible: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    /// The runbook sidebar is shown; `None` off the Nexus page (no button).
    pub runbook: Option<bool>,
    /// The page shown: its button is in the primary colour.
    pub page: Page,
    /// The mode switcher names its pages ([`mode_labels_shown`]).
    pub mode_labels: bool,
}

/// The common hover button: transparent, `ink` at 0.1 on hover, radius 4;
/// the icon turns `ink` on hover.
fn hover_button(
    id: &'static str,
    p: &AppPalette,
    width: f32,
    icon: IconName,
    icon_size: f32,
    icon_color: Rgba8,
    tooltip: &'static str,
) -> gpui::Stateful<gpui::Div> {
    let ink = p.ink();
    div()
        .debug_selector(move || id.to_string())
        .id(id)
        .group(id)
        .w(px(width))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .hover(|s| s.bg(ink.with_alpha(0.1).hsla()))
        .tooltip(dart_tooltip(tooltip))
        .tooltip_show_delay(TOOLTIP_WAIT)
        .child(
            svg()
                .path(icon.path())
                .size(px(icon_size))
                .text_color(icon_color.hsla())
                .group_hover(id, |s| s.text_color(ink.hsla())),
        )
}

/// `_TitleBarBrand`: the bolt icon and the app name. Clicking them opens the
/// Session Manager from any page. It sits outside the drag area, whose
/// double-click (maximize) would otherwise delay every click here.
fn brand(title: SharedString, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let ink = p.ink();
    div()
        .debug_selector(|| "title-brand".to_string())
        .id("title-brand")
        .h(px(28.0))
        .ml(px(6.0))
        .px(px(6.0))
        // Capped, not flexible: the drag area keeps the rest of the bar.
        .max_w(px(260.0 - 6.0))
        .flex_shrink_0()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(ink.with_alpha(0.1).hsla()))
        .tooltip(dart_tooltip(SESSION_MANAGER_TOOLTIP))
        .tooltip_show_delay(TOOLTIP_WAIT)
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_sessions_dialog(window, cx)))
        .child(svg().path(IconName::Bolt.path()).size(px(18.0)).flex_shrink_0().text_color(p.primary.hsla()))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(p.primary_text().hsla())
                .child(title),
        )
}

fn divider(color: Rgba8) -> gpui::Div {
    div().w(px(1.0)).h(px(16.0)).bg(color.hsla())
}

fn tint(of: Page, shown: Page, p: &AppPalette) -> Rgba8 {
    if of == shown { p.primary } else { p.text }
}

/// Below this window width the mode switcher shows icons only, so that the
/// bar keeps room to drag the window by.
const MODE_LABELS_MIN_WIDTH: f32 = 900.0;

pub fn mode_labels_shown(window_width: f32) -> bool {
    window_width >= MODE_LABELS_MIN_WIDTH
}

/// One of the main pages in the mode switcher.
struct Mode {
    id: &'static str,
    icon: IconName,
    label: &'static str,
    tooltip: &'static str,
    page: Page,
}

const MODES: [Mode; 2] = [
    Mode { id: "title-terminal", icon: IconName::TerminalPrompt, label: "Terminal", tooltip: "Terminal (Alt+2)", page: Page::Nexus },
    Mode { id: "title-explorer", icon: IconName::FolderOutlined, label: "Explorer", tooltip: "File Explorer (Alt+3)", page: Page::FileExplorer },
];

/// The mode switcher beside the app's name: the main pages in one pill, the
/// shown one filled. Off both of them (Settings) none is. Not in the Dart
/// app (owner, 2026-12-24).
fn mode_switcher(shown: Page, labels: bool, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let ink = p.ink();
    let segments = MODES.map(|Mode { id, icon, label, tooltip, page }| {
        let active = page == shown;
        // The label is neutral: not every theme's primary is readable as text.
        let color = if active { p.primary_text() } else { p.text };
        div()
            .debug_selector(move || id.to_string())
            .id(id)
            .group(id)
            .h(px(22.0))
            .px(px(8.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .rounded(px(4.0))
            .text_size(px(12.0))
            .text_color(color.hsla())
            .map(|d| {
                if active {
                    d.bg(p.primary.with_alpha(0.16).hsla())
                } else {
                    d.hover(|s| s.bg(ink.with_alpha(0.1).hsla()).text_color(ink.hsla()))
                }
            })
            .tooltip(dart_tooltip(tooltip))
            .tooltip_show_delay(TOOLTIP_WAIT)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // Terminal again while it is shown: out of the picked group.
                // Alt+2 does not, as the broadcast target changes with it.
                if active && page == Page::Nexus {
                    this.show_every_tab(cx);
                }
                this.select_page(page, cx)
            }))
            .child(
                svg()
                    .path(icon.path())
                    .size(px(14.0))
                    .flex_shrink_0()
                    .text_color(tint(page, shown, p).hsla())
                    .when(!active, |s| s.group_hover(id, |s| s.text_color(ink.hsla()))),
            )
            .when(labels, |d| d.child(div().whitespace_nowrap().child(label)))
    });
    div()
        .debug_selector(|| "title-modes".to_string())
        .flex_shrink_0()
        .h(px(SWITCHER_HEIGHT))
        .px(px(2.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(p.input_border.with_alpha(0.7).hsla())
        .bg(p.surface.hsla())
        .children(segments)
}

pub fn render_title_bar(state: TitleBarState, p: &AppPalette, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let text = p.text;
    let (fs_icon, fs_tip) = fullscreen_button(state.fullscreen);
    let (max_icon, max_tip) = maximize_button(state.maximized);
    let sidebar_icon = if state.sidebar_visible { IconName::SidebarLeftOn } else { IconName::SidebarLeftOff };

    let close_id = "title-close";
    let close = div()
        .id(close_id)
        .group(close_id)
        .w(px(32.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .hover(|s| s.bg(CLOSE_HOVER.hsla()))
        .tooltip(dart_tooltip(CLOSE_TOOLTIP))
        .tooltip_show_delay(TOOLTIP_WAIT)
        .on_click(|_, window, cx| {
            window.defer(cx, |window, cx| {
                if let Some(Some(root)) = window.root::<crate::shell::root::Root>() {
                    root.update(cx, |root, cx| root.request_close(window, cx));
                }
            });
        })
        .child(
            svg()
                .path(IconName::Close.path())
                .size(px(14.0))
                .text_color(text.with_alpha(0.8).hsla())
                .group_hover(close_id, |s| s.text_color(Rgba8::WHITE.hsla())),
        );

    div()
        .h(px(HEIGHT))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .bg(p.background.hsla())
        .pr(px(12.0))
        .child(brand(state.title, p, cx))
        .child(divider(p.input_border.with_alpha(0.7)).flex_shrink_0().ml(px(4.0)).mr(px(10.0)))
        .child(mode_switcher(state.page, state.mode_labels, p, cx))
        // Drag area: the empty space up to the buttons, like a native
        // caption bar. The platform moves the window and toggles maximize
        // on double-click.
        .child(div().id("title-drag").flex_1().h_full().min_w_0().window_control_area(WindowControlArea::Drag))
        // The File Explorer page has no sidebar, so no button for it.
        .when(state.page != Page::FileExplorer, |d| {
            d.child(
                hover_button("title-sidebar", p, 32.0, sidebar_icon, 16.0, text, sidebar_toggle_tooltip(state.sidebar_visible))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_sidebar(cx))),
            )
        })
        .children(state.runbook.map(|visible| {
            let icon = if visible { IconName::SidebarRightOn } else { IconName::SidebarRightOff };
            div().ml(px(4.0)).child(hover_button("title-runbook", p, 32.0, icon, 16.0, text, RUNBOOK_TOOLTIP).on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| this.toggle_runbook(window, cx),
            )))
        }))
        .child(div().w(px(8.0)))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    hover_button("title-fullscreen", p, 32.0, fs_icon, 16.0, text, fs_tip)
                        .on_click(|_, window, _| window.toggle_fullscreen()),
                )
                .child(divider(p.input_border.with_alpha(0.7)))
                .child(
                    hover_button("title-settings", p, 32.0, IconName::SettingsOutlined, 17.0, tint(Page::Settings, state.page, p), "Settings (Alt+4)")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_settings(cx))),
                )
                .child(divider(p.input_border.with_alpha(0.7)))
                .child(
                    hover_button("title-minimize", p, 32.0, IconName::Remove, 14.0, text, MINIMIZE_TOOLTIP)
                        .on_click(|_, window, _| window.minimize_window()),
                )
                .child(
                    hover_button("title-maximize", p, 32.0, max_icon, 12.0, text, max_tip)
                        .on_click(|_, window, _| toggle_maximize(window)),
                )
                .child(close),
        )
}

/// Maximize, or restore when maximized. gpui's `zoom_window` only
/// maximizes on Windows, so restore goes through Win32 (the fix from the
/// pre-rebuild app, commit a1af8ca).
pub fn toggle_maximize(window: &mut Window) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        #[link(name = "user32")]
        unsafe extern "system" {
            fn ShowWindowAsync(hwnd: isize, n_cmd_show: i32) -> i32;
        }
        const SW_MAXIMIZE: i32 = 3;
        const SW_RESTORE: i32 = 9;
        let maximized = window.is_maximized();
        if let Ok(handle) = HasWindowHandle::window_handle(&*window)
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            let cmd = if maximized { SW_RESTORE } else { SW_MAXIMIZE };
            // SAFETY: the handle is this live window's HWND.
            unsafe { ShowWindowAsync(h.hwnd.get(), cmd) };
            return;
        }
    }
    window.zoom_window();
}

#[cfg(test)]
mod tests {
    use super::*;

    // window_caption_buttons_test.dart: "Tapping maximize button toggles
    // maximize and restore icons".
    #[test]
    fn maximize_button_shows_restore_when_maximized() {
        assert_eq!(maximize_button(false), (IconName::CropSquare, "Maximize"));
        assert_eq!(maximize_button(true), (IconName::FilterNoneOutlined, "Restore"));
    }

    // window_caption_buttons_test.dart / sidebar_icon_test.dart fullscreen cases.
    #[test]
    fn fullscreen_button_follows_state() {
        assert_eq!(fullscreen_button(false), (IconName::Fullscreen, "Full Screen (F11)"));
        assert_eq!(fullscreen_button(true), (IconName::FullscreenExit, "Exit Full Screen (F11)"));
    }

    #[test]
    fn sidebar_toggle_tooltip_follows_visibility() {
        assert_eq!(sidebar_toggle_tooltip(true), "Hide Sidebar (Ctrl+B)");
        assert_eq!(sidebar_toggle_tooltip(false), "Show Sidebar (Ctrl+B)");
    }

    #[test]
    fn caption_tooltips_match_dart() {
        assert_eq!(MINIMIZE_TOOLTIP, "Minimize");
        assert_eq!(CLOSE_TOOLTIP, "Close");
        // The brand's tooltip (`_TitleBarBrand`).
        assert_eq!(SESSION_MANAGER_TOOLTIP, "Session Manager");
    }
}
