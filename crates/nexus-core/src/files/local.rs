//! The folders of this computer for the local pane, and the path rules of
//! both sides (`lib/services/local_file_operations.dart`,
//! `lib/widgets/path_crumbs.dart`, the path prompt of the view).

use std::fmt;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::files::entry::{FileEntry, SortKey, sort_entries};

/// Why a folder could not be shown. Its text is what the pane shows; it
/// never holds a password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilesError(pub String);

impl FilesError {
    pub fn new(message: impl Into<String>) -> FilesError {
        FilesError(message.into())
    }
}

impl fmt::Display for FilesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FilesError {}

/// `listLocal`: what `dir` holds, folders first and then by name, with
/// `..` in front when there is a folder above. Hidden entries are listed
/// like any other. A link is what it leads to; one that leads nowhere is
/// a file of no size.
///
/// A folder that is not there or cannot be read is an error. (Dart lists
/// the home folder in its place and leaves the old path in the bar.)
///
/// Blocking: call it off the UI thread.
pub fn list_local(dir: &str) -> Result<Vec<FileEntry>, FilesError> {
    let read = std::fs::read_dir(dir).map_err(|e| FilesError(format!("Cannot open {dir}: {e}")))?;
    let mut entries = Vec::new();
    for item in read {
        let item = item.map_err(|e| FilesError(format!("Cannot read {dir}: {e}")))?;
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        let entry = match std::fs::metadata(&path) {
            Ok(meta) => {
                let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
                let is_dir = meta.is_dir();
                FileEntry {
                    name,
                    path: path.to_string_lossy().into_owned(),
                    is_dir,
                    size: if is_dir { 0 } else { meta.len() },
                    modified,
                    modified_text: None,
                }
            }
            // What cannot be read is listed all the same.
            Err(_) => {
                let is_dir = item.file_type().map(|t| t.is_dir()).unwrap_or(false);
                FileEntry {
                    name,
                    path: path.to_string_lossy().into_owned(),
                    is_dir,
                    size: 0,
                    modified: None,
                    modified_text: (!is_dir).then(|| "Unknown".to_string()),
                }
            }
        };
        entries.push(entry);
    }
    sort_entries(&mut entries, SortKey::Name, false);
    if let Some(parent) = local_parent(dir) {
        entries.insert(0, FileEntry::parent(parent));
    }
    Ok(entries)
}

/// The folder above a local one; none above the root of a drive or `/`.
pub fn local_parent(dir: &str) -> Option<String> {
    let parent = Path::new(dir).parent()?;
    let parent = parent.to_string_lossy();
    (!parent.is_empty() && parent != dir).then(|| parent.into_owned())
}

/// The folder above a remote one (`_navigateParent`): `/` stays `/`.
pub fn remote_parent(dir: &str) -> String {
    match dir.rfind('/') {
        Some(slash) if slash > 0 => dir[..slash].to_string(),
        _ => "/".to_string(),
    }
}

/// A remote folder as the listing takes it: trimmed, with a `/` in front
/// and none at the end.
pub fn normalize_remote_dir(dir: &str) -> String {
    let mut dir = dir.trim().to_string();
    if !dir.starts_with('/') {
        dir.insert(0, '/');
    }
    while dir.len() > 1 && dir.ends_with('/') {
        dir.pop();
    }
    dir
}

/// The path of `name` in the remote folder `dir`.
pub fn remote_child(dir: &str, name: &str) -> String {
    if dir == "/" { format!("/{name}") } else { format!("{dir}/{name}") }
}

/// `AppPaths.defaultLocalDir`: the user's folder, or failing that the one
/// the app runs in. `env` reads an environment variable.
pub fn default_local_dir(env: impl Fn(&str) -> Option<String>, cwd: &str) -> String {
    ["USERPROFILE", "HOME"]
        .iter()
        .find_map(|name| env(name).filter(|v| !v.trim().is_empty()))
        .unwrap_or_else(|| cwd.to_string())
}

/// What a drive of this computer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Disk,
    Removable,
    Network,
    Disc,
    Other,
}

