//! NexusFX patch: the progress bar on a window's taskbar button
//! (`ITaskbarList3`), which Dart's `window_manager.setProgressBar` draws.

use windows::Win32::{
    Foundation::HWND,
    System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    UI::Shell::{ITaskbarList3, TBPF_NOPROGRESS, TBPF_NORMAL, TaskbarList},
};

/// Shows `progress` (0 to 1) on the taskbar button of the window `hwnd`, or
/// takes the bar away when it is `None`. Call it on the UI thread, where COM
/// is up. Returns whether the shell took it.
pub fn set_taskbar_progress(hwnd: isize, progress: Option<f64>) -> bool {
    const TOTAL: u64 = 10_000;
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    // SAFETY: the shell's own COM object, used on the thread that made it.
    unsafe {
        let Ok(list) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER) else {
            return false;
        };
        if list.HrInit().is_err() {
            return false;
        }
        match progress {
            Some(progress) => {
                let done = (progress.clamp(0.0, 1.0) * TOTAL as f64) as u64;
                list.SetProgressState(hwnd, TBPF_NORMAL).is_ok() && list.SetProgressValue(hwnd, done, TOTAL).is_ok()
            }
            None => list.SetProgressState(hwnd, TBPF_NOPROGRESS).is_ok(),
        }
    }
}
