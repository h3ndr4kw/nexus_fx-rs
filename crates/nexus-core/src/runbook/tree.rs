//! The folder of runbooks as the sidebar's Files tab shows it, and what that tab
//! may do to it: a new notebook or folder, a copy or a move, another name, a
//! removal (`lib/widgets/interactive_runbook_sidebar_files.dart`).
//!
//! Blocking: call these off the UI thread when the folder may be large.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::files::local::FilesError;
use crate::files::ops::{already_exists, validate_new_name};

/// The files the tree lists (`_supportedExtensions`).
pub const SUPPORTED_EXTENSIONS: [&str; 8] = [".nxnb", ".md", ".markdown", ".docx", ".sh", ".bash", ".txt", ".conf"];

/// The folder that keeps a notebook's pictures (`NotebookImages.folderName`).
pub const IMAGES_FOLDER: &str = "images";

/// A folder is not followed deeper than this, so a link that loops ends.
const MAX_DEPTH: usize = 32;

/// `_normalizePath`: how paths are compared and kept in the expanded set.
pub fn normalize(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `_extractFileName`.
pub fn file_name(path: &Path) -> String {
    let normalized = normalize(path);
    normalized.split('/').rfind(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| path.display().to_string())
}

/// `_extractExtension`: from the last dot, lower case; empty without a dot.
pub fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(dot) => name[dot..].to_lowercase(),
        None => String::new(),
    }
}

pub fn is_supported(name: &str) -> bool {
    SUPPORTED_EXTENSIONS.contains(&extension(name).as_str())
}

/// One row of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNode {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

/// What `_iconForFile` picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileIcon {
    Notebook,
    Markdown,
    Word,
    Script,
    Other,
}

pub fn icon_kind(file_name: &str) -> FileIcon {
    match extension(file_name).as_str() {
        ".nxnb" => FileIcon::Notebook,
        ".md" | ".markdown" => FileIcon::Markdown,
        ".docx" => FileIcon::Word,
        ".sh" | ".bash" => FileIcon::Script,
        _ => FileIcon::Other,
    }
}

/// `_loadFiles`: the rows of `root` with the folders in `expanded` opened.
/// Folders come first, then files, each by name without regard to case. A
/// folder that cannot be read has no rows; a missing root has none at all.
pub fn scan(root: &Path, expanded: &HashSet<String>) -> Vec<TreeNode> {
    let mut nodes = Vec::new();
    if root.is_dir() {
        scan_dir(root, 0, expanded, &mut nodes);
    }
    nodes
}

fn scan_dir(dir: &Path, depth: usize, expanded: &HashSet<String>, nodes: &mut Vec<TreeNode>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        let name = file_name(&path);
        // `is_dir` / `is_file` follow a link, as Dart's `is Directory` does.
        if path.is_dir() {
            dirs.push((name, path));
        } else if path.is_file() && is_supported(&name) {
            files.push((name, path));
        }
    }
    let key = |entry: &(String, PathBuf)| entry.0.to_lowercase();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    for (name, path) in dirs {
        // `_isImagesFolderWithoutNotebooks`: the pictures' folder is not a folder to browse.
        if is_images_folder_without_notebooks(&path) {
            continue;
        }
        let open = expanded.contains(&normalize(&path));
        nodes.push(TreeNode { path: path.clone(), name, depth, is_dir: true, expanded: open });
        if open && depth < MAX_DEPTH {
            scan_dir(&path, depth + 1, expanded, nodes);
        }
    }
    for (name, path) in files {
        nodes.push(TreeNode { path, name, depth, is_dir: false, expanded: false });
    }
}

/// A folder named `images` that holds no notebook document.
pub fn is_images_folder_without_notebooks(dir: &Path) -> bool {
    if file_name(dir).to_lowercase() != IMAGES_FOLDER {
        return false;
    }
    match fs::read_dir(dir) {
        Ok(read) => !read.flatten().any(|e| e.path().is_file() && is_supported(&file_name(&e.path()))),
        Err(_) => false,
    }
}

fn io_error(action: &str, e: std::io::Error) -> FilesError {
    FilesError(format!("Could not {action}: {e}"))
}

pub(crate) fn validated(name: &str) -> Result<String, FilesError> {
    let name = validate_new_name(name).map_err(|why| FilesError(why.to_string()))?;
    check_portable(&name)?;
    Ok(name)
}

