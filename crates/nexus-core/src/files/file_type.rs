//! The Type column: what this computer calls a kind of file. Not in Dart
//! (owner, 2026-12-25).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use crate::files::FileEntry;

/// The type of `entry`; nothing for `..`. Only the name counts: the file is
/// not touched, and may be on another computer.
pub fn type_name(entry: &FileEntry) -> Arc<str> {
    static NOTHING: LazyLock<Arc<str>> = LazyLock::new(|| "".into());
    static FOLDER: LazyLock<Arc<str>> = LazyLock::new(|| "Folder".into());
    static FILE: LazyLock<Arc<str>> = LazyLock::new(|| "File".into());
    /// By extension, in lower case. A program installed meanwhile is seen
    /// at the next start.
    static KNOWN: LazyLock<Mutex<HashMap<String, Arc<str>>>> = LazyLock::new(Mutex::default);

    if entry.is_parent() {
        return NOTHING.clone();
    }
    if entry.is_dir {
        return FOLDER.clone();
    }
    // `.gitignore` has none, and what follows a full stop in a sentence is none.
    let extension = Path::new(&entry.name).extension().map(|e| e.to_string_lossy().to_lowercase());
    let Some(extension) = extension.filter(|e| !e.is_empty() && !e.contains(' ')) else { return FILE.clone() };
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(name) = known.get(&extension) {
        return name.clone();
    }
    let name: Arc<str> = system_name(&extension)
        .filter(|name| !is_an_id(name))
        .unwrap_or_else(|| format!("{} File", extension.to_uppercase()))
        .into();
    known.insert(extension, name.clone());
    name
}

/// Whether `name` is what programs call a type and not a name for people:
/// `txtfile`, `sh_auto_file`. Windows gives it when a type has no name.
fn is_an_id(name: &str) -> bool {
    name.ends_with("file") && !name.contains(' ')
}

/// What Windows Explorer writes in its Type column.
#[cfg(windows)]
fn system_name(extension: &str) -> Option<String> {
    #[link(name = "shlwapi")]
    unsafe extern "system" {
        fn AssocQueryStringW(flags: u32, what: i32, of: *const u16, extra: *const u16, out: *mut u16, len: *mut u32) -> i32;
    }
    const FRIENDLY_DOC_NAME: i32 = 3;
    let of: Vec<u16> = format!(".{extension}").encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = [0u16; 260];
    let mut len = out.len() as u32;
    // SAFETY: `of` ends in NUL, and `len` is the room in `out`.
    let done = unsafe { AssocQueryStringW(0, FRIENDLY_DOC_NAME, of.as_ptr(), std::ptr::null(), out.as_mut_ptr(), &mut len) };
    let end = out.iter().position(|&unit| unit == 0)?;
    (done == 0 && end > 0).then(|| String::from_utf16_lossy(&out[..end]))
}

#[cfg(not(windows))]
fn system_name(_: &str) -> Option<String> {
    None
}

/// Looks up the types of `entries` ahead, off the UI thread: asking Windows
/// the first time takes some milliseconds.
pub fn warm(entries: &[FileEntry]) {
    for entry in entries {
        type_name(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(name: &str) -> String {
        let entry = FileEntry { name: name.into(), path: format!("/d/{name}"), is_dir: false, size: 0, modified: None, modified_text: None };
        type_name(&entry).to_string()
    }

    #[test]
    fn a_folder_is_a_folder_and_the_way_up_is_nothing() {
        let dir = FileEntry { is_dir: true, ..FileEntry { name: "lib.dll".into(), ..FileEntry::parent("/") } };
        assert_eq!(&*type_name(&dir), "Folder");
        assert_eq!(&*type_name(&FileEntry::parent("/")), "");
    }

    #[test]
    fn a_name_without_an_extension_is_a_file() {
        for name in ["README", ".gitignore", "ends.", "a.b c d e f g h i j k l m n o p q r s t u v w x y z a b c d"] {
            assert_eq!(of(name), "File", "{name}");
        }
    }

    #[test]
    fn a_type_nobody_knows_is_named_after_its_extension() {
        assert_eq!(of("a.zzqq1"), "ZZQQ1 File");
        assert_eq!(of("b.ZzQQ1"), "ZZQQ1 File");
        assert_eq!(of("backup.tar.zzqq1"), "ZZQQ1 File");
    }

    #[test]
    fn a_name_for_programs_is_not_shown() {
        assert!(is_an_id("txtfile") && is_an_id("sh_auto_file"));
        assert!(!["Text Document", "PNG File", "Wireshark capture file", "Application", "Datei"].into_iter().any(is_an_id));
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_the_types_it_knows() {
        // In the language of the computer: not its own extension spelled out.
        let dll = of("ChartLib.dll");
        assert!(!dll.is_empty() && dll != "DLL File" && dll != "dllfile", "{dll}");
        assert_eq!(of("other.DLL"), dll);
        assert_ne!(of("a.exe"), dll);
    }
}
