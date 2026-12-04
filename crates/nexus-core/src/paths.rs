//! Where the app keeps its files, and the one-time import from the Dart app.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct AppPaths {
    home: PathBuf,
    documents: PathBuf,
}

/// Written last by the first-run import; the import is complete once it exists.
pub const IMPORT_MARKER: &str = ".import-complete";

const STAGING_PREFIX: &str = ".nexus_fx-rs.importing-";

const DART_FILES: [&[&str]; 4] =
    [&["sessions.json"], &["known_hosts.json"], &["snippets.json"], &["config", "settings.yaml"]];

#[derive(Clone, Debug)]
pub enum FirstRunImport {
    AlreadyInitialised,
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
        AppPaths { home, documents }
    }

    pub fn with_roots(home: &Path, documents: &Path) -> AppPaths {
        AppPaths { home: home.to_path_buf(), documents: documents.to_path_buf() }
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

    pub fn sessions_file(&self) -> PathBuf {
        self.data_root().join("sessions.json")
    }

    pub fn known_hosts_file(&self) -> PathBuf {
        self.data_root().join("known_hosts.json")
    }

    pub fn snippets_file(&self) -> PathBuf {
        self.data_root().join("snippets.json")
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
    /// root, copies the Dart app's data files (read-only on the Dart side)
    /// into a temporary sibling folder, writes the marker there and renames
    /// it to the data root only after every copy succeeded. With a data root
    /// but no marker (something wrote there first, or an older version
    /// imported), copies only the files whose destination does not exist yet
    /// and then writes the marker. An existing file is never overwritten. On
    /// failure no marker exists, so the import can be retried.
    pub fn import_from_dart_if_first_run(&self) -> FirstRunImport {
        match self.import_inner() {
            Ok(outcome) => outcome,
            Err(e) => FirstRunImport::Failed(e.to_string()),
        }
    }

    fn import_inner(&self) -> std::io::Result<FirstRunImport> {
        let root = self.data_root();
        if self.import_marker().exists() {
            return Ok(FirstRunImport::AlreadyInitialised);
        }
        self.remove_stale_staging();
        let dart = self.dart_data_root();
        if root.exists() {
            let outcome = if dart.is_dir() {
                self.copy_missing(&dart, &root, &root)?
            } else {
                FirstRunImport::NothingToCopy
            };
            crate::fsio::write_atomic(&self.import_marker(), b"")?;
            return Ok(outcome);
        }
        if !dart.is_dir() {
            crate::fsio::write_atomic(&self.import_marker(), b"")?;
            return Ok(FirstRunImport::NothingToCopy);
        }

        let staging = self.home.join(format!("{STAGING_PREFIX}{}", std::process::id()));
        let result = self.copy_into(&dart, &staging, &root);
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }

    /// Removes `.nexus_fx-rs.importing-*` folders left by killed runs (any pid).
    fn remove_stale_staging(&self) {
        let Ok(entries) = fs::read_dir(&self.home) else { return };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(STAGING_PREFIX) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Copies each Dart file whose destination under `dest` does not exist
    /// yet; returns the copied paths as they will be named under `root`.
    fn copy_missing(&self, dart: &Path, dest: &Path, root: &Path) -> std::io::Result<FirstRunImport> {
        let mut copied = Vec::new();
        for parts in DART_FILES {
            let from: PathBuf = parts.iter().fold(dart.to_path_buf(), |p, part| p.join(part));
            let to: PathBuf = parts.iter().fold(dest.to_path_buf(), |p, part| p.join(part));
            // A destination that exists is never overwritten. A source that
            // exists but is not a readable file is an error, not skipped.
            if !from.exists() || to.exists() {
                continue;
            }
            crate::fsio::write_atomic(&to, &fs::read(&from)?)?;
            copied.push(parts.iter().fold(root.to_path_buf(), |p, part| p.join(part)));
        }
        Ok(if copied.is_empty() { FirstRunImport::NothingToCopy } else { FirstRunImport::CopiedFromDart(copied) })
    }

    fn copy_into(&self, dart: &Path, staging: &Path, root: &Path) -> std::io::Result<FirstRunImport> {
        fs::create_dir_all(staging)?;
        let outcome = self.copy_missing(dart, staging, root)?;
        crate::fsio::write_atomic(&staging.join(IMPORT_MARKER), b"")?;
        fs::rename(staging, root)?;
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_the_spec_layout() {
        let p = AppPaths::with_roots(Path::new(r"C:\Users\u"), Path::new(r"D:\Docs"));
        assert_eq!(p.data_root(), PathBuf::from(r"C:\Users\u\.nexus_fx-rs"));
        assert_eq!(p.dart_data_root(), PathBuf::from(r"C:\Users\u\.nexus_fx"));
        assert_eq!(p.settings_file(), PathBuf::from(r"C:\Users\u\.nexus_fx-rs\config\settings.yaml"));
        assert_eq!(p.sessions_file(), PathBuf::from(r"C:\Users\u\.nexus_fx-rs\sessions.json"));
        assert_eq!(p.default_logs_dir(), PathBuf::from(r"D:\Docs\NexusFX\logs"));
        assert_eq!(p.default_runbook_dir(), PathBuf::from(r"D:\Docs\NexusFX\nxnb"));
        assert_eq!(p.app_log_file(), PathBuf::from(r"D:\Docs\NexusFX\logs\app-rs.log"));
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
        assert_eq!(p.default_logs_dir(), PathBuf::from(r"E:\TestDocs\NexusFX\logs"));
        // Empty means unset: the real documents folder is used.
        let p = AppPaths::from_vars(vars(Some("")));
        assert_ne!(p.default_logs_dir(), PathBuf::from(r"NexusFX\logs"));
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
        let dests = [p.sessions_file(), p.known_hosts_file(), p.snippets_file(), p.settings_file()];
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
        assert_eq!(fs::read(p.sessions_file()).unwrap(), b"[1]");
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
        assert_eq!(fs::read_to_string(paths.sessions_file()).unwrap(), "{\"version\":1}");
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
        assert_eq!(fs::read_to_string(paths.sessions_file()).unwrap(), "[1]");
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
        assert_eq!(fs::read(p.sessions_file()).unwrap(), b"[1]");
    }
}
