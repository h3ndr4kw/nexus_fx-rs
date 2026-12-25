//! How much a folder of this computer holds, for the Size column. Not in
//! Dart, which writes `[DIR]` (owner, 2026-12-25).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The sizes of all files below `dir`. `None` when `dir` cannot be read, or
/// when `stop` was set meanwhile. What cannot be read further down is left
/// out, and links are not followed.
///
/// Blocking, for minutes in a large folder: call it off the UI thread.
pub fn folder_size(dir: &Path, stop: &AtomicBool) -> Option<u64> {
    if std::fs::symlink_metadata(dir).ok()?.file_type().is_symlink() {
        return None;
    }
    let _quietly = LowPriority::new();
    let mut bytes = 0u64;
    let mut open = vec![std::fs::read_dir(dir).ok()?];
    while let Some(list) = open.last_mut() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let Some(item) = list.next() else {
            open.pop();
            continue;
        };
        // On Windows these come with the listing: no file is opened.
        let Some(meta) = item.as_ref().ok().and_then(|item| item.metadata().ok()) else { continue };
        if meta.is_file() {
            bytes = bytes.saturating_add(meta.len());
        } else if meta.is_dir()
            && !only_in_a_cloud(&meta)
            && let Ok(item) = item
            && let Ok(list) = std::fs::read_dir(item.path())
        {
            open.push(list);
        }
    }
    Some(bytes)
}

/// A folder whose list is still in the cloud: looking into it would fetch it.
#[cfg(windows)]
fn only_in_a_cloud(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    meta.file_attributes() & (RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
fn only_in_a_cloud(_: &std::fs::Metadata) -> bool {
    false
}

/// While it lives, this thread gives way to all others, at the disk too.
struct LowPriority {
    #[cfg(windows)]
    set: bool,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> *mut std::ffi::c_void;
    fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
}

impl LowPriority {
    fn new() -> LowPriority {
        LowPriority {
            // `THREAD_MODE_BACKGROUND_BEGIN`; it fails in a thread that is in this mode already.
            // SAFETY: the handle is the calling thread's own and needs no closing.
            #[cfg(windows)]
            set: unsafe { SetThreadPriority(GetCurrentThread(), 0x1_0000) != 0 },
        }
    }
}

impl Drop for LowPriority {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.set {
            // `THREAD_MODE_BACKGROUND_END`.
            // SAFETY: as above.
            unsafe { SetThreadPriority(GetCurrentThread(), 0x2_0000) };
        }
    }
}

/// Whether `path` is on another computer: a share, or a drive that is one.
pub fn on_network(path: &str) -> bool {
    if path.starts_with(r"\\") || path.starts_with("//") {
        return true;
    }
    match path.as_bytes() {
        #[cfg(windows)]
        [letter, b':', ..] => crate::files::local::drive_kind(*letter as char) == crate::files::DriveKind::Network,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(dir: &Path) -> Option<u64> {
        folder_size(dir, &AtomicBool::new(false))
    }

    #[test]
    fn a_folder_is_as_large_as_all_it_holds() {
        let home = tempfile::tempdir().unwrap();
        let deep = home.path().join("a").join("b");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir(home.path().join("empty")).unwrap();
        std::fs::write(home.path().join("one"), [0; 5]).unwrap();
        std::fs::write(home.path().join("a").join("two"), [0; 70]).unwrap();
        std::fs::write(deep.join("three"), [0; 900]).unwrap();
        assert_eq!(size(home.path()), Some(975));
        assert_eq!(size(&home.path().join("a")), Some(970));
        assert_eq!(size(&home.path().join("empty")), Some(0));
    }

    #[test]
    fn what_is_not_there_has_no_size_and_a_stopped_count_neither() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(home.path().join("one"), [0; 5]).unwrap();
        assert_eq!(size(home.path()), Some(5));
        assert_eq!(size(&home.path().join("gone")), None);
        assert_eq!(size(&home.path().join("one")), None);
        assert_eq!(folder_size(home.path(), &AtomicBool::new(true)), None);
    }

    #[test]
    fn a_link_to_a_folder_is_not_followed() {
        let home = tempfile::tempdir().unwrap();
        let (big, shown) = (home.path().join("big"), home.path().join("shown"));
        std::fs::create_dir(&big).unwrap();
        std::fs::create_dir(&shown).unwrap();
        std::fs::write(big.join("file"), [0; 4000]).unwrap();
        std::fs::write(shown.join("own"), [0; 7]).unwrap();
        // A junction needs no rights on Windows; one leads back up, for ever.
        for (name, to) in [("link", big.as_path()), ("up", home.path())] {
            #[cfg(windows)]
            {
                let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(shown.join(name)).arg(to).output().unwrap();
                assert!(made.status.success(), "{made:?}");
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(to, shown.join(name)).unwrap();
        }
        assert_eq!(size(&shown), Some(7));
    }

    #[test]
    fn a_share_is_on_the_network_and_the_disk_of_the_system_is_not() {
        assert!(on_network(r"\\server\share\dir"));
        assert!(on_network("//server/share"));
        assert!(!on_network(&std::env::temp_dir().to_string_lossy()));
    }
}
