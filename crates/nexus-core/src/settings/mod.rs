//! Application settings in the Dart `settings.yaml` format.

mod model;
mod yaml;

use std::path::PathBuf;

pub use model::{AppTheme, Settings, TabStyle, TerminalFontFamily, TerminalThemeMode};
pub use yaml::{parse_settings, render_settings};

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("settings file could not be parsed: {0}")]
    Parse(String),
    #[error("settings file i/o failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("settings file failed to load and is kept untouched")]
    ReadOnly,
}

pub struct SettingsStore {
    path: PathBuf,
    settings: Settings,
    load_error: Option<String>,
}

impl SettingsStore {
    /// Read the file if there is one. Never writes. A file that fails to
    /// read or parse leaves defaults in memory and makes the store read-only.
    pub fn load(path: PathBuf) -> SettingsStore {
        let (settings, load_error) = match std::fs::read_to_string(&path) {
            Ok(text) => match parse_settings(&text) {
                Ok(s) => (s, None),
                Err(e) => (Settings::default(), Some(e.to_string())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), None),
            Err(e) => (Settings::default(), Some(e.to_string())),
        };
        SettingsStore { path, settings, load_error }
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// Apply `change`, clamp to the Dart ranges and write the whole file
    /// atomically. In-memory settings change only if the write succeeds.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> Result<(), SettingsError> {
        if self.load_error.is_some() {
            return Err(SettingsError::ReadOnly);
        }
        let mut next = self.settings.clone();
        change(&mut next);
        next.clamp();
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::fsio::write_atomic(&self.path, render_settings(&next).as_bytes())?;
        self.settings = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_never_writes_and_a_missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        let store = SettingsStore::load(path.clone());
        assert_eq!(store.get(), &Settings::default());
        assert!(store.load_error().is_none());
        assert!(!path.exists());
    }

    #[test]
    fn a_file_that_parses_has_no_load_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        std::fs::write(&path, "show_nodes_tab: true\n").unwrap();
        let store = SettingsStore::load(path.clone());
        assert!(store.load_error().is_none());
        assert!(store.get().show_nodes_tab);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "show_nodes_tab: true\n");
        std::fs::write(&path, "").unwrap();
        let store = SettingsStore::load(path);
        assert!(store.load_error().is_none());
        assert_eq!(store.get(), &Settings::default());
    }

    #[test]
    fn an_unparseable_file_is_reported_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        std::fs::write(&path, ":\n  - [").unwrap();
        let mut store = SettingsStore::load(path.clone());
        assert!(store.load_error().is_some());
        assert!(matches!(
            store.update(|s| s.show_nodes_tab = true),
            Err(SettingsError::ReadOnly)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b":\n  - [");
    }

    #[test]
    fn update_writes_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        let mut store = SettingsStore::load(path.clone());
        store.update(|s| s.left_sidebar_width = 195.4).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("left_sidebar_width: 195\n"));
        assert!(text.starts_with("# Smart-E HE Application Settings\n"));
        assert_eq!(SettingsStore::load(path).get().left_sidebar_width, 195.0);
    }

    #[test]
    fn update_clamps_to_the_loader_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        let mut store = SettingsStore::load(path);
        store
            .update(|s| {
                s.nexus_terminal_font_size = 99.0;
                s.left_sidebar_width = 1.0;
            })
            .unwrap();
        assert_eq!(store.get().nexus_terminal_font_size, 36.0);
        assert_eq!(store.get().left_sidebar_width, 50.0);
    }
}
