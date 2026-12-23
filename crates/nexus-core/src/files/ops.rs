//! Changing what a folder of this computer holds: a new file or folder,
//! another name, a removal. The names a user may type are ruled here for
//! both sides.
//!
//! Blocking: call these off the UI thread.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::files::local::FilesError;

/// A typed name, trimmed, or why it will not do.
pub fn validate_new_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        Err("This field cannot be empty.")
    } else if name.contains(['/', '\\']) {
        Err("A name cannot contain / or \\.")
    } else if name == "." || name == ".." {
        Err("'.' and '..' are not names.")
    } else {
        Ok(name.to_string())
    }
}

/// What is said of a name that is taken.
pub fn already_exists(name: &str) -> FilesError {
    FilesError(format!("'{name}' already exists."))
}

/// What is said of a thing that has gone.
pub fn no_longer_exists(name: &str) -> FilesError {
    FilesError(format!("'{name}' no longer exists."))
}

/// Whether there is something at `path`, a link that leads nowhere too.
fn there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Windows drops a dot or a space at the end of a name in a path, so such
/// a path names another file than it says.
fn addressable(path: &Path) -> Result<(), FilesError> {
    if !cfg!(windows) {
        return Ok(());
    }
    let bad = path.components().any(|part| match part {
        Component::Normal(part) => part.to_string_lossy().ends_with(['.', ' ']),
        _ => false,
    });
    if bad {
        return Err(FilesError(format!(
            "Windows cannot safely reach a name ending in a dot or a space: {}",
            path.display()
        )));
    }
    Ok(())
}

/// A typed name that stays one name in the folder it is given to.
pub(crate) fn local_name(name: &str) -> Result<String, FilesError> {
    let name = validate_new_name(name).map_err(FilesError::new)?;
    // `C:x` leaves the folder, `a:b` writes a stream of `a`.
    if cfg!(windows) && (name.contains([':', '*', '?', '"', '<', '>', '|']) || name.contains(|c: char| c < ' ')) {
        return Err(FilesError::new("A name cannot contain : * ? \" < > | or control characters."));
    }
    if cfg!(windows) && name.ends_with('.') {
        return Err(FilesError::new("A name cannot end with a dot."));
    }
    Ok(name)
}

fn child(dir: &str, name: &str) -> Result<PathBuf, FilesError> {
    addressable(Path::new(dir))?;
    Ok(Path::new(dir).join(local_name(name)?))
}

pub fn local_create_file(dir: &str, name: &str) -> Result<(), FilesError> {
    let path = child(dir, name)?;
    match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(_) => Ok(()),
        Err(_) if there(&path) => Err(already_exists(name.trim())),
        Err(e) => Err(FilesError(format!("Cannot create {}: {e}", path.display()))),
    }
}

pub fn local_create_dir(dir: &str, name: &str) -> Result<(), FilesError> {
    let path = child(dir, name)?;
    match fs::create_dir(&path) {
        Ok(()) => Ok(()),
        Err(_) if there(&path) => Err(already_exists(name.trim())),
        Err(e) => Err(FilesError(format!("Cannot create {}: {e}", path.display()))),
    }
}

/// `path` under another name in the same folder. A name that is taken is
/// refused; a change of the capitals alone is not.
pub fn local_rename(path: &str, new_name: &str) -> Result<(), FilesError> {
    let new_name = local_name(new_name)?;
    let from = Path::new(path);
    addressable(from)?;
    let (Some(parent), Some(old_name)) = (from.parent(), from.file_name()) else {
        return Err(FilesError(format!("Cannot rename {path}")));
    };
    let old_name = old_name.to_string_lossy();
    if !there(from) {
        return Err(no_longer_exists(&old_name));
    }
    if old_name == new_name {
        return Ok(());
    }
    let to = parent.join(&new_name);
    // Windows finds the file itself under its name in other capitals.
    let only_capitals = cfg!(windows) && old_name.to_lowercase() == new_name.to_lowercase();
    // A folder may be told to keep capitals apart: then both can be there.
    let taken = if only_capitals {
        fs::read_dir(parent).is_ok_and(|list| list.flatten().any(|e| e.file_name().to_string_lossy() == new_name.as_str()))
    } else {
        there(&to)
    };
    if taken {
        return Err(already_exists(&new_name));
    }
    fs::rename(from, &to).map_err(|e| FilesError(format!("Cannot rename {path}: {e}")))
}

