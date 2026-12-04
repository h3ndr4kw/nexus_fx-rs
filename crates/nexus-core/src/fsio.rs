//! Filesystem helpers shared by every store.

use std::fs;
use std::io::Write;
use std::path::Path;

/// Writes `bytes` to `path` through a `<file name>.tmp` beside it, then renames
/// over the target, so a crash never leaves a half-written file.
/// Test hook: writing a file of this name takes 300 ms, so tests can tell
/// whether the caller blocked a runtime thread meanwhile.
#[cfg(test)]
pub(crate) const SLOW_WRITE_FILE: &str = "slow_write_test.json";

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path has no file name")
    })?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    #[cfg(test)]
    if name == SLOW_WRITE_FILE {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    let mut tmp_name = name.to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);

    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_replaces_content_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data.json");
        write_atomic(&file, b"a").unwrap();
        write_atomic(&file, b"b").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"b");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn write_atomic_creates_missing_parent_folders() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a").join("b").join("data.json");
        write_atomic(&file, b"x").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"x");
    }
}
