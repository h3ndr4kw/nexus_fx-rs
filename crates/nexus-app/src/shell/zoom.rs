//! The zoom of the whole window (`UiZoom` in Dart, `ui_zoom` in the
//! settings): everything is laid out in `window / zoom` and drawn back up.
//! gpui takes its scale from the platform window, so the factor lives in
//! the patched copy of its Windows crate (`vendor/README.md`).

/// Makes `zoom` the zoom of the app's windows. They are laid out anew when
/// it is another than before; the same zoom again costs nothing. Call it
/// on the UI thread.
pub fn apply(zoom: f64) {
    // The windows of a test are not the platform's.
    #[cfg(not(test))]
    gpui_windows::set_ui_zoom(zoom as f32);
    #[cfg(test)]
    let _ = zoom;
}