impl DriveKind {
    /// What Win32 `GetDriveTypeW` returned.
    #[cfg(any(windows, test))]
    fn of(win32: u32) -> DriveKind {
        match win32 {
            2 => DriveKind::Removable,
            3 => DriveKind::Disk,
            4 => DriveKind::Network,
            5 => DriveKind::Disc,
            _ => DriveKind::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DriveKind::Disk => "Local disk",
            DriveKind::Removable => "Removable drive",
            DriveKind::Network => "Network drive",
            DriveKind::Disc => "CD/DVD drive",
            DriveKind::Other => "Drive",
        }
    }
}

/// A drive letter of this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDrive {
    /// `A` to `Z`.
    pub letter: char,
    pub kind: DriveKind,
}

impl LocalDrive {
    /// Its root folder, `D:\`.
    pub fn root(self) -> String {
        format!("{}:\\", self.letter)
    }

    /// Whether the local folder `dir` is on it.
    pub fn holds(self, dir: &str) -> bool {
        let b = dir.as_bytes();
        b.len() >= 2 && b[0].eq_ignore_ascii_case(&(self.letter as u8)) && b[1] == b':'
    }
}

/// The letters in a Win32 `GetLogicalDrives` mask: bit 0 is `A`.
#[cfg(any(windows, test))]
fn drive_letters(mask: u32) -> Vec<char> {
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i) as char).collect()
}

/// The drives of this computer by letter, mapped network drives too. No
/// drive is read, so one that is empty or out of reach does not hold this
/// up. Not in the Dart app (owner, 2026-12-24).
#[cfg(windows)]
pub fn local_drives() -> Vec<LocalDrive> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    // SAFETY: no arguments; it only returns a mask.
    let mask = unsafe { GetLogicalDrives() };
    drive_letters(mask).into_iter().map(|letter| LocalDrive { letter, kind: drive_kind(letter) }).collect()
}

/// What the drive `letter` is.
#[cfg(windows)]
pub(crate) fn drive_kind(letter: char) -> DriveKind {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
    // SAFETY: the text ends in a zero and lives through the call.
    DriveKind::of(unsafe { GetDriveTypeW(root.as_ptr()) })
}

/// Other systems have one tree and no drive letters.
#[cfg(not(windows))]
pub fn local_drives() -> Vec<LocalDrive> {
    Vec::new()
}

/// One step of the path bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub label: String,
    pub path: String,
}

impl Crumb {
    fn new(label: &str, path: &str) -> Crumb {
        Crumb { label: label.to_string(), path: path.to_string() }
    }
}

