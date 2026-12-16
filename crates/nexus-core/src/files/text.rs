//! Text files a person reads and changes in the app, and files joined into
//! one (`readLocalText`, `writeLocalText` and `mergeLocal` of the Dart app,
//! and their remote twins).
//!
//! A file is shown only if it is UTF-8 text of a size the viewer holds, and
//! it is written back whole or not at all. Blocking: call the local
//! functions off the UI thread.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::files::entry::format_size;
use crate::files::local::FilesError;
use crate::files::ops::{already_exists, no_longer_exists};
use crate::files::transfer::engine::{leaf, part_name};

/// The most the built-in viewer takes: 10 MiB.
pub const TEXT_LIMIT: u64 = 10 * 1024 * 1024;

/// A file's text as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub text: String,
    /// What the bytes were, to know later whether the file has changed.
    pub fingerprint: u64,
    pub size: u64,
}

/// Why a save did not happen.
#[derive(Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The file is not what it was when it was opened.
    Changed,
    Failed(FilesError),
}

impl From<FilesError> for SaveError {
    fn from(error: FilesError) -> Self {
        SaveError::Failed(error)
    }
}

pub fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Says no to a file the viewer will not take by its size.
/// The most a compare takes of one file (`_maxCompareBytes`).
pub const COMPARE_LIMIT: u64 = 20 * 1024 * 1024;

pub fn too_large_to_compare(name: &str, size: u64) -> FilesError {
    FilesError(format!("'{name}' is too large to compare ({}, limit {}).", format_size(size), format_size(COMPARE_LIMIT)))
}

/// A file of this computer, at most `COMPARE_LIMIT` bytes of it.
pub fn local_read_bytes(path: &str, name: &str) -> Result<Vec<u8>, FilesError> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| FilesError(format!("{e}")))?;
    if file.metadata().map(|m| m.is_dir()).unwrap_or(false) {
        return Err(FilesError(format!("'{name}' is a folder.")));
    }
    let mut bytes = Vec::new();
    file.take(COMPARE_LIMIT + 1).read_to_end(&mut bytes).map_err(|e| FilesError(format!("{e}")))?;
    if bytes.len() as u64 > COMPARE_LIMIT {
        return Err(too_large_to_compare(name, bytes.len() as u64));
    }
    Ok(bytes)
}

pub fn check_size(name: &str, size: u64) -> Result<(), FilesError> {
    if size > TEXT_LIMIT {
        return Err(FilesError(format!(
            "'{name}' is {}, over the 10 MiB the built-in viewer takes. Open it with an editor.",
            format_size(size)
        )));
    }
    Ok(())
}

/// The text of `bytes`, if it is text.
pub fn decode(name: &str, bytes: Vec<u8>) -> Result<Loaded, FilesError> {
    check_size(name, bytes.len() as u64)?;
    let size = bytes.len() as u64;
    let print = fingerprint(&bytes);
    let text = match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => text,
        _ => return Err(FilesError(format!("'{name}' is not a UTF-8 text file, so it cannot be edited here."))),
    };
    Ok(Loaded { text, fingerprint: print, size })
}

fn io(what: &str, path: &str, error: impl std::fmt::Display) -> FilesError {
    FilesError(format!("{what} {path}: {error}"))
}

/// The file `path` of this computer as text.
pub fn local_read(path: &str, name: &str) -> Result<Loaded, FilesError> {
    let meta = fs::metadata(path).map_err(|e| io("Cannot read", path, e))?;
    if meta.is_dir() {
        return Err(FilesError(format!("'{name}' is a folder.")));
    }
    check_size(name, meta.len())?;
    decode(name, fs::read(path).map_err(|e| io("Cannot read", path, e))?)
}

/// `text` as the whole content of the file `path`. With `fingerprint` the
/// file must still be what it was then; without, it is written over.
pub fn local_save(path: &str, text: &str, fingerprint_was: Option<u64>) -> Result<(), SaveError> {
    if let Some(was) = fingerprint_was {
        match fs::read(path) {
            Ok(now) if fingerprint(&now) == was => {}
            Ok(_) => return Err(SaveError::Changed),
            Err(e) => return Err(io("Cannot read", path, e).into()),
        }
    }
    let part = part_name(path);
    let written = fs::write(&part, text.as_bytes()).map_err(|e| io("Cannot write", &part, e)).and_then(|()| {
        let len = fs::metadata(&part).map_err(|e| io("Cannot read", &part, e))?.len();
        if len != text.len() as u64 {
            return Err(FilesError(format!("Transfer incomplete: {path} has {len} of {} bytes.", text.len())));
        }
        fs::rename(&part, path).map_err(|e| io("Cannot write", path, e))
    });
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    Ok(written?)
}

