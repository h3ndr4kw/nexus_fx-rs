//! Files kept in a cloud by OneDrive, or by any other program that uses the
//! Cloud Files of Windows: whether they take space on this computer, and
//! the wish that they do not (`Free up space` of Windows Explorer). Not in
//! Dart (owner, 2026-12-25).

use std::path::{Path, PathBuf};

use crate::files::FileEntry;

/// What `Free up space` can do for some files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloudSpace {
    /// None of them is kept in a cloud.
    #[default]
    NotCloud,
    /// They are in the cloud only: they take no space here.
    OnlineOnly,
    /// One of them is on this computer too, or is a folder: what a folder
    /// holds is not looked at.
    OnDisk,
}

const DIRECTORY: u32 = 0x10;
const REPARSE_POINT: u32 = 0x400;
const PINNED: u32 = 0x8_0000;
#[cfg(test)]
const UNPINNED: u32 = 0x10_0000;
const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// What the attributes of a file and its reparse tag say of it.
fn space_of(attributes: u32, tag: u32) -> CloudSpace {
    // `IO_REPARSE_TAG_CLOUD` and its sixteen kinds, one digit apart.
    let cloud = attributes & REPARSE_POINT != 0 && tag & 0xFFFF_0FFF == 0x9000_001A;
    if !cloud {
        CloudSpace::NotCloud
    } else if attributes & DIRECTORY == 0 && attributes & RECALL_ON_DATA_ACCESS != 0 && attributes & PINNED == 0 {
        CloudSpace::OnlineOnly
    } else {
        CloudSpace::OnDisk
    }
}

/// What is known of one file, without reading it: that would download it.
fn space_at(path: &Path) -> CloudSpace {
    system::attributes_and_tag(path).map_or(CloudSpace::NotCloud, |(attributes, tag)| space_of(attributes, tag))
}

/// What can be freed of `entries`, which are all in one folder.
pub fn cloud_space(entries: &[FileEntry]) -> CloudSpace {
    let Some(folder) = entries.first().and_then(|first| Path::new(&first.path).parent()) else { return CloudSpace::NotCloud };
    // In a folder that is no cloud's, only a folder can be of one: its root.
    // The files there are not looked at, however many are marked.
    let within = space_at(folder) != CloudSpace::NotCloud;
    let mut found = CloudSpace::NotCloud;
    for entry in entries.iter().filter(|entry| within || entry.is_dir) {
        match space_at(Path::new(&entry.path)) {
            CloudSpace::OnDisk => return CloudSpace::OnDisk,
            CloudSpace::OnlineOnly => found = CloudSpace::OnlineOnly,
            CloudSpace::NotCloud => {}
        }
    }
    found
}