/// Removes `path`: a folder with all it holds, a link or junction alone,
/// with what it leads to left as it is.
pub fn local_delete(path: &str) -> Result<(), FilesError> {
    let target = Path::new(path);
    if path.trim().is_empty() || target.parent().is_none() {
        return Err(FilesError(format!("A drive cannot be deleted: {path}")));
    }
    addressable(target)?;
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    let Ok(meta) = fs::symlink_metadata(target) else {
        return Err(no_longer_exists(&name));
    };
    let removed = if meta.file_type().is_symlink() {
        // A link to a folder goes as a folder, one to a file as a file.
        fs::remove_dir(target).or_else(|_| fs::remove_file(target))
    } else if meta.is_dir() {
        fs::remove_dir_all(target)
    } else {
        fs::remove_file(target)
    };
    removed.map_err(|e| FilesError(format!("Cannot delete {path}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("nexus-ops-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }

        fn dir(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_name_windows_would_read_as_another_is_refused() {
        let tmp = Temp::new("dots");
        fs::create_dir(tmp.0.join("foo")).unwrap();
        fs::write(tmp.0.join("foo").join("kept"), b"x").unwrap();
        // Made as WSL or an archive would make it, past Win32's trimming.
        let odd = format!(r"\\?\{}", tmp.path("foo "));
        fs::write(&odd, b"y").unwrap();
        for result in [local_delete(&tmp.path("foo ")), local_rename(&tmp.path("foo "), "z"), local_create_file(&tmp.path("foo "), "n")] {
            assert!(text(result).contains("dot or a space"));
        }
        assert!(tmp.0.join("foo").join("kept").is_file());
        fs::remove_file(&odd).unwrap();
        for name in ["C:x", "a:s", "what?", "end."] {
            assert!(local_create_file(&tmp.dir(), name).is_err(), "{name}");
        }
        assert!(local_rename(&tmp.path("foo"), "D:x").is_err());
        assert!(tmp.0.join("foo").is_dir());
    }

    fn text(result: Result<(), FilesError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn a_name_is_trimmed_and_may_not_leave_its_folder() {
        assert_eq!(validate_new_name("  a b.txt "), Ok("a b.txt".to_string()));
        assert_eq!(validate_new_name("-rf"), Ok("-rf".to_string()));
        assert_eq!(validate_new_name("   "), Err("This field cannot be empty."));
        for bad in ["a/b", r"a\b", "/", r"..\x"] {
            assert_eq!(validate_new_name(bad), Err("A name cannot contain / or \\."), "{bad}");
        }
        for bad in [".", "..", " .. "] {
            assert_eq!(validate_new_name(bad), Err("'.' and '..' are not names."), "{bad}");
        }
    }

    #[test]
    fn a_taken_name_is_refused_and_nothing_is_touched() {
        let t = Temp::new("taken");
        fs::write(t.path("a.txt"), "old").unwrap();
        fs::create_dir(t.path("d")).unwrap();
        assert_eq!(text(local_create_file(&t.dir(), "a.txt")), "'a.txt' already exists.");
        assert_eq!(text(local_create_file(&t.dir(), "d")), "'d' already exists.");
        assert_eq!(text(local_create_dir(&t.dir(), " d ")), "'d' already exists.");
        assert_eq!(text(local_create_dir(&t.dir(), "a.txt")), "'a.txt' already exists.");
        assert_eq!(text(local_rename(&t.path("d"), "a.txt")), "'a.txt' already exists.");
        assert_eq!(fs::read_to_string(t.path("a.txt")).unwrap(), "old");
        assert!(Path::new(&t.path("d")).is_dir());
    }

    #[test]
    fn a_file_and_a_folder_are_made_and_renamed() {
        let t = Temp::new("make");
        local_create_file(&t.dir(), "f").unwrap();
        local_create_dir(&t.dir(), "d").unwrap();
        assert!(Path::new(&t.path("f")).is_file() && Path::new(&t.path("d")).is_dir());
        local_rename(&t.path("f"), "g").unwrap();
        assert!(!Path::new(&t.path("f")).exists() && Path::new(&t.path("g")).is_file());
        // The same name: nothing to do. Other capitals: done.
        local_rename(&t.path("g"), "g").unwrap();
        local_rename(&t.path("g"), "G").unwrap();
        let names: Vec<String> = fs::read_dir(&t.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.contains(&"G".to_string()), "{names:?}");
        assert_eq!(text(local_rename(&t.path("nope"), "x")), "'nope' no longer exists.");
    }

    #[test]
    fn a_folder_goes_with_what_it_holds() {
        let t = Temp::new("delete");
        fs::create_dir_all(t.0.join("d").join("e")).unwrap();
        fs::write(t.0.join("d").join("e").join("f"), "x").unwrap();
        local_delete(&t.path("d")).unwrap();
        assert!(!Path::new(&t.path("d")).exists());
        assert_eq!(text(local_delete(&t.path("d"))), "'d' no longer exists.");
    }

    #[test]
    fn a_drive_is_not_deleted() {
        let roots: &[&str] = if cfg!(windows) { &[r"C:\", "/", ""] } else { &["/", ""] };
        for root in roots {
            assert!(text(local_delete(root)).starts_with("A drive cannot be deleted"), "{root:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_goes_and_what_it_leads_to_stays() {
        let t = Temp::new("junction");
        fs::create_dir(t.path("target")).unwrap();
        fs::write(t.0.join("target").join("keep"), "x").unwrap();
        fs::create_dir(t.path("holder")).unwrap();
        for link in [t.path("link"), t.0.join("holder").join("inner").to_string_lossy().into_owned()] {
            let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J", &link, &t.path("target")]).output().unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        local_delete(&t.path("link")).unwrap();
        // A junction inside a folder that goes is not followed either.
        local_delete(&t.path("holder")).unwrap();
        assert!(!Path::new(&t.path("link")).exists() && !Path::new(&t.path("holder")).exists());
        assert!(t.0.join("target").join("keep").is_file());
    }
}
