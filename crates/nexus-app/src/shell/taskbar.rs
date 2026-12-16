//! The progress bar on the window's taskbar button
//! (`transfer_taskbar_progress.dart`): the mean progress of the transfers,
//! in steps of one percent, and gone when none is under way.

use gpui::Window;

/// `floor(progress * 100)`, the step Dart sends; `None` takes the bar away.
pub fn step(progress: Option<f64>) -> Option<u32> {
    progress.map(|p| (p.clamp(0.0, 1.0) * 100.0).floor() as u32)
}

/// Puts `percent` on the taskbar button of `window`.
pub fn show(window: &Window, percent: Option<u32>) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            gpui_windows::set_taskbar_progress(h.hwnd.get(), percent.map(|p| f64::from(p) / 100.0));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, percent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_moves_in_whole_percent_and_goes_when_nothing_runs() {
        assert_eq!(step(None), None);
        assert_eq!(step(Some(0.0)), Some(0));
        assert_eq!(step(Some(0.376)), Some(37));
        assert_eq!(step(Some(0.999)), Some(99));
        assert_eq!(step(Some(1.0)), Some(100));
        assert_eq!(step(Some(2.0)), Some(100));
        assert_eq!(step(Some(-1.0)), Some(0));
    }
}
