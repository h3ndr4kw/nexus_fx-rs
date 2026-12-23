//! Where the app keeps its files, and the one-time import from the Dart app.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::sessions::nxsh::{NXSH_EXTENSION, NXSH_FOLDER_FILE, reason};
use crate::settings::{Settings, parse_settings, render_settings};

#[derive(Clone, Debug)]
pub struct AppPaths {
    home: PathBuf,
    documents: PathBuf,
    /// The default sessions folder is beside the logs and notebooks, as on
    /// Linux, and not in the data root.
    sessions_in_documents: bool,
}

/// Written last by the first-run import; the import is complete once it exists.
pub const IMPORT_MARKER: &str = ".import-complete";

const STAGING_PREFIX: &str = ".nexus_fx-rs.importing-";

const SESSIONS_STAGING_PREFIX: &str = "Sessions.importing-";

const SESSIONS_DIR: &str = "Sessions";

const LEGACY_SESSIONS: &str = "sessions.json";

/// Copied as they are; the sessions are handled apart.
const DART_FILES: [&[&str]; 3] = [&["known_hosts.json"], &["snippets.json"], &["config", "settings.yaml"]];

#[derive(Clone, Debug)]
pub enum FirstRunImport {
    AlreadyInitialised,
    /// Copied from the Dart app, or from the sessions folder this app had
    /// before (`bring_earlier_sessions`).
    CopiedFromDart(Vec<PathBuf>),
    NothingToCopy,
    /// The import could not finish; no data root was left behind, so the
    /// next start retries. Holds the reason.
    Failed(String),
}

impl AppPaths {
    /// Home from `USERPROFILE` (or `HOME`), documents from the system.
    ///
    /// `NEXUS_DOCUMENTS_DIR`, when set and non-empty, replaces the documents
    /// folder. It is for tests only (so a test run never writes logs into the
    /// user's real Documents); the app itself never sets it.
    pub fn from_env() -> AppPaths {
        AppPaths::from_vars(|name| std::env::var_os(name))
    }

