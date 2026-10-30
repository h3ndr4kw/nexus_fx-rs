use std::path::Path;

use crate::models::session_models::{SessionFolder, SessionProfile};
use crate::services::session_manager::{
    CircularJumpHostError, ResolvedSshRoute, SessionManager, SessionManagerError,
};

#[derive(Debug, Clone)]
pub enum SessionStoreEvent {
    Changed,
}

pub struct SessionStore {
    inner: SessionManager,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self::new_in_memory()
    }
}

impl SessionStore {
    pub fn new(inner: SessionManager) -> Self {
        Self { inner }
    }

    pub fn new_in_memory() -> Self {
        Self {
            inner: SessionManager::new_in_memory(),
        }
    }

    pub fn load_default() -> Self {
        Self {
            inner: SessionManager::load_or_seed(None),
        }
    }

    pub fn manager(&self) -> &SessionManager {
        &self.inner
    }

    pub fn manager_mut(&mut self) -> &mut SessionManager {
        &mut self.inner
    }

    pub fn folders(&self) -> &[SessionFolder] {
        self.inner.folders()
    }

    pub fn sessions(&self) -> &[SessionProfile] {
        self.inner.sessions()
    }

    pub fn get_child_folders(&self, parent_id: Option<&str>) -> Vec<SessionFolder> {
        self.inner.get_child_folders(parent_id)
    }

    pub fn get_child_sessions(&self, parent_id: Option<&str>) -> Vec<SessionProfile> {
        self.inner.get_child_sessions(parent_id)
    }

    pub fn get_breadcrumb_path(&self, folder_id: Option<&str>) -> Vec<SessionFolder> {
        self.inner.get_breadcrumb_path(folder_id)
    }

    pub fn get_full_path_label(&self, session: &SessionProfile) -> String {
        self.inner.get_full_path_label(session)
    }

    pub fn resolve_ssh_route(
        &self,
        session: &SessionProfile,
    ) -> Result<ResolvedSshRoute, CircularJumpHostError> {
        self.inner.resolve_ssh_route(session)
    }

    pub fn create_folder(
        &mut self,
        name: impl Into<String>,
        parent_id: Option<String>,
        description: impl Into<String>,
    ) -> SessionFolder {
        self.inner.create_folder(name, parent_id, description)
    }

    pub fn create_session(&mut self, session: SessionProfile) -> SessionProfile {
        self.inner.create_session(session)
    }

    pub fn update_session(&mut self, session: SessionProfile) -> Result<(), SessionManagerError> {
        self.inner.update_session(session)
    }

    pub fn delete_session(&mut self, session_id: &str) {
        self.inner.delete_session(session_id);
    }

    pub fn delete_folder(&mut self, folder_id: &str) {
        self.inner.delete_folder(folder_id);
    }

    pub fn cut_session(&mut self, session_id: &str) {
        self.inner.cut_session(session_id);
    }

    pub fn copy_session(&mut self, session_id: &str) {
        self.inner.copy_session(session_id);
    }

    pub fn cut_folder(&mut self, folder_id: &str) {
        self.inner.cut_folder(folder_id);
    }

    pub fn copy_folder(&mut self, folder_id: &str) {
        self.inner.copy_folder(folder_id);
    }

    pub fn duplicate_session(
        &mut self,
        session_id: &str,
    ) -> Result<SessionProfile, SessionManagerError> {
        self.inner.duplicate_session(session_id)
    }

    pub fn paste(&mut self, target_folder_id: Option<String>) -> Result<(), SessionManagerError> {
        self.inner.paste(target_folder_id)
    }

    pub fn export_to_file(&self, path: &Path) -> Result<(), SessionManagerError> {
        self.inner.export_to_file(path)
    }

    pub fn import_from_file(&mut self, path: &Path) -> Result<(), SessionManagerError> {
        self.inner.import_from_file(path)
    }
}

#[cfg(feature = "gui")]
impl gpui::EventEmitter<SessionStoreEvent> for SessionStore {}
