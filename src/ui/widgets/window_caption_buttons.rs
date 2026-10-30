#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCaptionAction {
    Minimize,
    MaximizeOrRestore,
    Close,
}

pub struct WindowCaptionButtons;

impl WindowCaptionButtons {
    pub const BUTTONS: &'static [(&'static str, WindowCaptionAction)] = &[
        ("−", WindowCaptionAction::Minimize),
        ("□", WindowCaptionAction::MaximizeOrRestore),
        ("✕", WindowCaptionAction::Close),
    ];
}

#[cfg(target_os = "windows")]
mod win32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn GetActiveWindow() -> isize;
        pub fn GetForegroundWindow() -> isize;
        pub fn ShowWindowAsync(hwnd: isize, n_cmd_show: i32) -> i32;
        pub fn IsZoomed(hwnd: isize) -> i32;
    }

    pub const SW_MAXIMIZE: i32 = 3;
    pub const SW_RESTORE: i32 = 9;
}

#[cfg(feature = "gui")]
pub fn render_window_caption_buttons(
    window: &gpui::Window,
    palette: crate::theme::app_theme::AppPalette,
    cx: &mut gpui::Context<crate::ui::main_workspace::gpui_workspace::MainWorkspace>,
) -> gpui::Div {
    use gpui::prelude::*;
    use gpui::{div, px, rgb, FontWeight, MouseButton};

    #[cfg(target_os = "windows")]
    let is_maximized = window.is_maximized()
        || unsafe {
            let mut hwnd = win32::GetActiveWindow();
            if hwnd == 0 {
                hwnd = win32::GetForegroundWindow();
            }
            hwnd != 0 && win32::IsZoomed(hwnd) != 0
        };
    #[cfg(not(target_os = "windows"))]
    let is_maximized = window.is_maximized();

    let minimize_btn = div()
        .w(px(34.0))
        .h(px(26.0))
        .rounded(px(3.0))
        .cursor_pointer()
        .bg(rgb(palette.surface_color))
        .border_1()
        .border_color(rgb(palette.input_border_color))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(16.0))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(palette.text_primary))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_this, _ev, window, _cx| {
                window.minimize_window();
            }),
        )
        .child("−");

    let max_glyph = if is_maximized { "❐" } else { "□" };
    let maximize_btn = div()
        .w(px(34.0))
        .h(px(26.0))
        .rounded(px(3.0))
        .cursor_pointer()
        .bg(rgb(palette.surface_color))
        .border_1()
        .border_color(rgb(palette.input_border_color))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(palette.text_primary))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_this, _ev, window, cx| {
                #[cfg(target_os = "windows")]
                unsafe {
                    let mut hwnd = win32::GetActiveWindow();
                    if hwnd == 0 {
                        hwnd = win32::GetForegroundWindow();
                    }
                    if hwnd != 0 {
                        if win32::IsZoomed(hwnd) != 0 {
                            win32::ShowWindowAsync(hwnd, win32::SW_RESTORE);
                        } else {
                            win32::ShowWindowAsync(hwnd, win32::SW_MAXIMIZE);
                        }
                    } else {
                        window.zoom_window();
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    window.zoom_window();
                }
                cx.notify();
            }),
        )
        .child(max_glyph);

    let close_btn = div()
        .w(px(34.0))
        .h(px(26.0))
        .rounded(px(3.0))
        .cursor_pointer()
        .bg(rgb(palette.surface_color))
        .border_1()
        .border_color(rgb(palette.input_border_color))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(palette.error_color))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_this, _ev, window, cx| {
                window.remove_window();
                cx.quit();
            }),
        )
        .child("✕");

    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(minimize_btn)
        .child(maximize_btn)
        .child(close_btn)
}
