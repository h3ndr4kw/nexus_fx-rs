//! Where the app keeps its files, and the one-time import from the Dart app.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct AppPaths {
    home: PathBuf,
    documents: PathBuf,
}

#[derive(Debug)]
pub enum FirstRunImport {
    AlreadyInitialised,
    CopiedFromDart(Vec<PathBuf>),
    NothingToCopy,
    /// The import could not finish; no data root was left behind, so the
    /// next start retries. Holds the reason.
    Failed(String),
}

impl AppPaths {
    pub fn from_env() -> AppPaths {
        let non_empty = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        let home = non_empty("USERPROFILE")
            .or_else(|| non_empty("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let documents = dirs::document_dir().unwrap_or_else(|| home.join("Documents"));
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

    /// Runs only when the data root does not exist yet. Copies the Dart app's
    /// data files (read-only on the Dart side) into a temporary sibling folder
    /// and renames it to the data root only after every copy succeeded. On
    /// any failure the temporary folder is removed and no root exists, so the
    /// next start retries and `AlreadyInitialised` is never a half import.
    pub fn import_from_dart_if_first_run(&self) -> FirstRunImport {
        match self.import_inner() {
            Ok(outcome) => outcome,
            Err(e) => FirstRunImport::Failed(e.to_string()),
        }
    }

    fn import_inner(&self) -> std::io::Result<FirstRunImport> {
        let root = self.data_root();
        if root.exists() {
            return Ok(FirstRunImport::AlreadyInitialised);
        }
        let dart = self.dart_data_root();
        if !dart.is_dir() {
            fs::create_dir_all(&root)?;
            return Ok(FirstRunImport::NothingToCopy);
        }

        let staging = self.home.join(format!(".nexus_fx-rs.importing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&staging);
        let result = self.copy_into(&dart, &staging, &root);
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }

    fn copy_into(&self, dart: &Path, staging: &Path, root: &Path) -> std::io::Result<FirstRunImport> {
        let relative: [&[&str]; 4] =
            [&["sessions.json"], &["known_hosts.json"], &["snippets.json"], &["config", "settings.yaml"]];
        fs::create_dir_all(staging)?;
        let mut copied = Vec::new();
        for parts in relative {
            let from: PathBuf = parts.iter().fold(dart.to_path_buf(), |p, part| p.join(part));
            // A source that exists but is not a readable file is an error,
            // not something to skip.
            if !from.exists() {
                continue;
            }
            let to: PathBuf = parts.iter().fold(staging.to_path_buf(), |p, part| p.join(part));
            crate::fsio::write_atomic(&to, &fs::read(&from)?)?;
            copied.push(parts.iter().fold(root.to_path_buf(), |p, part| p.join(part)));
        }
        fs::rename(staging, root)?;
        if copied.is_empty() {
            Ok(FirstRunImport::NothingToCopy)
        } else {
            Ok(FirstRunImport::CopiedFromDart(copied))
        }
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