/// The files `sources` of this computer, one line break between two, as the
/// new file `name` in `dir`.
pub fn local_merge(sources: &[String], dir: &str, name: &str) -> Result<(), FilesError> {
    let to = Path::new(dir).join(name);
    if fs::symlink_metadata(&to).is_ok() {
        return Err(already_exists(name));
    }
    let to_text = to.to_string_lossy().into_owned();
    let part = part_name(&to_text);
    let joined = (|| -> Result<(), FilesError> {
        let mut out = BufWriter::new(fs::File::create(&part).map_err(|e| io("Cannot write", &part, e))?);
        for (at, source) in sources.iter().enumerate() {
            let shown = leaf(source, true);
            let meta = fs::metadata(source).map_err(|_| no_longer_exists(shown))?;
            if !meta.is_file() {
                return Err(FilesError(format!("'{shown}' is not a file.")));
            }
            if at > 0 {
                out.write_all(b"\n").map_err(|e| io("Cannot write", &part, e))?;
            }
            let mut file = fs::File::open(source).map_err(|e| io("Cannot read", source, e))?;
            std::io::copy(&mut file, &mut out).map_err(|e| io("Cannot write", &part, e))?;
        }
        out.flush().map_err(|e| io("Cannot write", &part, e))
    })();
    let placed = joined.and_then(|()| match fs::hard_link(&part, &to) {
        Ok(()) => {
            let _ = fs::remove_file(&part);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(already_exists(name)),
        // A disk with no links: the name was free a moment ago.
        Err(_) if fs::symlink_metadata(&to).is_ok() => Err(already_exists(name)),
        Err(_) => fs::rename(&part, &to).map_err(|e| io("Cannot write", &to_text, e)),
    });
    if placed.is_err() {
        let _ = fs::remove_file(&part);
    }
    placed
}

/// Where the copies of a node's files go that are handed to a program.
pub fn open_root() -> PathBuf {
    std::env::temp_dir().join("nexusfx_open")
}

static COPIES: AtomicU64 = AtomicU64::new(0);

/// A new empty folder under `root`, for one copy.
pub fn new_copy_dir(root: &Path) -> Result<PathBuf, FilesError> {
    let millis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = root.join(format!("{millis}-{}", COPIES.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir_all(&dir).map_err(|e| io("Cannot make", &dir.to_string_lossy(), e))?;
    Ok(dir)
}

/// Removes the folders of `root` that are older than `age`; nothing else.
pub fn clean_old_copies(root: &Path, age: Duration) {
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let old = meta.modified().ok().and_then(|m| SystemTime::now().duration_since(m).ok()).is_some_and(|d| d > age);
        // A link is removed as a link: what it leads to is not looked into.
        if meta.is_dir() && !meta.file_type().is_symlink() && old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn at(dir: &tempfile::TempDir, name: &str) -> String {
        dir.path().join(name).to_string_lossy().into_owned()
    }

    #[test]
    fn text_is_read_whole_with_its_line_breaks() {
        let dir = temp();
        let path = at(&dir, "a.txt");
        fs::write(&path, b"one\r\ntwo\r\n").unwrap();
        let loaded = local_read(&path, "a.txt").unwrap();
        assert_eq!(loaded.text, "one\r\ntwo\r\n");
        assert_eq!(loaded.size, 10);
        fs::write(at(&dir, "empty"), b"").unwrap();
        assert_eq!(local_read(&at(&dir, "empty"), "empty").unwrap().text, "");
    }

    #[test]
    fn what_is_not_text_is_not_opened() {
        let dir = temp();
        fs::write(at(&dir, "bin"), [0x41, 0, 0x42]).unwrap();
        let said = local_read(&at(&dir, "bin"), "bin").unwrap_err().0;
        assert_eq!(said, "'bin' is not a UTF-8 text file, so it cannot be edited here.");
        fs::write(at(&dir, "latin"), [0xE9, 0x41]).unwrap();
        assert!(local_read(&at(&dir, "latin"), "latin").is_err());
        fs::create_dir(at(&dir, "d")).unwrap();
        assert_eq!(local_read(&at(&dir, "d"), "d").unwrap_err().0, "'d' is a folder.");
    }

    #[test]
    fn the_limit_is_ten_mebibytes_exactly() {
        assert!(check_size("a", TEXT_LIMIT).is_ok());
        let said = check_size("a", TEXT_LIMIT + 1).unwrap_err().0;
        assert!(said.starts_with("'a' is 10.0 MB, over the 10 MiB the built-in viewer takes."), "{said}");
        assert!(decode("a", vec![b'x'; TEXT_LIMIT as usize]).is_ok());
        assert!(decode("a", vec![b'x'; TEXT_LIMIT as usize + 1]).is_err());
    }

    #[test]
    fn a_save_replaces_the_file_whole_and_leaves_nothing_beside_it() {
        let dir = temp();
        let path = at(&dir, "a.txt");
        fs::write(&path, b"old\r\n").unwrap();
        let loaded = local_read(&path, "a.txt").unwrap();
        local_save(&path, "new\r\nlines\r\n", Some(loaded.fingerprint)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new\r\nlines\r\n");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_save_over_a_file_that_changed_asks_first() {
        let dir = temp();
        let path = at(&dir, "a.txt");
        fs::write(&path, b"old").unwrap();
        let loaded = local_read(&path, "a.txt").unwrap();
        fs::write(&path, b"somebody else").unwrap();
        assert_eq!(local_save(&path, "mine", Some(loaded.fingerprint)), Err(SaveError::Changed));
        assert_eq!(fs::read(&path).unwrap(), b"somebody else");
        // After the answer Overwrite: no fingerprint.
        local_save(&path, "mine", None).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn a_save_that_cannot_land_leaves_the_file_and_no_part() {
        let dir = temp();
        let path = at(&dir, "a.txt");
        fs::write(&path, b"keep").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        let result = local_save(&path, "lost", None);
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
        // Windows refuses to replace a read-only file; elsewhere rename does it.
        if result.is_err() {
            assert_eq!(fs::read(&path).unwrap(), b"keep");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn merge_puts_one_line_break_between_files_and_keeps_the_order() {
        let dir = temp();
        fs::write(at(&dir, "a"), b"A").unwrap();
        fs::write(at(&dir, "b"), b"B\n").unwrap();
        fs::write(at(&dir, "c"), b"").unwrap();
        let sources = [at(&dir, "b"), at(&dir, "a"), at(&dir, "c")];
        local_merge(&sources, &dir.path().to_string_lossy(), "out.txt").unwrap();
        assert_eq!(fs::read(at(&dir, "out.txt")).unwrap(), b"B\n\nA\n");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4, "no part is left");
    }

    #[test]
    fn merge_refuses_a_name_that_is_taken_a_folder_and_a_source_that_went() {
        let dir = temp();
        fs::write(at(&dir, "a"), b"A").unwrap();
        fs::write(at(&dir, "b"), b"B").unwrap();
        fs::write(at(&dir, "taken"), b"mine").unwrap();
        let there = dir.path().to_string_lossy().into_owned();
        let two = [at(&dir, "a"), at(&dir, "b")];
        assert_eq!(local_merge(&two, &there, "taken").unwrap_err().0, "'taken' already exists.");
        assert_eq!(fs::read(at(&dir, "taken")).unwrap(), b"mine");
        fs::create_dir(at(&dir, "d")).unwrap();
        let with_folder = [at(&dir, "a"), at(&dir, "d")];
        assert_eq!(local_merge(&with_folder, &there, "x").unwrap_err().0, "'d' is not a file.");
        let gone = [at(&dir, "a"), at(&dir, "gone")];
        assert_eq!(local_merge(&gone, &there, "x").unwrap_err().0, "'gone' no longer exists.");
        assert!(!dir.path().join("x").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4, "a, b, taken and d only: no part is left");
    }

    #[test]
    fn old_copies_go_and_the_rest_stays() {
        let root = temp();
        let old = new_copy_dir(root.path()).unwrap();
        let fresh = new_copy_dir(root.path()).unwrap();
        fs::write(old.join("f"), b"x").unwrap();
        fs::write(root.path().join("stray-file"), b"x").unwrap();
        // Nothing is older than a day yet.
        clean_old_copies(root.path(), Duration::from_secs(86_400));
        assert!(old.exists() && fresh.exists());
        // Everything is older than nothing, but only folders are taken.
        std::thread::sleep(Duration::from_millis(20));
        clean_old_copies(root.path(), Duration::from_millis(1));
        assert!(!old.exists() && !fresh.exists());
        assert!(root.path().join("stray-file").exists());
        // A root that is not there is not an error.
        clean_old_copies(&root.path().join("none"), Duration::from_secs(1));
    }
}