    fn from_vars(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> AppPaths {
        let non_empty = |name: &str| var(name).filter(|v| !v.is_empty());
        let home = non_empty("USERPROFILE")
            .or_else(|| non_empty("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let documents = non_empty("NEXUS_DOCUMENTS_DIR")
            .map(PathBuf::from)
            .or_else(dirs::document_dir)
            .unwrap_or_else(|| home.join("Documents"));
        AppPaths { home, documents, sessions_in_documents: cfg!(target_os = "linux") }
    }

    pub fn with_roots(home: &Path, documents: &Path) -> AppPaths {
        AppPaths { home: home.to_path_buf(), documents: documents.to_path_buf(), sessions_in_documents: false }
    }

    /// The layout of Linux: the default sessions folder is
    /// `Documents/NexusFX/Sessions`.
    pub fn with_sessions_in_documents(mut self) -> AppPaths {
        self.sessions_in_documents = true;
        self
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn data_root(&self) -> PathBuf {
        self.home.join(".nexus_fx-rs")
    }

    pub fn dart_data_root(&self) -> PathBuf {
        self.home.join(".nexus_fx")
    }

    pub fn import_marker(&self) -> PathBuf {
        self.data_root().join(IMPORT_MARKER)
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_root().join("config").join("settings.yaml")
    }

    /// The single file sessions were kept in before `.nxsh` files.
    pub fn legacy_sessions_file(&self) -> PathBuf {
        self.data_root().join(LEGACY_SESSIONS)
    }

    pub fn default_sessions_dir(&self) -> PathBuf {
        if self.sessions_in_documents {
            self.documents.join("NexusFX").join(SESSIONS_DIR)
        } else {
            self.data_root().join(SESSIONS_DIR)
        }
    }

    /// Where the Dart app keeps its sessions unless its settings say else.
    pub fn dart_default_sessions_dir(&self) -> PathBuf {
        self.documents.join("NexusFX").join(SESSIONS_DIR)
    }

    /// The `sessions_folder` setting, or the default when it is blank.
    pub fn sessions_folder(&self, settings: &Settings) -> PathBuf {
        match settings.sessions_folder.trim() {
            "" => self.default_sessions_dir(),
            folder => PathBuf::from(folder),
        }
    }

    pub fn known_hosts_file(&self) -> PathBuf {
        self.data_root().join("known_hosts.json")
    }

    pub fn snippets_file(&self) -> PathBuf {
        self.data_root().join("snippets.json")
    }

    /// The user's Documents folder.
    pub fn documents(&self) -> &Path {
        &self.documents
    }

    pub fn default_logs_dir(&self) -> PathBuf {
        self.documents.join("NexusFX").join("logs")
    }

    pub fn default_runbook_dir(&self) -> PathBuf {
        self.documents.join("NexusFX").join("nxnb")
    }

    pub fn app_log_file(&self) -> PathBuf {
        self.default_logs_dir().join("app-rs.log")
    }

    /// Runs until the import marker exists in the data root. With no data
    /// root, copies the Dart app's data (read-only on the Dart side) into a
    /// temporary sibling folder, writes the marker there and renames it to the
    /// data root only after every copy succeeded. With a data root but no
    /// marker (something wrote there first, or an older version imported),
    /// copies only what is not there yet and then writes the marker. An
    /// existing file is never overwritten. On failure no marker exists, so the
    /// import can be retried.
    pub fn import_from_dart_if_first_run(&self) -> FirstRunImport {
        match self.import_inner() {
            Ok(outcome) => outcome,
            Err(e) => FirstRunImport::Failed(e.to_string()),
        }
    }

    fn import_inner(&self) -> io::Result<FirstRunImport> {
        let root = self.data_root();
        let brought = self.bring_earlier_sessions()?;
        if self.import_marker().exists() {
            return Ok(brought.map_or(FirstRunImport::AlreadyInitialised, |dir| FirstRunImport::CopiedFromDart(vec![dir])));
        }
        remove_stale(&self.home, STAGING_PREFIX);
        if root.exists() {
            remove_stale(&root, SESSIONS_STAGING_PREFIX);
            let copied = self.copy_missing(&root, &root)?;
            crate::fsio::write_atomic(&self.import_marker(), b"")?;
            return Ok(outcome_of(copied));
        }
        let staging = self.home.join(format!("{STAGING_PREFIX}{}", std::process::id()));
        let result = self.copy_into(&staging, &root);
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }

    /// The first Linux builds had their sessions in the data root. They are
    /// copied once to the folder in Documents, when that is not there yet; the
    /// earlier folder stays as it is. Returns the new folder when it was made.
    fn bring_earlier_sessions(&self) -> io::Result<Option<PathBuf>> {
        if !self.sessions_in_documents {
            return Ok(None);
        }
        let (from, to) = (self.data_root().join(SESSIONS_DIR), self.default_sessions_dir());
        if let Some(parent) = to.parent() {
            remove_stale(parent, SESSIONS_STAGING_PREFIX);
        }
        if !from.is_dir() || to.exists() {
            return Ok(None);
        }
        place_whole(&to, |temp| copy_all(&from, temp))?;
        Ok(Some(to))
    }

    fn copy_into(&self, staging: &Path, root: &Path) -> io::Result<FirstRunImport> {
        fs::create_dir_all(staging)?;
        let copied = self.copy_missing(staging, root)?;
        crate::fsio::write_atomic(&staging.join(IMPORT_MARKER), b"")?;
        fs::rename(staging, root)?;
        Ok(outcome_of(copied))
    }

    /// Copies what `dest` does not hold yet; returns the copied paths as they
    /// will be named under `root`.
    fn copy_missing(&self, dest: &Path, root: &Path) -> io::Result<Vec<PathBuf>> {
        let dart = self.dart_data_root();
        let mut copied = Vec::new();
        for parts in DART_FILES {
            if copy_file(&dart, dest, parts)? {
                copied.push(join_all(root, parts));
            }
        }
        // Sessions come as one whole or not at all: the old file and a folder
        // of files would otherwise be mixed.
        let (sessions, shown) = if self.sessions_in_documents {
            (self.default_sessions_dir(), self.default_sessions_dir())
        } else {
            (dest.join(SESSIONS_DIR), root.join(SESSIONS_DIR))
        };
        if dest.join(LEGACY_SESSIONS).exists() || sessions.exists() {
            return Ok(copied);
        }
        match self.dart_sessions()? {
            Some((source, entries)) => {
                place_whole(&sessions, |temp| copy_tree(&source, temp, &entries))?;
                copied.push(shown);
            }
            None => {
                if copy_file(&dart, dest, &[LEGACY_SESSIONS])? {
                    copied.push(root.join(LEGACY_SESSIONS));
                }
            }
        }
        Ok(copied)
    }

    /// The sessions folder the Dart app uses and what to copy from it, or
    /// `None` when Dart still keeps its sessions in the single file. Only
    /// reads: `NxshStore::load` would finish interrupted renames there.
    fn dart_sessions(&self) -> io::Result<Option<(PathBuf, Vec<TreeEntry>)>> {
        let dart = self.dart_data_root();
        // Dart's own rule for a move that was interrupted: the old file is
        // still the one in use.
        if dart.join("sessions.json.migrating").exists() && dart.join(LEGACY_SESSIONS).is_file() {
            return Ok(None);
        }
        let file = join_all(&dart, &["config", "settings.yaml"]);
        let text = match fs::read_to_string(&file) {
            Ok(text) => Some(text),
            // No file, or not text: Dart runs on its defaults then.
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidData) => None,
            // Anything else could hide the folder the sessions are in.
            Err(e) => {
                let message = format!("{} cannot be read: {}", file.display(), reason(&e));
                return Err(io::Error::other(message));
            }
        };
        let setting = text
            .and_then(|text| parse_settings(&text).ok())
            .map(|s| s.sessions_folder.trim().to_owned())
            .filter(|s| !s.is_empty());
        let source = setting.map(PathBuf::from).unwrap_or_else(|| self.dart_default_sessions_dir());
        match list_session_tree(&source) {
            Ok(entries) => Ok(entries.filter(|e| holds_session_files(e)).map(|entries| (source, entries))),
            // Without a Dart install there is nothing that could be missed.
            Err(_) if !dart.is_dir() => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// A directory (`true`) or file below a sessions folder.
type TreeEntry = (PathBuf, bool);

fn outcome_of(copied: Vec<PathBuf>) -> FirstRunImport {
    if copied.is_empty() { FirstRunImport::NothingToCopy } else { FirstRunImport::CopiedFromDart(copied) }
}

fn join_all(base: &Path, parts: &[&str]) -> PathBuf {
    parts.iter().fold(base.to_path_buf(), |p, part| p.join(part))
}

/// Removes folders left in `dir` by killed runs (any pid).
fn remove_stale(dir: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Copies one Dart file unless `dest` already has it. A source that exists but
/// is not a readable file is an error, not skipped.
fn copy_file(dart: &Path, dest: &Path, parts: &[&str]) -> io::Result<bool> {
    let (from, to) = (join_all(dart, parts), join_all(dest, parts));
    if !from.exists() || to.exists() {
        return Ok(false);
    }
    let mut bytes = fs::read(&from)?;
    if parts.last() == Some(&"settings.yaml") {
        bytes = without_sessions_folder(bytes);
    }
    crate::fsio::write_atomic(&to, &bytes)?;
    Ok(true)
}

/// Dart's settings with `sessions_folder` blanked, so this app never writes
/// into the Dart app's sessions folder.
fn without_sessions_folder(bytes: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(b"sessions_folder:") {
            let text = line.trim_ascii_end();
            out.extend_from_slice(b"sessions_folder: ''");
            out.extend_from_slice(&line[text.len()..]);
        } else {
            out.extend_from_slice(line);
        }
    }
    // The line above is how Dart writes the key. A hand-edited file may spell
    // it another way, or put the value on the next line; then the file is
    // written out again without it.
    let parse = |bytes: &[u8]| std::str::from_utf8(bytes).ok().and_then(|text| parse_settings(text).ok());
    let unusual = match parse(&out) {
        Some(settings) => Some(settings).filter(|s| !s.sessions_folder.is_empty()),
        // Blanking the line broke a file that was fine.
        None => parse(&bytes),
    };
    match unusual {
        Some(mut settings) => {
            settings.sessions_folder.clear();
            render_settings(&settings).into_bytes()
        }
        None => out,
    }
}

/// Every directory and session file below `root`, links not followed; `None`
/// when there is no such folder. The errors are the store's wording.
fn list_session_tree(root: &Path) -> io::Result<Option<Vec<TreeEntry>>> {
    let shown = root.display();
    let unreadable = |e: &io::Error| io::Error::other(format!("{shown} cannot be read: {}", reason(e)));
    match fs::metadata(root) {
        Ok(meta) if !meta.is_dir() => return Err(io::Error::other(format!("{shown} is not a folder."))),
        Ok(_) => {}
        Err(e) => {
            let reachable =
                std::path::absolute(root).is_ok_and(|dir| dir.ancestors().take(64).any(Path::is_dir));
            if !reachable {
                return Err(io::Error::other(format!("{shown} is not available. Is its drive connected?")));
            }
            return if e.kind() == io::ErrorKind::NotFound { Ok(None) } else { Err(unreadable(&e)) };
        }
    }
    let mut entries = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(rel) = pending.pop() {
        for entry in fs::read_dir(root.join(&rel)).map_err(|e| unreadable(&e))? {
            let entry = entry.map_err(|e| unreadable(&e))?;
            let kind = entry.file_type().map_err(|e| unreadable(&e))?;
            let name = entry.file_name();
            let child = rel.join(&name);
            if kind.is_dir() {
                pending.push(child.clone());
                entries.push((child, true));
            } else if kind.is_file() {
                let name = name.to_string_lossy().to_ascii_lowercase();
                if is_session_file(&name) || name == NXSH_FOLDER_FILE {
                    entries.push((child, false));
                }
            }
        }
    }
    Ok(Some(entries))
}

/// A lower-cased name of a session file, or of one an interrupted rename left.
fn is_session_file(name: &str) -> bool {
    name.strip_suffix(".renaming").unwrap_or(name).ends_with(NXSH_EXTENSION)
}

fn holds_session_files(entries: &[TreeEntry]) -> bool {
    entries.iter().any(|(path, is_dir)| {
        !is_dir && path.file_name().is_some_and(|n| is_session_file(&n.to_string_lossy().to_ascii_lowercase()))
    })
}

/// Makes the folder `dir` with `fill`, renamed into place when complete, so
/// a copy that stopped half way is never taken for the sessions folder.
fn place_whole(dir: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let temp = dir.with_file_name(format!("{SESSIONS_STAGING_PREFIX}{}", std::process::id()));
    let result = fill(&temp).and_then(|()| fs::rename(&temp, dir));
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result
}

/// Copies a folder of this app with all it holds; links are not followed.
fn copy_all(source: &Path, dest: &Path) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let (kind, to) = (entry.file_type()?, dest.join(entry.file_name()));
        if kind.is_dir() {
            copy_all(&entry.path(), &to)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn copy_tree(source: &Path, dest: &Path, entries: &[TreeEntry]) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for (rel, is_dir) in entries {
        if *is_dir {
            fs::create_dir_all(dest.join(rel))?;
        } else {
            crate::fsio::write_atomic(&dest.join(rel), &fs::read(source.join(rel))?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path written as on Windows, with the separators of this system.
    fn path(text: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) { text.to_string() } else { text.replace('\\', "/") })
    }

    #[test]
    fn paths_follow_the_spec_layout() {
        let p = AppPaths::with_roots(&path(r"C:\Users\u"), &path(r"D:\Docs"));
        assert_eq!(p.data_root(), path(r"C:\Users\u\.nexus_fx-rs"));
        assert_eq!(p.dart_data_root(), path(r"C:\Users\u\.nexus_fx"));
        assert_eq!(p.settings_file(), path(r"C:\Users\u\.nexus_fx-rs\config\settings.yaml"));
        assert_eq!(p.legacy_sessions_file(), path(r"C:\Users\u\.nexus_fx-rs\sessions.json"));
        assert_eq!(p.default_logs_dir(), path(r"D:\Docs\NexusFX\logs"));
        assert_eq!(p.default_runbook_dir(), path(r"D:\Docs\NexusFX\nxnb"));
        assert_eq!(p.app_log_file(), path(r"D:\Docs\NexusFX\logs\app-rs.log"));
    }

    #[test]
    fn documents_override_is_read_only_when_non_empty() {
        use std::ffi::OsString;
        let vars = |docs: Option<&'static str>| {
            move |name: &str| match name {
                "USERPROFILE" => Some(OsString::from(r"C:\Users\u")),
                "NEXUS_DOCUMENTS_DIR" => docs.map(OsString::from),
                _ => None,
            }
        };
        let p = AppPaths::from_vars(vars(Some(r"E:\TestDocs")));
        assert_eq!(p.default_logs_dir(), Path::new(r"E:\TestDocs").join("NexusFX").join("logs"));
        // Empty means unset: the real documents folder is used.
        let p = AppPaths::from_vars(vars(Some("")));
        assert_ne!(p.default_logs_dir(), path(r"NexusFX\logs"));
        assert_eq!(p.home(), Path::new(r"C:\Users\u"));
    }

    fn temp_paths() -> (tempfile::TempDir, AppPaths) {
        let dir = tempfile::tempdir().unwrap();
        let p = AppPaths::with_roots(dir.path(), &dir.path().join("Documents"));
        (dir, p)
    }

    fn seed_dart(p: &AppPaths) -> Vec<(PathBuf, Vec<u8>)> {
        let d = p.dart_data_root();
        fs::create_dir_all(d.join("config")).unwrap();
        let files = vec![
            (d.join("sessions.json"), b"[1]".to_vec()),
            (d.join("known_hosts.json"), b"{\"h\":1}".to_vec()),
            (d.join("snippets.json"), b"[\"s\"]".to_vec()),
            (d.join("config").join("settings.yaml"), b"a: 1\n".to_vec()),
        ];
        for (path, bytes) in &files {
            fs::write(path, bytes).unwrap();
        }
        files
    }

    #[test]
    fn first_run_copies_the_four_dart_files_and_leaves_dart_untouched() {
        let (_dir, p) = temp_paths();
        let sources = seed_dart(&p);
        let FirstRunImport::CopiedFromDart(copied) = p.import_from_dart_if_first_run() else {
            panic!("expected CopiedFromDart");
        };
        assert_eq!(copied.len(), 4);
        let dests = [p.legacy_sessions_file(), p.known_hosts_file(), p.snippets_file(), p.settings_file()];
        for (dest, (src, bytes)) in dests.iter().zip(&sources) {
            assert!(copied.contains(dest));
            assert_eq!(&fs::read(dest).unwrap(), bytes);
            assert_eq!(&fs::read(src).unwrap(), bytes);
        }
    }

    #[test]
    fn second_run_does_not_copy_again() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        p.import_from_dart_if_first_run();
        fs::write(p.dart_data_root().join("sessions.json"), b"changed").unwrap();
        assert!(matches!(
            p.import_from_dart_if_first_run(),
            FirstRunImport::AlreadyInitialised
        ));
        assert_eq!(fs::read(p.legacy_sessions_file()).unwrap(), b"[1]");
    }

    fn temp_paths_with_dart(files: &[(&str, &str)]) -> (AppPaths, tempfile::TempDir) {
        let (dir, p) = temp_paths();
        fs::create_dir_all(p.dart_data_root()).unwrap();
        for (name, text) in files {
            fs::write(p.dart_data_root().join(name), text).unwrap();
        }
        (p, dir)
    }

    #[test]
    fn a_write_after_a_failed_import_does_not_block_the_retry() {
        let (paths, _t) = temp_paths_with_dart(&[("sessions.json", "{\"version\":1}")]);
        crate::fsio::write_atomic(&paths.settings_file(), b"app_theme: nord\n").unwrap();
        let outcome = paths.import_from_dart_if_first_run();
        assert!(matches!(outcome, FirstRunImport::CopiedFromDart(ref v) if v.len() == 1), "{outcome:?}");
        assert_eq!(fs::read_to_string(paths.settings_file()).unwrap(), "app_theme: nord\n");
        assert_eq!(fs::read_to_string(paths.legacy_sessions_file()).unwrap(), "{\"version\":1}");
        assert!(paths.import_marker().exists());
    }

    #[test]
    fn a_completed_import_is_not_repeated() {
        let (paths, _t) = temp_paths_with_dart(&[("sessions.json", "[1]")]);
        assert!(matches!(paths.import_from_dart_if_first_run(), FirstRunImport::CopiedFromDart(_)));
        assert!(paths.import_marker().exists());
        fs::write(paths.dart_data_root().join("sessions.json"), "changed").unwrap();
        fs::write(paths.dart_data_root().join("snippets.json"), "new").unwrap();
        assert!(matches!(paths.import_from_dart_if_first_run(), FirstRunImport::AlreadyInitialised));
        assert_eq!(fs::read_to_string(paths.legacy_sessions_file()).unwrap(), "[1]");
        assert!(!paths.snippets_file().exists());
    }

    #[test]
    fn stale_staging_folders_from_killed_runs_are_removed() {
        let (paths, _t) = temp_paths_with_dart(&[("sessions.json", "[1]")]);
        let stale = paths.home().join(".nexus_fx-rs.importing-999");
        fs::create_dir_all(&stale).unwrap();
        fs::write(stale.join("junk"), "x").unwrap();
        assert!(matches!(paths.import_from_dart_if_first_run(), FirstRunImport::CopiedFromDart(_)));
        assert!(!stale.exists());
    }

    #[test]
    fn a_root_without_marker_and_without_dart_folder_gets_the_marker() {
        let (_dir, p) = temp_paths();
        crate::fsio::write_atomic(&p.settings_file(), b"a: 1\n").unwrap();
        assert!(matches!(p.import_from_dart_if_first_run(), FirstRunImport::NothingToCopy));
        assert!(p.import_marker().exists());
    }

    #[test]
    fn first_run_without_a_dart_folder_creates_the_root_only() {
        let (_dir, p) = temp_paths();
        assert!(matches!(p.import_from_dart_if_first_run(), FirstRunImport::NothingToCopy));
        assert!(p.data_root().is_dir());
    }

    #[test]
    fn a_failed_copy_leaves_no_root_and_the_next_run_retries() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        // The last source cannot be read as a file: copying it fails after
        // the earlier files were already copied.
        let settings = p.dart_data_root().join("config").join("settings.yaml");
        fs::remove_file(&settings).unwrap();
        fs::create_dir(&settings).unwrap();

        let outcome = p.import_from_dart_if_first_run();
        assert!(matches!(outcome, FirstRunImport::Failed(_)), "{outcome:?}");
        assert!(!p.data_root().exists(), "a failed import must not leave a data root");
        let leftovers: Vec<_> = fs::read_dir(p.home())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".nexus_fx-rs"))
            .collect();
        assert!(leftovers.is_empty(), "temp folder left behind: {leftovers:?}");

        // The cause goes away: the next call imports everything.
        fs::remove_dir(&settings).unwrap();
        fs::write(&settings, b"a: 1
").unwrap();
        let FirstRunImport::CopiedFromDart(copied) = p.import_from_dart_if_first_run() else {
            panic!("expected CopiedFromDart on the retry");
        };
        assert_eq!(copied.len(), 4);
        assert_eq!(fs::read(p.settings_file()).unwrap(), b"a: 1
");
        assert_eq!(fs::read(p.legacy_sessions_file()).unwrap(), b"[1]");
    }

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Every entry under `dir`, relative, with the bytes of the files.
    fn snapshot(dir: &Path) -> Vec<(String, Option<Vec<u8>>)> {
        fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                if path.is_dir() {
                    out.push((rel, None));
                    walk(base, &path, out);
                } else {
                    out.push((rel, Some(fs::read(&path).unwrap())));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
    }

    fn names(dir: &Path) -> Vec<String> {
        snapshot(dir).into_iter().map(|(name, _)| name).collect()
    }

    /// A Dart install that already moved to `.nxsh` files in `dir`.
    fn seed_dart_folder(p: &AppPaths, dir: &Path) {
        put(&p.dart_data_root().join("known_hosts.json"), "{}");
        put(&dir.join("web.nxsh"), "web");
        put(&dir.join("F5").join("lb").join("a.nxsh"), "a");
        put(&dir.join("F5").join("folder.nxfolder"), "{}");
        fs::create_dir_all(dir.join("Empty")).unwrap();
        put(&dir.join("notes.txt"), "mine");
    }

    const TREE: [&str; 6] = ["Empty", "F5", "F5/folder.nxfolder", "F5/lb", "F5/lb/a.nxsh", "web.nxsh"];

    fn failure(p: &AppPaths) -> String {
        match p.import_from_dart_if_first_run() {
            FirstRunImport::Failed(reason) => reason,
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    fn imports(p: &AppPaths) -> Vec<PathBuf> {
        match p.import_from_dart_if_first_run() {
            FirstRunImport::CopiedFromDart(copied) => copied,
            other => panic!("expected CopiedFromDart, got {other:?}"),
        }
    }

    #[test]
    fn the_default_sessions_folder_is_inside_the_rust_data_root() {
        let p = AppPaths::with_roots(&path(r"C:\Users\u"), &path(r"D:\Docs"));
        assert_eq!(p.default_sessions_dir(), path(r"C:\Users\u\.nexus_fx-rs\Sessions"));
        assert_eq!(p.dart_default_sessions_dir(), path(r"D:\Docs\NexusFX\Sessions"));
        assert_eq!(p.sessions_folder(&Settings::default()), p.default_sessions_dir());
    }

    fn linux_paths() -> (tempfile::TempDir, AppPaths) {
        let (dir, p) = temp_paths();
        (dir, p.with_sessions_in_documents())
    }

    #[test]
    fn on_linux_the_sessions_are_beside_the_logs_and_notebooks() {
        let vars = |name: &str| match name {
            "HOME" => Some(std::ffi::OsString::from("/home/u")),
            "NEXUS_DOCUMENTS_DIR" => Some(std::ffi::OsString::from("/home/u/Documents")),
            _ => None,
        };
        let base = Path::new("/home/u/Documents").join("NexusFX");
        let p = AppPaths::from_vars(vars);
        assert_eq!(p.default_sessions_dir() == base.join("Sessions"), cfg!(target_os = "linux"));
        let p = p.with_sessions_in_documents();
        assert_eq!(p.default_sessions_dir(), base.join("Sessions"));
        assert_eq!(p.default_logs_dir(), base.join("logs"));
        assert_eq!(p.default_runbook_dir(), base.join("nxnb"));
        let s = Settings { sessions_folder: "/srv/team".into(), ..Default::default() };
        assert_eq!(p.sessions_folder(&s), PathBuf::from("/srv/team"));
    }

    #[test]
    fn sessions_of_an_earlier_linux_build_are_copied_once() {
        let (_dir, p) = linux_paths();
        let old = p.data_root().join("Sessions");
        put(&old.join("web.nxsh"), "web");
        put(&old.join("Team").join("db.nxsh"), "db");
        put(&old.join("groups.nxgroups"), "groups");
        put(&p.import_marker(), "");
        let before = snapshot(&old);
        let new = p.default_sessions_dir();
        assert_eq!(imports(&p), [new.clone()]);
        assert_eq!(fs::read_to_string(new.join("Team").join("db.nxsh")).unwrap(), "db");
        assert_eq!(fs::read_to_string(new.join("groups.nxgroups")).unwrap(), "groups");
        assert_eq!(snapshot(&old), before);
        // The new folder is the one in use: nothing comes over it again.
        fs::remove_file(new.join("web.nxsh")).unwrap();
        assert!(matches!(p.import_from_dart_if_first_run(), FirstRunImport::AlreadyInitialised));
        assert!(!new.join("web.nxsh").exists());
    }

    #[test]
    fn a_folder_already_in_documents_is_used_as_it_is() {
        let (_dir, p) = linux_paths();
        put(&p.data_root().join("Sessions").join("old.nxsh"), "old");
        put(&p.default_sessions_dir().join("mine.nxsh"), "mine");
        p.import_from_dart_if_first_run();
        assert_eq!(names(&p.default_sessions_dir()), ["mine.nxsh"]);
        assert!(p.import_marker().exists());
    }

    #[test]
    fn on_linux_the_import_puts_darts_sessions_in_documents() {
        let (dir, p) = linux_paths();
        let shared = dir.path().join("Shared");
        seed_dart_folder(&p, &shared);
        let settings = p.dart_data_root().join("config").join("settings.yaml");
        put(&settings, &format!("sessions_folder: '{}'\n", shared.display()));
        assert!(imports(&p).contains(&p.default_sessions_dir()));
        assert_eq!(names(&p.default_sessions_dir()), TREE);
        assert!(!p.data_root().join("Sessions").exists());
        // Without a folder the single file comes, as elsewhere.
        let (_dir, p) = linux_paths();
        seed_dart(&p);
        imports(&p);
        assert!(p.legacy_sessions_file().is_file() && !p.default_sessions_dir().exists());
    }

    #[test]
    fn a_sessions_folder_setting_wins() {
        let (_dir, p) = temp_paths();
        let mut s = Settings { sessions_folder: r"  E:\Shared\Sessions  ".into(), ..Default::default() };
        assert_eq!(p.sessions_folder(&s), PathBuf::from(r"E:\Shared\Sessions"));
        s.sessions_folder = "   ".into();
        assert_eq!(p.sessions_folder(&s), p.default_sessions_dir());
    }

    #[test]
    fn first_run_copies_darts_sessions_folder_tree() {
        let (_dir, p) = temp_paths();
        seed_dart_folder(&p, &p.dart_default_sessions_dir());
        // The old file Dart no longer uses is not taken as well.
        put(&p.dart_data_root().join("sessions.json"), "[old]");
        let copied = imports(&p);
        assert!(copied.contains(&p.default_sessions_dir()), "{copied:?}");
        assert_eq!(names(&p.default_sessions_dir()), TREE);
        assert_eq!(fs::read_to_string(p.default_sessions_dir().join("web.nxsh")).unwrap(), "web");
        assert!(!p.legacy_sessions_file().exists());
        assert!(p.import_marker().exists());
    }

    #[test]
    fn darts_sessions_folder_is_taken_even_without_a_dart_data_root() {
        let (_dir, p) = temp_paths();
        put(&p.dart_default_sessions_dir().join("web.nxsh"), "web");
        imports(&p);
        assert_eq!(names(&p.default_sessions_dir()), ["web.nxsh"]);
    }

    #[test]
    fn darts_sessions_folder_setting_is_followed_and_then_blanked() {
        let (dir, p) = temp_paths();
        let shared = dir.path().join("Shared Sessions");
        seed_dart_folder(&p, &shared);
        let settings = p.dart_data_root().join("config").join("settings.yaml");
        put(&settings, &format!("a: 1\r\nsessions_folder: '{}'\r\nb: 2\r\n", shared.display()));
        imports(&p);
        assert_eq!(names(&p.default_sessions_dir()), TREE);
        assert_eq!(fs::read_to_string(p.settings_file()).unwrap(), "a: 1\r\nsessions_folder: ''\r\nb: 2\r\n");
    }

    #[test]
    fn a_sessions_folder_written_in_another_yaml_form_is_still_blanked() {
        let (dir, p) = temp_paths();
        let shared = dir.path().join("Shared");
        put(&shared.join("web.nxsh"), "web");
        let settings = p.dart_data_root().join("config").join("settings.yaml");
        put(&settings, &format!("\"sessions_folder\": '{}'\n", shared.display()));
        imports(&p);
        let copy = fs::read_to_string(p.settings_file()).unwrap();
        assert_eq!(crate::settings::parse_settings(&copy).unwrap().sessions_folder, "", "{copy}");
        assert_eq!(names(&p.default_sessions_dir()), ["web.nxsh"]);
    }

    #[test]
    fn an_unmigrated_dart_copies_sessions_json() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        // A folder without a session file does not count.
        put(&p.dart_default_sessions_dir().join("notes.txt"), "mine");
        imports(&p);
        assert_eq!(fs::read(p.legacy_sessions_file()).unwrap(), b"[1]");
        assert!(!p.default_sessions_dir().exists());
    }

    #[test]
    fn an_interrupted_dart_migration_copies_sessions_json_not_the_folder() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        put(&p.dart_default_sessions_dir().join("web.nxsh"), "half");
        put(&p.dart_data_root().join("sessions.json.migrating"), "x");
        imports(&p);
        assert_eq!(fs::read(p.legacy_sessions_file()).unwrap(), b"[1]");
        assert!(!p.default_sessions_dir().exists());
    }

    #[test]
    fn a_marker_dart_left_without_an_old_file_does_not_hide_its_folder() {
        let (_dir, p) = temp_paths();
        put(&p.dart_data_root().join("sessions.json.migrating"), "x");
        put(&p.dart_default_sessions_dir().join("web.nxsh"), "web");
        imports(&p);
        assert_eq!(names(&p.default_sessions_dir()), ["web.nxsh"]);
    }

    #[test]
    fn the_import_changes_nothing_in_darts_folders() {
        let (_dir, p) = temp_paths();
        let folder = p.dart_default_sessions_dir();
        seed_dart_folder(&p, &folder);
        // A rename Dart did not finish stays as it is there, and arrives.
        put(&folder.join("x.nxsh.renaming"), "x");
        put(&p.dart_data_root().join("config").join("settings.yaml"), "sessions_folder: ''\n");
        let (data, sessions) = (snapshot(&p.dart_data_root()), snapshot(&folder));
        imports(&p);
        assert_eq!(snapshot(&p.dart_data_root()), data);
        assert_eq!(snapshot(&folder), sessions);
        assert!(p.default_sessions_dir().join("x.nxsh.renaming").is_file());
    }

    #[test]
    fn a_dart_sessions_folder_that_is_a_file_fails_the_import() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        put(&p.dart_default_sessions_dir(), "not a folder");
        let reason = failure(&p);
        assert!(reason.ends_with("is not a folder."), "{reason}");
        assert!(!p.data_root().exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_dart_sessions_folder_on_a_missing_drive_fails_the_import() {
        let Some(drive) = ('D'..='Z').rev().find(|d| !Path::new(&format!("{d}:\\")).exists()) else {
            return;
        };
        let (_dir, p) = temp_paths();
        put(
            &p.dart_data_root().join("config").join("settings.yaml"),
            &format!("sessions_folder: '{drive}:\\NexusFX\\Sessions'\n"),
        );
        let reason = failure(&p);
        assert!(reason.ends_with("is not available. Is its drive connected?"), "{reason}");
        assert!(!p.data_root().exists());
    }

    #[test]
    fn a_missing_dart_sessions_folder_is_not_an_error() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        assert!(!p.dart_default_sessions_dir().exists());
        imports(&p);
        assert_eq!(fs::read(p.legacy_sessions_file()).unwrap(), b"[1]");
    }

    #[test]
    fn a_broken_sessions_folder_without_a_dart_install_is_ignored() {
        let (_dir, p) = temp_paths();
        put(&p.dart_default_sessions_dir(), "not a folder");
        assert!(matches!(p.import_from_dart_if_first_run(), FirstRunImport::NothingToCopy));
        assert!(p.import_marker().exists());
    }

    /// Opened with no sharing, so reading it fails until dropped.
    #[cfg(windows)]
    fn hold(path: &Path) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_tree_copy_fails_the_import_and_leaves_no_data_root() {
        let (_dir, p) = temp_paths();
        let folder = p.dart_default_sessions_dir();
        seed_dart_folder(&p, &folder);
        let held = hold(&folder.join("web.nxsh"));
        failure(&p);
        assert!(!p.data_root().exists());
        assert!(!fs::read_dir(p.home())
            .unwrap()
            .any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".nexus_fx-rs")));
        drop(held);
        imports(&p);
        assert_eq!(names(&p.default_sessions_dir()), TREE);
    }

    #[test]
    fn an_existing_root_with_sessions_json_gets_no_sessions_tree() {
        let (_dir, p) = temp_paths();
        seed_dart_folder(&p, &p.dart_default_sessions_dir());
        put(&p.legacy_sessions_file(), "[mine]");
        imports(&p);
        assert!(!p.default_sessions_dir().exists());
        assert_eq!(fs::read_to_string(p.legacy_sessions_file()).unwrap(), "[mine]");
    }

    #[test]
    fn an_existing_root_with_a_sessions_folder_gets_no_sessions_at_all() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        put(&p.default_sessions_dir().join("mine.nxsh"), "mine");
        imports(&p);
        assert!(!p.legacy_sessions_file().exists());
        assert_eq!(names(&p.default_sessions_dir()), ["mine.nxsh"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_tree_copy_into_an_existing_root_leaves_no_sessions_folder() {
        let (_dir, p) = temp_paths();
        let folder = p.dart_default_sessions_dir();
        seed_dart_folder(&p, &folder);
        fs::create_dir_all(p.data_root()).unwrap();
        // Left by a killed run.
        put(&p.data_root().join("Sessions.importing-999").join("old.nxsh"), "old");
        let held = hold(&folder.join("web.nxsh"));
        failure(&p);
        assert!(!p.import_marker().exists());
        assert!(!p.default_sessions_dir().exists());
        let left: Vec<_> = names(&p.data_root()).into_iter().filter(|n| n.starts_with("Sessions")).collect();
        assert!(left.is_empty(), "{left:?}");
        drop(held);
        imports(&p);
        assert_eq!(names(&p.default_sessions_dir()), TREE);
        assert!(p.import_marker().exists());
    }

    #[test]
    fn an_existing_rust_settings_file_keeps_its_sessions_folder() {
        let (_dir, p) = temp_paths();
        seed_dart(&p);
        put(&p.settings_file(), "sessions_folder: 'E:\\Mine'\n");
        p.import_from_dart_if_first_run();
        assert_eq!(fs::read_to_string(p.settings_file()).unwrap(), "sessions_folder: 'E:\\Mine'\n");
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_dart_settings_fail_the_import_even_with_rust_settings_there() {
        let (dir, p) = temp_paths();
        let shared = dir.path().join("Shared");
        put(&shared.join("web.nxsh"), "web");
        let settings = p.dart_data_root().join("config").join("settings.yaml");
        put(&settings, &format!("sessions_folder: '{}'\n", shared.display()));
        // The user changed a setting while an earlier import had failed.
        put(&p.settings_file(), "a: 1\n");
        let held = hold(&settings);
        let reason = failure(&p);
        assert!(reason.contains("settings.yaml cannot be read"), "{reason}");
        assert!(!p.import_marker().exists());
        drop(held);
        imports(&p);
        assert_eq!(names(&p.default_sessions_dir()), ["web.nxsh"]);
    }

    #[test]
    fn a_sessions_folder_on_the_next_line_does_not_break_the_copied_settings() {
        let (dir, p) = temp_paths();
        let shared = dir.path().join("Shared");
        put(&shared.join("web.nxsh"), "web");
        let settings = p.dart_data_root().join("config").join("settings.yaml");
        put(&settings, &format!("sessions_folder:\n  '{}'\n", shared.display()));
        imports(&p);
        let copy = fs::read_to_string(p.settings_file()).unwrap();
        let parsed = crate::settings::parse_settings(&copy).expect(&copy);
        assert_eq!(parsed.sessions_folder, "", "{copy}");
        assert_eq!(names(&p.default_sessions_dir()), ["web.nxsh"]);
    }
}
