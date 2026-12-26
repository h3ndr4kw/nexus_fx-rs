//! The places the File Explorer's sidebar offers: the folders of the user,
//! those of OneDrive, and how full each drive is. Not in Dart (owner,
//! 2026-12-26).
//!
//! All of it is asked of the system, and a drive on another computer can
//! take a long time to answer: call these off the UI thread.

use std::path::{Path, PathBuf};

use crate::files::local::{DriveKind, LocalDrive};

/// A folder Windows makes for every user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserFolder {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
}

impl UserFolder {
    pub const ALL: [UserFolder; 6] = [
        UserFolder::Desktop,
        UserFolder::Downloads,
        UserFolder::Documents,
        UserFolder::Pictures,
        UserFolder::Music,
        UserFolder::Videos,
    ];

    pub fn name(self) -> &'static str {
        match self {
            UserFolder::Desktop => "Desktop",
            UserFolder::Downloads => "Downloads",
            UserFolder::Documents => "Documents",
            UserFolder::Pictures => "Pictures",
            UserFolder::Music => "Music",
            UserFolder::Videos => "Videos",
        }
    }
}

/// How much a drive holds, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriveSpace {
    pub total: u64,
    /// What this user may still write.
    pub free: u64,
}

/// What only the drive itself can tell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriveInfo {
    /// The name its volume was given; may be empty.
    pub label: String,
    /// `None`: it is empty, out of reach, or was not asked.
    pub space: Option<DriveSpace>,
}

impl DriveSpace {
    /// The part that is taken, 0 to 1.
    pub fn used(self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        self.total.saturating_sub(self.free) as f32 / self.total as f32
    }
}

/// Where the user's folders are (they may have been moved, to OneDrive for
/// one); those that are not there are left out.
pub fn user_folders() -> Vec<(UserFolder, String)> {
    let place = |folder| -> Option<PathBuf> {
        match folder {
            UserFolder::Desktop => dirs::desktop_dir(),
            UserFolder::Downloads => dirs::download_dir(),
            UserFolder::Documents => dirs::document_dir(),
            UserFolder::Pictures => dirs::picture_dir(),
            UserFolder::Music => dirs::audio_dir(),
            UserFolder::Videos => dirs::video_dir(),
        }
    };
    UserFolder::ALL
        .into_iter()
        .filter_map(|folder| Some((folder, place(folder)?)))
        .filter(|(_, path)| path.is_dir())
        .map(|(folder, path)| (folder, path.to_string_lossy().into_owned()))
        .collect()
}

/// The folders OneDrive keeps on this computer. `env` reads an environment
/// variable.
pub fn cloud_folders(env: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    // The last one is what Windows had before there were two; it is one of them.
    for path in ["OneDriveConsumer", "OneDriveCommercial", "OneDrive"].into_iter().filter_map(env) {
        if !found.contains(&path) && Path::new(&path).is_dir() {
            found.push(path);
        }
    }
    found
}

/// What a drive is called: `Work (D:)`, or `Local disk (D:)` when its volume
/// has no name.
pub fn drive_title(drive: LocalDrive, info: &DriveInfo) -> String {
    let label = info.label.trim();
    format!("{} ({}:)", if label.is_empty() { drive.kind.label() } else { label }, drive.letter)
}

/// Asks a drive for its name and its space. A disc is not asked: reading one
/// sets it spinning.
pub fn drive_info(drive: LocalDrive) -> DriveInfo {
    if drive.kind == DriveKind::Disc { DriveInfo::default() } else { ask(drive) }
}

#[cfg(windows)]
fn ask(drive: LocalDrive) -> DriveInfo {
    use std::ptr::null_mut;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadErrorMode(mode: u32, old: *mut u32) -> i32;
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_user: *mut u64, total: *mut u64, free: *mut u64) -> i32;
        fn GetVolumeInformationW(
            root: *const u16,
            name: *mut u16,
            name_size: u32,
            serial: *mut u32,
            longest_name: *mut u32,
            flags: *mut u32,
            system: *mut u16,
            system_size: u32,
        ) -> i32;
    }
    /// `SEM_FAILCRITICALERRORS`: an empty card reader is an error, not a
    /// question of Windows to the user.
    const NO_QUESTIONS: u32 = 1;
    let root: Vec<u16> = drive.root().encode_utf16().chain([0]).collect();
    // The longest label is 32 characters; the call asks for room for a path.
    let mut name = [0u16; 261];
    let (mut free, mut total, mut mode) = (0u64, 0u64, 0u32);
    // SAFETY: `root` ends in a zero, the numbers and `name` live through the
    // calls, which are told how long `name` is; what may be null is.
    let (named, sized) = unsafe {
        SetThreadErrorMode(NO_QUESTIONS, &mut mode);
        let sized = GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut()) != 0;
        // A drive that does not answer is not asked twice.
        let named = sized
            && GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32, null_mut(), null_mut(), null_mut(), null_mut(), 0)
                != 0;
        SetThreadErrorMode(mode, null_mut());
        (named, sized)
    };
    let end = name.iter().position(|c| *c == 0).unwrap_or(0);
    DriveInfo {
        label: if named { String::from_utf16_lossy(&name[..end]) } else { String::new() },
        space: (sized && total > 0).then_some(DriveSpace { total, free }),
    }
}

