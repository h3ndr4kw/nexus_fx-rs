//! Application settings in the Dart `settings.yaml` format.

mod model;
mod yaml;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

pub use model::{
    AppTheme, DEFAULT_INTERFACE_FONT, DEFAULT_TAB_WIDTH, PLACES_WIDTH_DEFAULT, PLACES_WIDTH_MAX, PLACES_WIDTH_MIN, STATUS_BAR_FONT_SIZE_DEFAULT, STATUS_BAR_FONT_SIZE_MAX,
    STATUS_BAR_FONT_SIZE_MIN, TAB_WIDTH_CHOICES, Settings, TabStyle, TerminalFontFamily, TerminalThemeMode,
    clean_interface_font,
};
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
    /// Held by a writer from reading to committing; see `update_blocking`.
    gate: Arc<Mutex<()>>,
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
        SettingsStore { path, settings, load_error, gate: Arc::default() }
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// Apply `change`, clamp to the Dart ranges and write the whole file
    /// atomically. In-memory settings change only if the write succeeds.
    ///
    /// Every writer (this, and `update_shared` on a blocking thread) holds
    /// the store's write gate from reading to committing, so writes never
    /// interleave and never share the temp file. Lock order: gate, then the
    /// store mutex, and the store mutex only briefly (to read and to commit,
    /// never across the write). Nothing waits for the gate while holding the
    /// store mutex, so there is no deadlock; that is also why there is no
    /// `update(&mut self)`, which would be called with the mutex held.
    /// Blocks on file i/o: call it off the runtime (see `update_shared`).
    pub fn update_blocking(
        store: &Arc<Mutex<SettingsStore>>,
        change: impl Fn(&mut Settings),
    ) -> Result<(), SettingsError> {
        let gate = lock(store).gate.clone();
        let _turn = gate.lock().unwrap_or_else(|e| e.into_inner());
        let (path, next, text) = {
            let this = lock(store);
            if this.load_error.is_some() {
                return Err(SettingsError::ReadOnly);
            }
            let mut next = this.settings.clone();
            change(&mut next);
            next.clamp();
            let text = render_settings(&next);
            (this.path.clone(), next, text)
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::fsio::write_atomic(&path, text.as_bytes())?;
        lock(store).settings = next;
        Ok(())
    }

    /// `update_blocking` on a blocking thread, for callers on the runtime.
    /// The job runs to completion even when the returned future is dropped,
    /// so disk and memory never disagree.
    pub async fn update_shared(
        store: &Arc<Mutex<SettingsStore>>,
        change: impl Fn(&mut Settings) + Send + 'static,
    ) -> Result<(), SettingsError> {
        let store = store.clone();
        tokio::task::spawn_blocking(move || SettingsStore::update_blocking(&store, change))
            .await
            .map_err(std::io::Error::other)?
    }
}

