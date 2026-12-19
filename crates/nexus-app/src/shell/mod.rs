//! The app shell: window frame, title bar, sidebar, pages and toasts.

pub mod resize_handle;
pub mod root;
pub mod sidebar;
pub mod notify;
pub mod shortcuts_dialog;
pub mod taskbar;
#[cfg(target_os = "windows")]
pub mod toast_windows;
pub mod title_bar;
pub mod toast;
pub mod transfer_bar;
pub mod zoom;