/// Other systems have no drives (see [`crate::files::local_drives`]).
#[cfg(not(windows))]
fn ask(_: LocalDrive) -> DriveInfo {
    DriveInfo::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn disk(letter: char) -> LocalDrive {
        LocalDrive { letter, kind: DriveKind::Disk }
    }

    #[test]
    fn a_drive_is_as_full_as_what_is_not_free() {
        let used = |total, free| DriveSpace { total, free }.used();
        assert_eq!(used(200 * GB, 50 * GB), 0.75);
        assert_eq!(used(200 * GB, 0), 1.0);
        assert_eq!(used(200 * GB, 200 * GB), 0.0);
        // What no drive says, but a share may: more free than there is, and
        // no size at all.
        assert_eq!(used(GB, 2 * GB), 0.0);
        assert_eq!(used(0, 0), 0.0);
    }

    #[test]
    fn a_drive_is_called_by_its_label_and_its_letter() {
        let named = |label: &str| DriveInfo { label: label.into(), space: None };
        assert_eq!(drive_title(disk('D'), &named("Work")), "Work (D:)");
        assert_eq!(drive_title(disk('D'), &named("  ")), "Local disk (D:)");
        let share = LocalDrive { letter: 'Z', kind: DriveKind::Network };
        assert_eq!(drive_title(share, &DriveInfo::default()), "Network drive (Z:)");
    }

    #[test]
    fn a_cloud_folder_comes_once_and_only_when_it_is_there() {
        let home = tempfile::tempdir().unwrap();
        let at = |name: &str| home.path().join(name).to_string_lossy().into_owned();
        for name in ["OneDrive", "OneDrive - Work"] {
            std::fs::create_dir(home.path().join(name)).unwrap();
        }
        // Windows sets `OneDrive` to one of the other two.
        let env = |name: &str| match name {
            "OneDriveConsumer" => Some(at("OneDrive")),
            "OneDriveCommercial" => Some(at("OneDrive - Work")),
            "OneDrive" => Some(at("OneDrive - Work")),
            _ => None,
        };
        assert_eq!(cloud_folders(env), [at("OneDrive"), at("OneDrive - Work")]);
        // Signed out: the variable may outlive the folder.
        assert_eq!(cloud_folders(|_| Some(at("gone"))), Vec::<String>::new());
        assert_eq!(cloud_folders(|_| Some(String::new())), Vec::<String>::new());
        assert_eq!(cloud_folders(|_| None), Vec::<String>::new());
    }

    #[test]
    fn the_folders_of_the_user_are_there_and_in_their_order() {
        let found = user_folders();
        assert!(found.iter().all(|(_, path)| Path::new(path).is_dir()), "{found:?}");
        let order: Vec<UserFolder> = found.iter().map(|(folder, _)| *folder).collect();
        assert_eq!(order, UserFolder::ALL.into_iter().filter(|f| order.contains(f)).collect::<Vec<_>>());
    }

    #[cfg(windows)]
    #[test]
    fn the_drive_of_the_system_has_space_and_one_that_is_not_there_has_none() {
        let system = std::env::var("SystemDrive").unwrap().chars().next().unwrap();
        let space = drive_info(disk(system)).space.expect("the system runs from it");
        assert!(space.total > space.free, "{space:?}");
        let taken: Vec<char> = crate::files::local_drives().iter().map(|d| d.letter).collect();
        let gone = ('A'..='Z').find(|letter| !taken.contains(letter)).expect("a letter that is not used");
        assert_eq!(drive_info(disk(gone)), DriveInfo::default());
        // Reading a disc sets it spinning, so none is read, whatever is in it.
        assert_eq!(drive_info(LocalDrive { letter: system, kind: DriveKind::Disc }), DriveInfo::default());
    }
}