/// What Windows does with a name that the file dialog of Dart would also
/// have refused: a drive prefix (`C:x` joins to somewhere else), a stream
/// (`a:b`), characters it forbids, a trailing dot or space (dropped, so the
/// path returned would not be the file made), and device names.
fn check_portable(name: &str) -> Result<(), FilesError> {
    let refuse = |why: &str| Err(FilesError(why.to_string()));
    if name.chars().any(|c| matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*') || c.is_control()) {
        return refuse("A name cannot contain : < > \" | ? * or control characters.");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return refuse("A name cannot end with a dot or a space.");
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit() && stem.as_bytes()[3] != b'0');
    if device {
        return refuse("That name is reserved by Windows.");
    }
    Ok(())
}

/// Takes `ext` (as `.md`) off the end of `text`, whatever its case.
fn strip_suffix_ci(text: &mut String, ext: &str) -> bool {
    let cut = text.len().wrapping_sub(ext.len());
    if text.len() >= ext.len() && text.is_char_boundary(cut) && text[cut..].eq_ignore_ascii_case(ext) {
        text.truncate(cut);
        true
    } else {
        false
    }
}

/// `_promptCreateNewFile`: `typed` loses a `.nxnb` or another supported
/// extension and gets `.nxnb`. The file starts as `# <name>`; one that is
/// there already is left as it is and returned. Returns the path.
pub fn create_notebook(dir: &Path, typed: &str) -> Result<PathBuf, FilesError> {
    let mut base = validated(typed)?;
    strip_suffix_ci(&mut base, ".nxnb");
    for ext in SUPPORTED_EXTENSIONS {
        if strip_suffix_ci(&mut base, ext) {
            break;
        }
    }
    let base = base.trim().to_string();
    if base.is_empty() {
        return Err(FilesError("This field cannot be empty.".into()));
    }
    let name = format!("{base}.nxnb");
    fs::create_dir_all(dir).map_err(|e| io_error(&format!("create \"{name}\""), e))?;
    let path = dir.join(&name);
    if !path.exists() {
        fs::write(&path, format!("# {base}\n")).map_err(|e| io_error(&format!("create \"{name}\""), e))?;
    }
    Ok(path)
}

/// `_promptCreateNewFolder`: a folder that is there already is fine.
pub fn create_folder(dir: &Path, typed: &str) -> Result<PathBuf, FilesError> {
    let name = validated(typed)?;
    let path = dir.join(&name);
    fs::create_dir_all(&path).map_err(|e| io_error(&format!("create folder \"{name}\""), e))?;
    Ok(path)
}

/// `_confirmAndDeleteFile`.
pub fn delete_file(path: &Path) -> Result<(), FilesError> {
    if path.exists() {
        fs::remove_file(path).map_err(|e| io_error(&format!("delete \"{}\"", file_name(path)), e))?;
    }
    Ok(())
}

/// `_confirmAndDeleteFolder`: the folder and all it holds.
pub fn delete_folder(path: &Path) -> Result<(), FilesError> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|e| io_error(&format!("delete folder \"{}\"", file_name(path)), e))?;
    }
    Ok(())
}

/// What a paste did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pasted {
    /// A folder cannot go into itself: nothing happened, the clipboard stays.
    Refused,
    /// A cut that would put a thing where it is: nothing moved, the clipboard is let go.
    Unchanged,
    /// The new path.
    Done(PathBuf),
}

/// `_pasteSelection`. A copy that finds its name taken is named `<name>_copy`,
/// then `_copy_2`, `_copy_3`. A cut that finds its name taken is refused (Dart
/// would replace a file there; a runbook is not worth losing that way).
pub fn paste(source: &Path, target_dir: &Path, cut: bool) -> Result<Pasted, FilesError> {
    let is_dir = source.is_dir();
    if !is_dir && !source.is_file() {
        return Err(FilesError(format!("'{}' no longer exists.", file_name(source))));
    }
    let name = file_name(source);
    if is_dir {
        let src = normalize(source).to_lowercase();
        let dst = normalize(target_dir).to_lowercase();
        if dst == src || dst.starts_with(&format!("{src}/")) {
            return Ok(Pasted::Refused);
        }
    }
    let same_parent = source.parent().map(normalize) == Some(normalize(target_dir));
    if cut {
        if same_parent {
            return Ok(Pasted::Unchanged);
        }
        let dest = target_dir.join(&name);
        if dest.exists() {
            return Err(already_exists(&name));
        }
        fs::rename(source, &dest).map_err(|e| io_error(&format!("move {}\"{name}\"", if is_dir { "folder " } else { "" }), e))?;
        return Ok(Pasted::Done(dest));
    }
    let dest = free_copy_name(target_dir, &name, is_dir);
    let action = format!("copy {}\"{name}\"", if is_dir { "folder " } else { "" });
    if is_dir {
        copy_dir(source, &dest).map_err(|e| io_error(&action, e))?;
    } else {
        fs::copy(source, &dest).map_err(|e| io_error(&action, e))?;
    }
    Ok(Pasted::Done(dest))
}