/// `splitPathCrumbs`: the path from its root down, each step with the
/// path it leads to. `windows_style` takes `\` and `/` and a drive as the
/// root; otherwise the path is POSIX.
pub fn crumbs(path: &str, windows_style: bool) -> Vec<Crumb> {
    if windows_style {
        let parts: Vec<&str> = path.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
        let Some(first) = parts.first() else {
            return Vec::new();
        };
        // A share: its root is `\\server\share`. Dart drops the `\\`, and
        // its crumbs then lead to folders beside the app.
        if path.starts_with(r"\\") || path.starts_with("//") {
            let mut acc = format!(r"\\{}", parts[..parts.len().min(2)].join(r"\"));
            let mut crumbs = vec![Crumb::new(&acc, &acc)];
            for part in parts.iter().skip(2) {
                acc.push('\\');
                acc.push_str(part);
                crumbs.push(Crumb::new(part, &acc));
            }
            return crumbs;
        }
        let root = if first.ends_with(':') { format!("{first}\\") } else { first.to_string() };
        let mut crumbs = vec![Crumb::new(first, &root)];
        let mut acc = if root.ends_with('\\') { root } else { format!("{root}\\") };
        for (i, part) in parts.iter().enumerate().skip(1) {
            if i > 1 {
                acc.push('\\');
            }
            acc.push_str(part);
            crumbs.push(Crumb::new(part, &acc));
        }
        return crumbs;
    }
    let mut crumbs = vec![Crumb::new("/", "/")];
    let mut acc = String::new();
    for part in path.split('/').filter(|s| !s.is_empty()) {
        acc.push('/');
        acc.push_str(part);
        crumbs.push(Crumb::new(part, &acc));
    }
    crumbs
}

/// The message of the path prompt for a local pane on Windows.
pub const TYPED_PATH_WINDOWS: &str = r"Use an absolute path, e.g. C:\Users or \\server\share.";
/// The message of the path prompt everywhere else.
pub const TYPED_PATH_POSIX: &str = "Use an absolute path starting with /.";

/// The validator of `CHANGE DIRECTORY`: `value` as typed. Whether the
/// folder is there is for the load to find out.
pub fn validate_typed_path(value: &str, local: bool, windows: bool) -> Result<(), &'static str> {
    if local && windows {
        let b = value.as_bytes();
        let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
        if drive || value.starts_with(r"\\") { Ok(()) } else { Err(TYPED_PATH_WINDOWS) }
    } else if value.starts_with('/') || (!local && value.starts_with('~')) {
        Ok(())
    } else {
        Err(TYPED_PATH_POSIX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(entries: &[FileEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    fn temp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn a_folder_lists_folders_first_then_names_with_the_parent_in_front() {
        let root = temp();
        let dir = root.path().join("work");
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("src")).unwrap();
        std::fs::create_dir(dir.join("Lib")).unwrap();
        std::fs::write(dir.join("b.txt"), b"12345").unwrap();
        std::fs::write(dir.join("A.txt"), b"").unwrap();
        std::fs::write(dir.join(".hidden"), b"x").unwrap();

        let entries = list_local(&dir.to_string_lossy()).unwrap();
        assert_eq!(names(&entries), ["..", "Lib", "src", ".hidden", "A.txt", "b.txt"]);
        assert_eq!(entries[0].path, root.path().to_string_lossy());
        assert!(entries[0].is_parent());
        let b = &entries[5];
        assert_eq!((b.is_dir, b.size), (false, 5));
        assert_eq!(b.path, dir.join("b.txt").to_string_lossy());
        assert!(b.modified.is_some() && b.modified_text.is_none());
        let lib = &entries[1];
        assert_eq!((lib.is_dir, lib.size), (true, 0));
        assert!(lib.modified.is_some());
    }

    #[test]
    fn an_empty_folder_lists_only_the_parent() {
        let root = temp();
        let entries = list_local(&root.path().to_string_lossy()).unwrap();
        assert_eq!(names(&entries), [".."]);
    }

    #[test]
    fn a_folder_that_is_not_there_is_an_error_naming_it() {
        let root = temp();
        let missing = root.path().join("gone");
        let error = list_local(&missing.to_string_lossy()).unwrap_err();
        assert!(error.to_string().starts_with(&format!("Cannot open {}: ", missing.to_string_lossy())), "{error}");
        // A file is no folder either.
        std::fs::write(root.path().join("f"), b"").unwrap();
        assert!(list_local(&root.path().join("f").to_string_lossy()).is_err());
    }

    #[test]
    fn a_root_has_no_folder_above() {
        assert_eq!(local_parent(r"C:\"), None);
        assert_eq!(local_parent("/"), None);
        #[cfg(windows)]
        {
            assert_eq!(local_parent(r"C:\Users"), Some(r"C:\".to_string()));
            assert_eq!(local_parent(r"C:\Users\me"), Some(r"C:\Users".to_string()));
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
            let entries = list_local(&format!("{drive}\\")).unwrap();
            assert!(entries.iter().all(|e| !e.is_parent()));
        }
        assert_eq!(local_parent("/home/me"), Some("/home".to_string()));
    }

    #[test]
    fn remote_folders_go_up_to_the_root_and_are_cleaned() {
        assert_eq!(remote_parent("/a/b"), "/a");
        assert_eq!(remote_parent("/a"), "/");
        assert_eq!(remote_parent("/"), "/");
        assert_eq!(normalize_remote_dir(" home "), "/home");
        assert_eq!(normalize_remote_dir("/home/"), "/home");
        assert_eq!(normalize_remote_dir("/"), "/");
        // Dart's rule, kept: `~` is no folder the listing knows.
        assert_eq!(normalize_remote_dir("~/x"), "/~/x");
        assert_eq!(remote_child("/", "etc"), "/etc");
        assert_eq!(remote_child("/etc", "ssh"), "/etc/ssh");
    }

    #[test]
    fn the_start_folder_is_the_users_or_the_one_the_app_runs_in() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
        };
        assert_eq!(default_local_dir(env(&[("USERPROFILE", r"C:\Users\me"), ("HOME", "/home/me")]), "cwd"), r"C:\Users\me");
        assert_eq!(default_local_dir(env(&[("HOME", "/home/me")]), "cwd"), "/home/me");
        assert_eq!(default_local_dir(env(&[("USERPROFILE", " ")]), "cwd"), "cwd");
    }

    #[test]
    fn drives_are_the_letters_of_the_mask() {
        assert_eq!(drive_letters(0), Vec::<char>::new());
        assert_eq!(drive_letters(0b1100), ['C', 'D']);
        assert_eq!(drive_letters(1 | 1 << 25), ['A', 'Z']);
        assert_eq!([2, 3, 4, 5, 0].map(DriveKind::of), [DriveKind::Removable, DriveKind::Disk, DriveKind::Network, DriveKind::Disc, DriveKind::Other]);
        let d = LocalDrive { letter: 'D', kind: DriveKind::Disk };
        assert_eq!(d.root(), r"D:\");
        assert!(d.holds(r"d:\work") && d.holds(r"D:\"));
        assert!(!d.holds(r"C:\D") && !d.holds("/D") && !d.holds(r"\\d\share") && !d.holds(""));
    }

    #[cfg(windows)]
    #[test]
    fn the_system_drive_is_listed() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        let drives = local_drives();
        assert!(drives.iter().any(|d| d.holds(&system) && d.kind == DriveKind::Disk), "{drives:?}");
    }

    // test/widgets/path_crumbs_test.dart
    #[test]
    fn crumbs_are_darts() {
        let c = Crumb::new;
        assert_eq!(
            crumbs("/home/hendra/projects", false),
            [c("/", "/"), c("home", "/home"), c("hendra", "/home/hendra"), c("projects", "/home/hendra/projects")]
        );
        assert_eq!(crumbs("/", false), [c("/", "/")]);
        assert_eq!(crumbs(r"C:\Dev\projects", true), [c("C:", r"C:\"), c("Dev", r"C:\Dev"), c("projects", r"C:\Dev\projects")]);
        assert_eq!(crumbs(r"C:\", true), [c("C:", r"C:\")]);
        assert_eq!(crumbs("D:/a/b", true).last(), Some(&c("b", r"D:\a\b")));
        assert_eq!(crumbs("", true), []);
        // A share is one root; each crumb leads to a full path.
        assert_eq!(crumbs(r"\\server\share\x\y", true), [c(r"\\server\share", r"\\server\share"), c("x", r"\\server\share\x"), c("y", r"\\server\share\x\y")]);
        assert_eq!(crumbs(r"\\server\share", true), [c(r"\\server\share", r"\\server\share")]);
        assert_eq!(crumbs(r"\\server", true), [c(r"\\server", r"\\server")]);
    }

    #[test]
    fn a_typed_path_must_be_absolute_for_its_side() {
        for ok in [r"C:\Users", "d:/x", r"\\server\share"] {
            assert_eq!(validate_typed_path(ok, true, true), Ok(()), "{ok}");
        }
        for bad in ["Users", "/home", "C:", "C:x", "~", ""] {
            assert_eq!(validate_typed_path(bad, true, true), Err(TYPED_PATH_WINDOWS), "{bad}");
        }
        assert_eq!(TYPED_PATH_WINDOWS, "Use an absolute path, e.g. C:\\Users or \\\\server\\share.");
        // A local pane elsewhere, and every remote pane.
        assert_eq!(validate_typed_path("/home", true, false), Ok(()));
        assert_eq!(validate_typed_path("~", true, false), Err(TYPED_PATH_POSIX));
        assert_eq!(validate_typed_path("/var/log", false, true), Ok(()));
        assert_eq!(validate_typed_path("~/x", false, true), Ok(()));
        assert_eq!(validate_typed_path(r"C:\Users", false, true), Err(TYPED_PATH_POSIX));
        assert_eq!(TYPED_PATH_POSIX, "Use an absolute path starting with /.");
    }
}