fn lock(store: &Mutex<SettingsStore>) -> MutexGuard<'_, SettingsStore> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
        let store = Arc::new(Mutex::new(SettingsStore::load(path.clone())));
        assert!(store.lock().unwrap().load_error().is_some());
        assert!(matches!(
            SettingsStore::update_blocking(&store, |s| s.show_nodes_tab = true),
            Err(SettingsError::ReadOnly)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b":\n  - [");
    }

    #[test]
    fn update_writes_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        let store = Arc::new(Mutex::new(SettingsStore::load(path.clone())));
        SettingsStore::update_blocking(&store, |s| s.left_sidebar_width = 195.4).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("left_sidebar_width: 195\n"));
        assert!(text.starts_with("# Smart-E HE Application Settings\n"));
        assert_eq!(SettingsStore::load(path).get().left_sidebar_width, 195.0);
    }

    #[tokio::test]
    async fn update_shared_writes_and_then_changes_memory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        let store = Arc::new(Mutex::new(SettingsStore::load(path.clone())));
        SettingsStore::update_shared(&store, |s| s.left_sidebar_width = 195.4).await.unwrap();
        assert_eq!(store.lock().unwrap().get().left_sidebar_width, 195.4);
        assert_eq!(SettingsStore::load(path).get().left_sidebar_width, 195.0);
    }

    fn slow_store() -> (tempfile::TempDir, PathBuf, Arc<Mutex<SettingsStore>>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::fsio::SLOW_WRITE_FILE);
        let store = Arc::new(Mutex::new(SettingsStore::load(path.clone())));
        (dir, path, store)
    }

    #[tokio::test]
    async fn concurrent_updates_lose_no_change() {
        let (_d, path, store) = slow_store();
        let first = {
            let store = store.clone();
            tokio::spawn(async move {
                SettingsStore::update_shared(&store, |s| s.left_sidebar_width = 200.0).await
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        let second = SettingsStore::update_shared(&store, |s| s.nexus_terminal_font_size = 20.0);
        let blocking = {
            let store = store.clone();
            tokio::task::spawn_blocking(move || {
                SettingsStore::update_blocking(&store, |s| s.right_sidebar_width = 400.0)
            })
        };
        second.await.unwrap();
        first.await.unwrap().unwrap();
        blocking.await.unwrap().unwrap();
        let m = store.lock().unwrap().get().clone();
        assert_eq!(
            (m.left_sidebar_width, m.nexus_terminal_font_size, m.right_sidebar_width),
            (200.0, 20.0, 400.0)
        );
        let d = SettingsStore::load(path).get().clone();
        assert_eq!(
            (d.left_sidebar_width, d.nexus_terminal_font_size, d.right_sidebar_width),
            (200.0, 20.0, 400.0)
        );
    }

    #[tokio::test]
    async fn a_dropped_update_shared_still_leaves_memory_equal_to_disk() {
        let (_d, path, store) = slow_store();
        let task = {
            let store = store.clone();
            tokio::spawn(async move {
                SettingsStore::update_shared(&store, |s| s.left_sidebar_width = 200.0).await
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        task.abort();
        let _ = task.await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        let in_memory = store.lock().unwrap().get().left_sidebar_width;
        assert_eq!(in_memory, SettingsStore::load(path).get().left_sidebar_width);
        assert_eq!(in_memory, 200.0);
    }

    #[tokio::test]
    async fn update_shared_leaves_memory_alone_when_the_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        let store = Arc::new(Mutex::new(SettingsStore::load(blocker.join("settings.yaml"))));
        // The parent folder is a file by now, so the write cannot succeed.
        std::fs::write(&blocker, "x").unwrap();
        let before = store.lock().unwrap().get().clone();
        let r = SettingsStore::update_shared(&store, |s| s.left_sidebar_width = 195.0).await;
        assert!(matches!(r, Err(SettingsError::Io(_))));
        assert_eq!(store.lock().unwrap().get(), &before);
        assert!(!blocker.join("settings.yaml").exists(), "disk and memory both unchanged");
    }

    #[tokio::test]
    async fn update_shared_refuses_a_store_that_failed_to_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        std::fs::write(&path, ":\n  - [").unwrap();
        let store = Arc::new(Mutex::new(SettingsStore::load(path.clone())));
        let r = SettingsStore::update_shared(&store, |s| s.show_nodes_tab = true).await;
        assert!(matches!(r, Err(SettingsError::ReadOnly)));
        assert_eq!(std::fs::read(&path).unwrap(), b":\n  - [");
    }

    #[test]
    fn update_clamps_to_the_loader_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.yaml");
        let store = Arc::new(Mutex::new(SettingsStore::load(path)));
        SettingsStore::update_blocking(&store, |s| {
            s.nexus_terminal_font_size = 99.0;
            s.left_sidebar_width = 1.0;
        })
        .unwrap();
        assert_eq!(store.lock().unwrap().get().nexus_terminal_font_size, 36.0);
        assert_eq!(store.lock().unwrap().get().left_sidebar_width, 50.0);
    }
}