/// The path a copy of `name` takes in `dir`.
fn free_copy_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let plain = dir.join(name);
    if !plain.exists() {
        return plain;
    }
    let (base, ext) = if is_dir {
        (name.to_string(), String::new())
    } else {
        let ext = extension(name);
        let cut = name.len().wrapping_sub(ext.len());
        if !ext.is_empty() && name.len() >= ext.len() && name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(&ext) {
            // The extension keeps the case it has.
            (name[..cut].to_string(), name[cut..].to_string())
        } else {
            (name.to_string(), String::new())
        }
    };
    let first = dir.join(format!("{base}_copy{ext}"));
    if !first.exists() {
        return first;
    }
    let mut n = 2;
    loop {
        let candidate = dir.join(format!("{base}_copy_{n}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

/// Folders deeper than this are not copied (a loop made by a junction would never end).
const MAX_COPY_DEPTH: usize = 32;

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    copy_dir_at(src, dst, 0)
}

fn copy_dir_at(src: &Path, dst: &Path, depth: usize) -> std::io::Result<()> {
    if depth >= MAX_COPY_DEPTH {
        return Err(std::io::Error::other("the folder is nested too deeply"));
    }
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        // A link (symlink or junction) is not followed: it may lead out of the folder, or round to it.
        if entry.file_type()?.is_symlink() {
            continue;
        }
        let to = dst.join(entry.file_name());
        let path = entry.path();
        if path.is_dir() {
            copy_dir_at(&path, &to, depth + 1)?;
        } else if path.is_file() {
            fs::copy(&path, &to)?;
        }
    }
    Ok(())
}

/// `_promptRenameSelection`: a file keeps its extension when the new name
/// has none. `None` when the name is the one it has. A name that is taken is
/// refused (Dart would replace a file there).
pub fn rename(path: &Path, typed: &str) -> Result<Option<PathBuf>, FilesError> {
    let mut name = validated(typed)?;
    let is_dir = path.is_dir();
    if !is_dir {
        let old_ext = extension(&file_name(path));
        if extension(&name).is_empty() && !old_ext.is_empty() {
            name.push_str(&old_ext);
        }
    }
    let parent = path.parent().ok_or_else(|| FilesError("This has no folder to rename in.".into()))?;
    let target = parent.join(&name);
    if normalize(&target) == normalize(path) {
        return Ok(None);
    }
    // `readme.md` to `README.md` is the same file on Windows: not a clash.
    let case_only = normalize(&target).to_lowercase() == normalize(path).to_lowercase();
    if target.exists() && !case_only {
        return Err(already_exists(&name));
    }
    fs::rename(path, &target).map_err(|e| io_error(&format!("rename \"{}\"", file_name(path)), e))?;
    Ok(Some(target))
}

/// `_updateOpenTabsAfterMoveOrRename`: where `open` is after `old` became
/// `new`; `None` when `open` is not under `old`.
pub fn moved_path(old: &Path, new: &Path, is_dir: bool, open: &Path) -> Option<PathBuf> {
    let (old_n, new_n, open_n) = (normalize(old), normalize(new), normalize(open));
    if !is_dir {
        return (open_n == old_n).then(|| new.to_path_buf());
    }
    let prefix = if old_n.ends_with('/') { old_n } else { format!("{old_n}/") };
    open_n.strip_prefix(&prefix).map(|rest| PathBuf::from(format!("{new_n}/{rest}")))
}

/// Whether `path` is `folder` or under it, for the tabs a deleted folder closes.
pub fn is_within(folder: &Path, path: &Path) -> bool {
    let (f, p) = (normalize(folder), normalize(path));
    let prefix = if f.ends_with('/') { f.clone() } else { format!("{f}/") };
    p == f || p.starts_with(&prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn names(nodes: &[TreeNode]) -> Vec<(String, usize)> {
        nodes.iter().map(|n| (n.name.clone(), n.depth)).collect()
    }

    #[test]
    fn extensions_and_icons_follow_dart() {
        assert_eq!(extension("Deploy.NXNB"), ".nxnb");
        assert_eq!(extension("noext"), "");
        assert!(is_supported("a.MD") && is_supported("x.conf") && !is_supported("x.png") && !is_supported("x"));
        assert_eq!(icon_kind("a.nxnb"), FileIcon::Notebook);
        assert_eq!(icon_kind("a.markdown"), FileIcon::Markdown);
        assert_eq!(icon_kind("a.docx"), FileIcon::Word);
        assert_eq!(icon_kind("a.bash"), FileIcon::Script);
        assert_eq!(icon_kind("a.txt"), FileIcon::Other);
        assert_eq!(file_name(Path::new(r"C:\a\b\c.md")), "c.md");
    }

    #[test]
    fn the_tree_lists_folders_first_and_by_name_without_case() {
        let d = temp();
        write(&d.path().join("b.md"), "");
        write(&d.path().join("A.nxnb"), "");
        write(&d.path().join("skip.png"), "");
        write(&d.path().join("zeta/inner.sh"), "");
        write(&d.path().join("Alpha/deep/x.txt"), "");
        let none = HashSet::new();
        assert_eq!(names(&scan(d.path(), &none)), vec![("Alpha".into(), 0), ("zeta".into(), 0), ("A.nxnb".into(), 0), ("b.md".into(), 0)]);
        let mut open = HashSet::new();
        open.insert(normalize(&d.path().join("Alpha")));
        open.insert(normalize(&d.path().join("Alpha/deep")));
        let rows = scan(d.path(), &open);
        assert_eq!(
            names(&rows),
            vec![("Alpha".into(), 0), ("deep".into(), 1), ("x.txt".into(), 2), ("zeta".into(), 0), ("A.nxnb".into(), 0), ("b.md".into(), 0)]
        );
        assert!(rows[0].expanded && rows[1].expanded && !rows[3].expanded);
    }

    #[test]
    fn a_missing_root_has_no_rows() {
        let d = temp();
        assert!(scan(&d.path().join("nope"), &HashSet::new()).is_empty());
    }

    #[test]
    fn the_images_folder_hides_unless_it_holds_a_notebook() {
        let d = temp();
        write(&d.path().join("images/pic.png"), "");
        write(&d.path().join("Images2/a.md"), "");
        assert_eq!(names(&scan(d.path(), &HashSet::new())), vec![("Images2".into(), 0)]);
        write(&d.path().join("images/notes.md"), "");
        assert_eq!(names(&scan(d.path(), &HashSet::new())).len(), 2);
    }

    #[test]
    fn a_new_notebook_gets_the_extension_and_a_title_and_keeps_an_old_file() {
        let d = temp();
        let p = create_notebook(d.path(), "checklist").unwrap();
        assert_eq!(p, d.path().join("checklist.nxnb"));
        assert_eq!(fs::read_to_string(&p).unwrap(), "# checklist\n");
        assert_eq!(create_notebook(d.path(), "plan.md").unwrap(), d.path().join("plan.nxnb"));
        assert_eq!(create_notebook(d.path(), "x.NXNB").unwrap(), d.path().join("x.nxnb"));
        fs::write(&p, "mine").unwrap();
        assert_eq!(create_notebook(d.path(), "checklist").unwrap(), p);
        assert_eq!(fs::read_to_string(&p).unwrap(), "mine");
        let made = create_notebook(&d.path().join("new/sub"), "deep").unwrap();
        assert!(made.is_file());
    }

    #[test]
    fn names_that_leave_the_folder_or_are_empty_are_refused() {
        let d = temp();
        for bad in ["", "  ", "../x", "a/b", r"a\b", ".", "..", ".nxnb"] {
            assert!(create_notebook(d.path(), bad).is_err(), "{bad:?}");
        }
        for bad in ["", "..", "a/b"] {
            assert!(create_folder(d.path(), bad).is_err(), "{bad:?}");
        }
        assert!(rename(&d.path().join("x"), "../y").is_err());
    }

    #[test]
    fn a_new_folder_may_exist_already() {
        let d = temp();
        let p = create_folder(d.path(), "ops").unwrap();
        assert!(p.is_dir());
        assert_eq!(create_folder(d.path(), "ops").unwrap(), p);
    }

    #[test]
    fn delete_removes_a_file_or_a_folder_with_its_contents() {
        let d = temp();
        write(&d.path().join("f/a.md"), "");
        write(&d.path().join("g.md"), "");
        delete_folder(&d.path().join("f")).unwrap();
        delete_file(&d.path().join("g.md")).unwrap();
        assert!(!d.path().join("f").exists() && !d.path().join("g.md").exists());
        delete_file(&d.path().join("gone.md")).unwrap();
    }

    #[test]
    fn a_copy_takes_the_next_free_copy_name() {
        let d = temp();
        write(&d.path().join("a.md"), "one");
        write(&d.path().join("sub/x.md"), "");
        let r = paste(&d.path().join("a.md"), d.path(), false).unwrap();
        assert_eq!(r, Pasted::Done(d.path().join("a_copy.md")));
        let r = paste(&d.path().join("a.md"), d.path(), false).unwrap();
        assert_eq!(r, Pasted::Done(d.path().join("a_copy_2.md")));
        let r = paste(&d.path().join("a.md"), &d.path().join("sub"), false).unwrap();
        assert_eq!(r, Pasted::Done(d.path().join("sub/a.md")));
        assert_eq!(fs::read_to_string(d.path().join("sub/a.md")).unwrap(), "one");
    }

    #[test]
    fn a_folder_copies_with_its_contents_and_never_into_itself() {
        let d = temp();
        write(&d.path().join("f/in/a.md"), "x");
        let r = paste(&d.path().join("f"), d.path(), false).unwrap();
        assert_eq!(r, Pasted::Done(d.path().join("f_copy")));
        assert_eq!(fs::read_to_string(d.path().join("f_copy/in/a.md")).unwrap(), "x");
        assert_eq!(paste(&d.path().join("f"), &d.path().join("f"), false).unwrap(), Pasted::Refused);
        assert_eq!(paste(&d.path().join("f"), &d.path().join("f/in"), true).unwrap(), Pasted::Refused);
    }

    #[test]
    fn a_cut_moves_and_is_unchanged_in_its_own_folder_and_will_not_replace() {
        let d = temp();
        write(&d.path().join("a.md"), "");
        write(&d.path().join("sub/b.md"), "");
        write(&d.path().join("sub/a.md"), "taken");
        assert_eq!(paste(&d.path().join("a.md"), d.path(), true).unwrap(), Pasted::Unchanged);
        let err = paste(&d.path().join("a.md"), &d.path().join("sub"), true).unwrap_err();
        assert!(err.0.contains("already exists"), "{err}");
        assert!(d.path().join("a.md").exists());
        let r = paste(&d.path().join("sub/b.md"), d.path(), true).unwrap();
        assert_eq!(r, Pasted::Done(d.path().join("b.md")));
        assert!(!d.path().join("sub/b.md").exists());
    }

    #[test]
    fn pasting_what_has_gone_says_so() {
        let d = temp();
        let err = paste(&d.path().join("gone.md"), d.path(), false).unwrap_err();
        assert_eq!(err.0, "'gone.md' no longer exists.");
    }

    #[test]
    fn rename_keeps_the_extension_and_refuses_a_taken_name() {
        let d = temp();
        write(&d.path().join("a.nxnb"), "");
        write(&d.path().join("b.nxnb"), "");
        write(&d.path().join("dir/x.md"), "");
        assert_eq!(rename(&d.path().join("a.nxnb"), "c").unwrap(), Some(d.path().join("c.nxnb")));
        assert_eq!(rename(&d.path().join("c.nxnb"), "c.nxnb").unwrap(), None);
        assert!(rename(&d.path().join("c.nxnb"), "b").unwrap_err().0.contains("already exists"));
        assert_eq!(rename(&d.path().join("c.nxnb"), "d.md").unwrap(), Some(d.path().join("d.md")));
        assert_eq!(rename(&d.path().join("dir"), "dir2").unwrap(), Some(d.path().join("dir2")));
        assert!(d.path().join("dir2/x.md").exists());
    }

    #[test]
    fn open_paths_follow_a_move_or_a_rename() {
        let old = Path::new("C:/r/f");
        let new = Path::new("C:/r/g");
        assert_eq!(moved_path(old, new, true, Path::new(r"C:\r\f\in\a.md")), Some(PathBuf::from("C:/r/g/in/a.md")));
        assert_eq!(moved_path(old, new, true, Path::new("C:/r/ff/a.md")), None);
        assert_eq!(moved_path(Path::new("C:/r/a.md"), Path::new("C:/r/b.md"), false, Path::new("C:/r/a.md")), Some(PathBuf::from("C:/r/b.md")));
        assert!(is_within(old, Path::new("C:/r/f")) && is_within(old, Path::new(r"C:\r\f\x")) && !is_within(old, Path::new("C:/r/ff")));
    }

    #[test]
    fn names_that_leave_the_folder_or_mean_a_device_are_refused() {
        let dir = temp();
        for bad in ["C:evil", "D:x", "a:b", "a<b", "a|b", "a?b", "a*b", "a\"b", "a.", "CON", "nul", "Com1", "LPT9.txt", "aux.md", "a\u{1}b"] {
            assert!(create_folder(dir.path(), bad).is_err(), "folder {bad:?}");
            assert!(create_notebook(dir.path(), bad).is_err(), "notebook {bad:?}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "nothing was made");
        // Names that only look like those are fine.
        for good in ["console", "COM0", "COM10", "lpt", "a.b", "my notes"] {
            assert!(create_folder(dir.path(), good).is_ok(), "{good}");
        }
        let file = dir.path().join("x.md");
        write(&file, "x");
        assert!(rename(&file, "C:y").is_err() && rename(&file, "y.").is_err() && rename(&file, "PRN").is_err());
        assert!(file.is_file());
    }

    #[test]
    fn an_extension_in_capitals_or_an_odd_letter_is_handled_without_a_panic() {
        let dir = temp();
        // The Kelvin sign lower-cases to `k`: `.mar\u{212A}down` is not `.markdown`.
        let made = create_notebook(dir.path(), "a.mar\u{212A}down").unwrap();
        assert!(made.is_file());
        let made = create_notebook(dir.path(), "Plan.MD").unwrap();
        assert_eq!(file_name(&made), "Plan.nxnb");
        let upper = dir.path().join("FILE.MD");
        write(&upper, "x");
        let sub = dir.path().join("sub");
        fs::create_dir_all(&sub).unwrap();
        assert_eq!(paste(&upper, &sub, false).unwrap(), Pasted::Done(sub.join("FILE.MD")));
        assert_eq!(paste(&upper, &sub, false).unwrap(), Pasted::Done(sub.join("FILE_copy.MD")), "the extension keeps its place and case");
    }

    #[test]
    fn a_rename_that_only_changes_the_case_is_not_a_clash() {
        let dir = temp();
        let file = dir.path().join("readme.md");
        write(&file, "x");
        let new = rename(&file, "README").unwrap();
        assert_eq!(new.as_deref().map(file_name), Some("README.md".to_string()));
        let names: Vec<String> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["README.md"]);
    }

    #[test]
    fn a_folder_goes_nowhere_into_itself_whatever_the_case() {
        let dir = temp();
        let a = dir.path().join("A");
        fs::create_dir_all(a.join("b")).unwrap();
        let inside = PathBuf::from(a.join("b").to_string_lossy().to_uppercase());
        assert_eq!(paste(&a, &inside, false).unwrap(), Pasted::Refused);
        assert_eq!(paste(&a, &a, false).unwrap(), Pasted::Refused);
    }

    #[test]
    fn a_copy_of_a_folder_that_is_too_deep_stops_with_an_error() {
        let dir = temp();
        let mut deep = dir.path().join("src");
        for _ in 0..40 {
            deep = deep.join("d");
        }
        fs::create_dir_all(&deep).unwrap();
        let target = dir.path().join("dst");
        fs::create_dir_all(&target).unwrap();
        let err = paste(&dir.path().join("src"), &target, false).unwrap_err();
        assert!(err.0.contains("copy folder"), "{}", err.0);
    }
}
