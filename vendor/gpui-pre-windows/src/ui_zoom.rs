//! NexusFX patch: one factor on top of the display's scale, as a browser
//! zooms a page. A window is laid out in `physical size / (dpi scale *
//! zoom)` and drawn back up.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui_util::ResultExt;
use windows::{
    Win32::{
        Foundation::*,
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{EnumThreadWindows, GetClassNameW, PostMessageW, WM_USER},
    },
    core::{BOOL, w},
};

/// The bits of 1.0.
static UI_ZOOM: AtomicU32 = AtomicU32::new(0x3f80_0000);

pub(crate) const WM_GPUI_UI_ZOOM_CHANGED: u32 = WM_USER + 20;

/// The zoom every window of the app is drawn with.
pub fn ui_zoom() -> f32 {
    f32::from_bits(UI_ZOOM.load(Ordering::Relaxed))
}

/// Sets the zoom and tells the gpui windows of the calling thread, which
/// take it at their next message. Call it on the UI thread.
pub fn set_ui_zoom(zoom: f32) {
    if !(zoom.is_finite() && zoom > 0.0) || zoom == ui_zoom() {
        return;
    }
    UI_ZOOM.store(zoom.to_bits(), Ordering::Relaxed);
    // A thread without windows (before the first is made) is no error.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(tell_window), LPARAM(0)) };
}

unsafe extern "system" fn tell_window(hwnd: HWND, _: LPARAM) -> BOOL {
    let mut class_name = [0u16; 32];
    let length = unsafe { GetClassNameW(hwnd, &mut class_name) } as usize;
    let window_class = w!("Zed::Window");
    if class_name.get(..length) == Some(unsafe { window_class.as_wide() }) {
        unsafe { PostMessageW(Some(hwnd), WM_GPUI_UI_ZOOM_CHANGED, WPARAM(0), LPARAM(0)).log_err() };
    }
    TRUE
}