/// Asks that the files take no space on this computer, a folder with all it
/// holds. The program of the cloud does it, later, and only for what it has
/// in the cloud; nothing is removed here. How many of them could not be asked
/// for; what is not in a cloud is passed over.
///
/// Blocking: a folder may hold much. Call it off the UI thread.
pub fn free_up_space(files: &[PathBuf]) -> usize {
    files.iter().filter(|file| space_at(file) != CloudSpace::NotCloud && !system::unpin(file)).count()
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::sync::OnceLock;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(file: *mut c_void, class: i32, out: *mut c_void, size: u32) -> i32;
        fn LoadLibraryExW(name: *const u16, reserved: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const u8) -> *const c_void;
    }

    /// `CfSetPinState(file, state, flags, overlapped)` of `cldapi.dll`.
    type SetPinState = unsafe extern "system" fn(*mut c_void, i32, i32, *mut c_void) -> i32;
    /// `RtlSetThreadPlaceholderCompatibilityMode(mode)` of `ntdll.dll`: the mode before.
    type SetThreadMode = unsafe extern "system" fn(i8) -> i8;

    /// A function of a library of Windows. Looked up when it is first needed:
    /// a Windows without it could not start the app otherwise.
    fn function(library: &str, name: &std::ffi::CStr) -> Option<*const c_void> {
        const SYSTEM32_ONLY: u32 = 0x800;
        let library: Vec<u16> = library.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: both names end in NUL. The library stays loaded.
        let found = unsafe {
            let library = LoadLibraryExW(library.as_ptr(), std::ptr::null_mut(), SYSTEM32_ONLY);
            if library.is_null() { std::ptr::null() } else { GetProcAddress(library, name.as_ptr().cast()) }
        };
        (!found.is_null()).then_some(found)
    }

    fn set_pin_state() -> Option<SetPinState> {
        static FOUND: OnceLock<Option<SetPinState>> = OnceLock::new();
        *FOUND.get_or_init(|| {
            // SAFETY: the function has this signature (`cfapi.h`: a handle, two enums, a pointer that may be null).
            function("cldapi.dll", c"CfSetPinState").map(|f| unsafe { std::mem::transmute::<*const c_void, SetPinState>(f) })
        })
    }

    /// Windows hides the marks of a cloud from programs it takes for old
    /// ones. While this lives they are shown to this thread.
    struct MarksShown(Option<(SetThreadMode, i8)>);

    impl MarksShown {
        fn new() -> MarksShown {
            static FOUND: OnceLock<Option<SetThreadMode>> = OnceLock::new();
            const EXPOSE_PLACEHOLDERS: i8 = 2;
            let set = *FOUND.get_or_init(|| {
                // SAFETY: the function has this signature (`ntifs.h`: a CHAR in, a CHAR out).
                function("ntdll.dll", c"RtlSetThreadPlaceholderCompatibilityMode")
                    .map(|f| unsafe { std::mem::transmute::<*const c_void, SetThreadMode>(f) })
            });
            // SAFETY: a mode of the thread, put back below.
            MarksShown(set.map(|set| (set, unsafe { set(EXPOSE_PLACEHOLDERS) })))
        }
    }

    impl Drop for MarksShown {
        fn drop(&mut self) {
            if let Some((set, before)) = self.0 {
                // SAFETY: as above. A mode below zero is an error and not one to put back.
                unsafe { set(before.max(0)) };
            }
        }
    }

    /// The file itself, or the folder; a link is not followed.
    fn open(path: &Path, access: u32) -> Option<File> {
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        OpenOptions::new().access_mode(access).custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT).open(path).ok()
    }

    pub(super) fn attributes_and_tag(path: &Path) -> Option<(u32, u32)> {
        const READ_ATTRIBUTES: u32 = 0x80;
        const ATTRIBUTE_TAG_INFO: i32 = 9;
        let _marks = MarksShown::new();
        let file = open(path, READ_ATTRIBUTES)?;
        let mut info = [0u32; 2];
        // SAFETY: `FILE_ATTRIBUTE_TAG_INFO` is these two numbers; the file is open across the call.
        let read = unsafe {
            GetFileInformationByHandleEx(file.as_raw_handle(), ATTRIBUTE_TAG_INFO, info.as_mut_ptr().cast(), size_of_val(&info) as u32)
        };
        (read != 0).then_some((info[0], info[1]))
    }

    /// Marks the file as one that need not be here, a folder with all below it.
    pub(super) fn unpin(path: &Path) -> bool {
        // What the function asks for; it is no reading, which would download the file.
        const READ_DATA: u32 = 0x1;
        const UNPINNED: i32 = 2;
        const RECURSE: i32 = 1;
        let (Some(set), Some(file)) = (set_pin_state(), open(path, READ_DATA)) else { return false };
        let flags = if file.metadata().is_ok_and(|meta| meta.is_dir()) { RECURSE } else { 0 };
        // SAFETY: the file is open across the call, which waits for its end as no overlapped is given.
        unsafe { set(file.as_raw_handle(), UNPINNED, flags, std::ptr::null_mut()) >= 0 }
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::Path;

    pub(super) fn attributes_and_tag(_: &Path) -> Option<(u32, u32)> {
        None
    }

    pub(super) fn unpin(_: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONEDRIVE: u32 = 0x9000_601A;

    #[test]
    fn a_file_in_the_cloud_only_has_nothing_to_free() {
        // As Windows shows a file of OneDrive that was never opened here.
        assert_eq!(space_of(REPARSE_POINT | RECALL_ON_DATA_ACCESS | 0x1000, ONEDRIVE), CloudSpace::OnlineOnly);
        assert_eq!(space_of(REPARSE_POINT | RECALL_ON_DATA_ACCESS | UNPINNED, ONEDRIVE), CloudSpace::OnlineOnly);
        // It is to be kept here, and on its way.
        assert_eq!(space_of(REPARSE_POINT | RECALL_ON_DATA_ACCESS | PINNED, ONEDRIVE), CloudSpace::OnDisk);
    }

    #[test]
    fn a_file_that_is_here_and_every_folder_can_be_freed() {
        assert_eq!(space_of(REPARSE_POINT, ONEDRIVE), CloudSpace::OnDisk);
        assert_eq!(space_of(REPARSE_POINT | PINNED, 0x9000_001A), CloudSpace::OnDisk);
        assert_eq!(space_of(REPARSE_POINT | DIRECTORY, ONEDRIVE), CloudSpace::OnDisk);
        assert_eq!(space_of(REPARSE_POINT | DIRECTORY | UNPINNED, ONEDRIVE), CloudSpace::OnDisk);
        // The folder of OneDrive itself, as it is on a computer.
        assert_eq!(space_of(0x431, 0x9000_701A), CloudSpace::OnDisk);
    }

    #[test]
    fn other_files_and_links_are_not_of_a_cloud() {
        assert_eq!(space_of(0x20, 0), CloudSpace::NotCloud);
        assert_eq!(space_of(DIRECTORY, 0), CloudSpace::NotCloud);
        // A symbolic link, a junction, and a tag that does not count without the attribute.
        assert_eq!(space_of(REPARSE_POINT, 0xA000_000C), CloudSpace::NotCloud);
        assert_eq!(space_of(REPARSE_POINT | DIRECTORY, 0xA000_0003), CloudSpace::NotCloud);
        assert_eq!(space_of(0x20, ONEDRIVE), CloudSpace::NotCloud);
    }

    fn entry(path: &Path) -> FileEntry {
        FileEntry {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            is_dir: path.is_dir(),
            size: 0,
            modified: None,
            modified_text: None,
        }
    }

    #[test]
    fn a_plain_folder_is_not_a_cloud_and_is_left_alone() {
        let home = tempfile::tempdir().unwrap();
        let (file, dir) = (home.path().join("a.txt"), home.path().join("dir"));
        std::fs::write(&file, "a").unwrap();
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(cloud_space(&[entry(&file), entry(&dir)]), CloudSpace::NotCloud);
        assert_eq!(cloud_space(&[]), CloudSpace::NotCloud);
        assert_eq!(free_up_space(&[file.clone(), dir, home.path().join("gone")]), 0);
        assert_eq!(std::fs::read(file).unwrap(), b"a");
    }

    /// A cloud folder of the test's own, with this process as its program.
    #[cfg(windows)]
    mod own_cloud {
        use std::ffi::{OsStr, c_void};
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use std::os::windows::io::AsRawHandle;

        use super::*;

        #[repr(C)]
        struct Registration {
            size: u32,
            name: *const u16,
            version: *const u16,
            root_identity: *const c_void,
            root_identity_len: u32,
            file_identity: *const c_void,
            file_identity_len: u32,
            provider: [u32; 4],
        }
        /// Sizes, hydration (full), population (always full), and defaults.
        #[repr(C)]
        struct Policies {
            size: u32,
            hydration: [u16; 2],
            population: [u16; 2],
            rest: [u32; 3],
        }
        #[repr(C)]
        struct Callback {
            kind: i32,
            function: *const c_void,
        }
        #[link(name = "cldapi")]
        unsafe extern "system" {
            fn CfRegisterSyncRoot(path: *const u16, registration: *const Registration, policies: *const Policies, flags: u32) -> i32;
            fn CfUnregisterSyncRoot(path: *const u16) -> i32;
            fn CfConvertToPlaceholder(file: *mut c_void, identity: *const c_void, len: u32, flags: u32, usn: *mut i64, overlapped: *mut c_void) -> i32;
            fn CfConnectSyncRoot(path: *const u16, table: *const Callback, context: *const c_void, flags: i32, key: *mut i64) -> i32;
            fn CfDisconnectSyncRoot(key: i64) -> i32;
            fn CfDehydratePlaceholder(file: *mut c_void, from: i64, len: i64, flags: u32, overlapped: *mut c_void) -> i32;
        }

        fn wide(text: &OsStr) -> Vec<u16> {
            text.encode_wide().chain(std::iter::once(0)).collect()
        }

        struct Root(PathBuf);

        impl Root {
            fn new(path: PathBuf) -> Root {
                std::fs::create_dir(&path).unwrap();
                let (name, version, at) = (wide(OsStr::new("NexusFX test")), wide(OsStr::new("1")), wide(path.as_os_str()));
                let registration = Registration {
                    size: size_of::<Registration>() as u32,
                    name: name.as_ptr(),
                    version: version.as_ptr(),
                    root_identity: std::ptr::null(),
                    root_identity_len: 0,
                    file_identity: std::ptr::null(),
                    file_identity_len: 0,
                    provider: [0x6E65_7875, 0x7366_7874, 0x6573_7401, 0x0203_0405],
                };
                let policies = Policies { size: size_of::<Policies>() as u32, hydration: [2, 0], population: [3, 0], rest: [0; 3] };
                // Marked in sync, the root too.
                let done = unsafe { CfRegisterSyncRoot(at.as_ptr(), &registration, &policies, 4) };
                assert!(done >= 0, "register: {done:#x}");
                Root(path)
            }

            /// Makes the file or folder one of the cloud, in sync.
            fn keep(&self, path: &Path) {
                let file = std::fs::OpenOptions::new().access_mode(0x4000_0000).custom_flags(0x0200_0000).open(path).unwrap();
                let id = b"id";
                let done = unsafe {
                    CfConvertToPlaceholder(file.as_raw_handle(), id.as_ptr().cast(), 2, 1, std::ptr::null_mut(), std::ptr::null_mut())
                };
                assert!(done >= 0, "convert {}: {done:#x}", path.display());
            }

            /// What the program of the cloud does when it is asked to free a file.
            fn dehydrate(&self, path: &Path) {
                let (at, mut key) = (wide(self.0.as_os_str()), 0i64);
                // The table of callbacks ends at once: nothing is asked of this program.
                let table = [Callback { kind: -1, function: std::ptr::null() }];
                let done = unsafe { CfConnectSyncRoot(at.as_ptr(), table.as_ptr(), std::ptr::null(), 0, &mut key) };
                assert!(done >= 0, "connect: {done:#x}");
                let file = std::fs::OpenOptions::new().access_mode(0x4000_0000).open(path).unwrap();
                let done = unsafe { CfDehydratePlaceholder(file.as_raw_handle(), 0, -1, 0, std::ptr::null_mut()) };
                drop(file);
                unsafe { CfDisconnectSyncRoot(key) };
                assert!(done >= 0, "dehydrate {}: {done:#x}", path.display());
            }
        }

        impl Drop for Root {
            fn drop(&mut self) {
                let at = wide(self.0.as_os_str());
                unsafe { CfUnregisterSyncRoot(at.as_ptr()) };
            }
        }

        fn pins(path: &Path) -> (bool, bool) {
            let attributes = std::fs::symlink_metadata(path).unwrap().file_attributes();
            (attributes & PINNED != 0, attributes & UNPINNED != 0)
        }

        #[test]
        #[ignore = "registers a cloud folder with Windows for as long as it runs"]
        fn files_of_a_cloud_are_known_and_freed() {
            let home = tempfile::tempdir().unwrap();
            let root = Root::new(home.path().join("cloud"));
            let (dir, sub) = (root.0.join("dir"), root.0.join("dir").join("sub"));
            std::fs::create_dir_all(&sub).unwrap();
            let (one, two, deep, new) = (root.0.join("one.txt"), dir.join("two.txt"), sub.join("deep.txt"), dir.join("new.txt"));
            for file in [&one, &two, &deep, &new] {
                std::fs::write(file, vec![b'x'; 20_000]).unwrap();
            }
            // Read only, as a file may be.
            let mut locked = std::fs::metadata(&two).unwrap().permissions();
            for path in [&dir, &sub, &one, &two, &deep] {
                root.keep(path);
            }
            locked.set_readonly(true);
            std::fs::set_permissions(&two, locked.clone()).unwrap();

            // `new.txt` was not taken up yet.
            assert_eq!(cloud_space(&[entry(&one)]), CloudSpace::OnDisk);
            assert_eq!(cloud_space(&[entry(&dir)]), CloudSpace::OnDisk);
            assert_eq!(cloud_space(&[entry(&new)]), CloudSpace::NotCloud);
            assert_eq!(cloud_space(&[entry(&root.0)]), CloudSpace::OnDisk);
            // The marks are as OneDrive's.
            assert_eq!(system::attributes_and_tag(&one), Some((REPARSE_POINT | 0x20, ONEDRIVE)));

            // One file.
            assert_eq!(free_up_space(std::slice::from_ref(&one)), 0);
            assert_eq!(pins(&one), (false, true));
            assert_eq!(pins(&two), (false, false));
            root.dehydrate(&one);
            assert_eq!(cloud_space(&[entry(&one)]), CloudSpace::OnlineOnly);

            // A folder with all it holds; what was not taken up is not harmed.
            assert_eq!(free_up_space(std::slice::from_ref(&dir)), 0);
            assert_eq!([pins(&dir), pins(&two), pins(&sub), pins(&deep)], [(false, true); 4]);
            assert_eq!(std::fs::read(&new).unwrap().len(), 20_000);
            assert_eq!(cloud_space(&[entry(&one), entry(&dir)]), CloudSpace::OnDisk);

            // The folder of the cloud itself: all of it.
            let (top, last) = (root.0.join("top"), root.0.join("top").join("last.txt"));
            std::fs::create_dir(&top).unwrap();
            std::fs::write(&last, "x").unwrap();
            root.keep(&top);
            root.keep(&last);
            assert_eq!(free_up_space(std::slice::from_ref(&root.0)), 0);
            assert_eq!([pins(&top), pins(&last)], [(false, true); 2]);

            #[allow(clippy::permissions_set_readonly_false)]
            locked.set_readonly(false);
            std::fs::set_permissions(&two, locked).unwrap();
        }
    }
}
