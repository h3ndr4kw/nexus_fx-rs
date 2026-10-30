use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use thiserror::Error;
use uuid::Uuid;

use crate::models::session_models::{
    JumpHostMode, SessionFolder, SessionProfile, SessionProtocol, SessionsFilePayload,
};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("Circular Jump Host reference detected: {0}")]
pub struct CircularJumpHostError(pub String);

#[derive(Debug, Error)]
pub enum SessionManagerError {
    #[error("Session validation failed: {0}")]
    Validation(String),
    #[error(transparent)]
    CircularJumpHost(#[from] CircularJumpHostError),
    #[error("Clipboard is empty")]
    ClipboardEmpty,
    #[error("Cannot move a folder into itself or its own descendant")]
    InvalidFolderMove,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSshRoute {
    pub target_session: SessionProfile,
    pub jump_host: Option<String>,
    pub jump_port: u16,
    pub jump_fallback_host: Option<String>,
    pub jump_username: Option<String>,
    pub jump_password: Option<String>,
}

impl ResolvedSshRoute {
    pub fn has_jump_host(&self) -> bool {
        self.jump_host
            .as_ref()
            .is_some_and(|h| !h.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardItem {
    Session { id: String, is_cut: bool },
    Folder { id: String, is_cut: bool },
}

#[derive(Debug, Clone)]
pub struct SessionManager {
    folders: Vec<SessionFolder>,
    sessions: Vec<SessionProfile>,
    file_path: Option<PathBuf>,
    clipboard: Option<ClipboardItem>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new_in_memory()
    }
}

impl SessionManager {
    pub fn new_in_memory() -> Self {
        Self {
            folders: Vec::new(),
            sessions: Vec::new(),
            file_path: None,
            clipboard: None,
        }
    }

    pub fn default_file_path() -> PathBuf {
        if let Some(config_dir) = dirs::config_dir() {
            config_dir.join("nexus_fx").join("sessions.json")
        } else {
            PathBuf::from("sessions.json")
        }
    }

    pub fn load_or_seed(custom_path: Option<PathBuf>) -> Self {
        let path = custom_path.unwrap_or_else(Self::default_file_path);
        let mut mgr = Self {
            folders: Vec::new(),
            sessions: Vec::new(),
            file_path: Some(path.clone()),
            clipboard: None,
        };

        if path.exists() {
            if let Ok(content) = fs::read_to_string(&path)
                && let Ok(payload) = serde_json::from_str::<SessionsFilePayload>(&content)
            {
                mgr.folders = payload.folders;
                mgr.sessions = payload.sessions;
            }
        } else {
            mgr.sessions.push(SessionProfile::default_local());
            let _ = mgr.save();
        }

        if mgr.sessions.is_empty() {
            mgr.sessions.push(SessionProfile::default_local());
        }

        mgr
    }

    pub fn save(&self) -> Result<(), SessionManagerError> {
        let Some(path) = &self.file_path else {
            return Ok(());
        };
        self.export_to_file(path)
    }

    pub fn export_to_file(&self, path: &Path) -> Result<(), SessionManagerError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let payload = SessionsFilePayload {
            folders: self.folders.clone(),
            sessions: self.sessions.clone(),
        };
        let json = serde_json::to_string_pretty(&payload)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn import_from_file(&mut self, path: &Path) -> Result<(), SessionManagerError> {
        let content = fs::read_to_string(path)?;
        let payload: SessionsFilePayload = serde_json::from_str(&content)?;
        self.folders = payload.folders;
        self.sessions = payload.sessions;
        if self.sessions.is_empty() {
            self.sessions.push(SessionProfile::default_local());
        }
        let _ = self.save();
        Ok(())
    }

    pub fn folders(&self) -> &[SessionFolder] {
        &self.folders
    }

    pub fn sessions(&self) -> &[SessionProfile] {
        &self.sessions
    }

    pub fn get_folder(&self, id: &str) -> Option<&SessionFolder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn get_session(&self, id: &str) -> Option<&SessionProfile> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn has_clipboard_item(&self) -> bool {
        self.clipboard.is_some()
    }

    pub fn is_clipboard_cut(&self) -> bool {
        match &self.clipboard {
            Some(ClipboardItem::Session { is_cut, .. })
            | Some(ClipboardItem::Folder { is_cut, .. }) => *is_cut,
            None => false,
        }
    }

    pub fn get_child_folders(&self, parent_id: Option<&str>) -> Vec<SessionFolder> {
        let mut list: Vec<SessionFolder> = self
            .folders
            .iter()
            .filter(|f| f.parent_id.as_deref() == parent_id)
            .cloned()
            .collect();
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        list
    }

    pub fn get_child_sessions(&self, parent_id: Option<&str>) -> Vec<SessionProfile> {
        let mut list: Vec<SessionProfile> = self
            .sessions
            .iter()
            .filter(|s| s.parent_id.as_deref() == parent_id)
            .cloned()
            .collect();
        list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        list
    }

    pub fn get_breadcrumb_path(&self, folder_id: Option<&str>) -> Vec<SessionFolder> {
        let mut path = Vec::new();
        let mut current = folder_id.map(str::to_string);
        let mut visited = HashSet::new();

        while let Some(cid) = current {
            if !visited.insert(cid.clone()) {
                break;
            }
            if let Some(folder) = self.folders.iter().find(|f| f.id == cid) {
                path.insert(0, folder.clone());
                current = folder.parent_id.clone();
            } else {
                break;
            }
        }
        path
    }

    pub fn get_full_path_label(&self, session: &SessionProfile) -> String {
        let crumbs = self.get_breadcrumb_path(session.parent_id.as_deref());
        if crumbs.is_empty() {
            session.name.clone()
        } else {
            let prefix: Vec<&str> = crumbs.iter().map(|c| c.name.as_str()).collect();
            format!("{} / {}", prefix.join(" / "), session.name)
        }
    }

    pub fn create_folder(
        &mut self,
        name: impl Into<String>,
        parent_id: Option<String>,
        description: impl Into<String>,
    ) -> SessionFolder {
        let folder = SessionFolder::new(name, parent_id, description);
        self.folders.push(folder.clone());
        let _ = self.save();
        folder
    }

    pub fn update_folder(&mut self, updated: SessionFolder) {
        if let Some(existing) = self.folders.iter_mut().find(|f| f.id == updated.id) {
            *existing = updated;
            let _ = self.save();
        }
    }

    pub fn create_session(&mut self, mut session: SessionProfile) -> SessionProfile {
        session.modified_at = Utc::now();
        self.sessions.push(session.clone());
        let _ = self.save();
        session
    }

    pub fn update_session(&mut self, mut updated: SessionProfile) -> Result<(), SessionManagerError> {
        self.validate_session(&updated)?;
        updated.modified_at = Utc::now();
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == updated.id) {
            *existing = updated;
            let _ = self.save();
        }
        Ok(())
    }

    pub fn find_dependent_sessions(&self, session_id: &str) -> Vec<SessionProfile> {
        self.sessions
            .iter()
            .filter(|s| {
                s.jump_host_mode == JumpHostMode::ExistingSession
                    && s.jump_session_id.as_deref() == Some(session_id)
            })
            .cloned()
            .collect()
    }

    pub fn delete_session(&mut self, session_id: &str) {
        self.sessions.retain(|s| s.id != session_id);
        for s in &mut self.sessions {
            if s.jump_host_mode == JumpHostMode::ExistingSession
                && s.jump_session_id.as_deref() == Some(session_id)
            {
                s.jump_host_mode = JumpHostMode::Direct;
                s.jump_session_id = None;
                s.modified_at = Utc::now();
            }
        }
        if matches!(&self.clipboard, Some(ClipboardItem::Session { id, .. }) if id == session_id) {
            self.clipboard = None;
        }
        let _ = self.save();
    }

    pub fn delete_folder(&mut self, folder_id: &str) {
        let mut to_remove_folders = HashSet::new();
        self.collect_descendant_folder_ids(folder_id, &mut to_remove_folders);

        let removed_session_ids: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| {
                s.parent_id
                    .as_ref()
                    .is_some_and(|pid| to_remove_folders.contains(pid))
            })
            .map(|s| s.id.clone())
            .collect();

        self.folders.retain(|f| !to_remove_folders.contains(&f.id));
        for sid in removed_session_ids {
            self.delete_session(&sid);
        }
        let _ = self.save();
    }

    fn collect_descendant_folder_ids(&self, folder_id: &str, out: &mut HashSet<String>) {
        if !out.insert(folder_id.to_string()) {
            return;
        }
        for child in self
            .folders
            .iter()
            .filter(|f| f.parent_id.as_deref() == Some(folder_id))
        {
            self.collect_descendant_folder_ids(&child.id, out);
        }
    }

    pub fn cut_session(&mut self, session_id: &str) {
        self.clipboard = Some(ClipboardItem::Session {
            id: session_id.to_string(),
            is_cut: true,
        });
    }

    pub fn copy_session(&mut self, session_id: &str) {
        self.clipboard = Some(ClipboardItem::Session {
            id: session_id.to_string(),
            is_cut: false,
        });
    }

    pub fn cut_folder(&mut self, folder_id: &str) {
        self.clipboard = Some(ClipboardItem::Folder {
            id: folder_id.to_string(),
            is_cut: true,
        });
    }

    pub fn copy_folder(&mut self, folder_id: &str) {
        self.clipboard = Some(ClipboardItem::Folder {
            id: folder_id.to_string(),
            is_cut: false,
        });
    }

    pub fn duplicate_session(&mut self, session_id: &str) -> Result<SessionProfile, SessionManagerError> {
        let Some(orig) = self.get_session(session_id).cloned() else {
            return Err(SessionManagerError::Validation("Session not found".into()));
        };
        let target_folder = orig.parent_id.clone();
        let new_name = self.generate_unique_session_name(&orig.name, target_folder.as_deref());
        let mut cloned = orig;
        cloned.id = format!("sess_{}", Uuid::new_v4().simple());
        cloned.name = new_name;
        cloned.modified_at = Utc::now();
        Ok(self.create_session(cloned))
    }

    pub fn paste(&mut self, target_folder_id: Option<String>) -> Result<(), SessionManagerError> {
        let Some(clip) = self.clipboard.clone() else {
            return Err(SessionManagerError::ClipboardEmpty);
        };

        match clip {
            ClipboardItem::Session { id, is_cut } => {
                let Some(orig) = self.get_session(&id).cloned() else {
                    self.clipboard = None;
                    return Err(SessionManagerError::ClipboardEmpty);
                };
                if is_cut {
                    if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
                        s.parent_id = target_folder_id;
                        s.modified_at = Utc::now();
                    }
                    self.clipboard = None;
                } else {
                    let new_name =
                        self.generate_unique_session_name(&orig.name, target_folder_id.as_deref());
                    let mut cloned = orig;
                    cloned.id = format!("sess_{}", Uuid::new_v4().simple());
                    cloned.parent_id = target_folder_id;
                    cloned.name = new_name;
                    cloned.modified_at = Utc::now();
                    self.sessions.push(cloned);
                }
            }
            ClipboardItem::Folder { id, is_cut } => {
                let Some(orig) = self.get_folder(&id).cloned() else {
                    self.clipboard = None;
                    return Err(SessionManagerError::ClipboardEmpty);
                };
                let mut descendants = HashSet::new();
                self.collect_descendant_folder_ids(&id, &mut descendants);
                if target_folder_id
                    .as_ref()
                    .is_some_and(|tid| descendants.contains(tid))
                {
                    return Err(SessionManagerError::InvalidFolderMove);
                }

                if is_cut {
                    if let Some(f) = self.folders.iter_mut().find(|f| f.id == id) {
                        f.parent_id = target_folder_id;
                        f.modified_at = Utc::now();
                    }
                    self.clipboard = None;
                } else {
                    self.deep_clone_folder(&orig, target_folder_id);
                }
            }
        }

        let _ = self.save();
        Ok(())
    }

    fn deep_clone_folder(&mut self, folder: &SessionFolder, new_parent_id: Option<String>) {
        let new_name = self.generate_unique_folder_name(&folder.name, new_parent_id.as_deref());
        let new_folder = self.create_folder(new_name, new_parent_id, folder.description.clone());

        let child_sessions = self.get_child_sessions(Some(&folder.id));
        for mut s in child_sessions {
            s.id = format!("sess_{}", Uuid::new_v4().simple());
            s.parent_id = Some(new_folder.id.clone());
            s.modified_at = Utc::now();
            self.sessions.push(s);
        }

        let child_folders = self.get_child_folders(Some(&folder.id));
        for cf in child_folders {
            self.deep_clone_folder(&cf, Some(new_folder.id.clone()));
        }
    }

    fn generate_unique_session_name(&self, base_name: &str, parent_id: Option<&str>) -> String {
        let existing: HashSet<String> = self
            .sessions
            .iter()
            .filter(|s| s.parent_id.as_deref() == parent_id)
            .map(|s| s.name.to_lowercase())
            .collect();

        if !existing.contains(&base_name.to_lowercase()) {
            return base_name.to_string();
        }

        let copy_candidate = format!("{} - Copy", base_name);
        if !existing.contains(&copy_candidate.to_lowercase()) {
            return copy_candidate;
        }

        let mut counter = 2;
        loop {
            let numbered = format!("{} ({})", base_name, counter);
            if !existing.contains(&numbered.to_lowercase()) {
                return numbered;
            }
            counter += 1;
        }
    }

    fn generate_unique_folder_name(&self, base_name: &str, parent_id: Option<&str>) -> String {
        let existing: HashSet<String> = self
            .folders
            .iter()
            .filter(|f| f.parent_id.as_deref() == parent_id)
            .map(|f| f.name.to_lowercase())
            .collect();

        if !existing.contains(&base_name.to_lowercase()) {
            return base_name.to_string();
        }

        let copy_candidate = format!("{} - Copy", base_name);
        if !existing.contains(&copy_candidate.to_lowercase()) {
            return copy_candidate;
        }

        let mut counter = 2;
        loop {
            let numbered = format!("{} ({})", base_name, counter);
            if !existing.contains(&numbered.to_lowercase()) {
                return numbered;
            }
            counter += 1;
        }
    }

    pub fn validate_session(&self, session: &SessionProfile) -> Result<(), SessionManagerError> {
        if session.name.trim().is_empty() {
            return Err(SessionManagerError::Validation(
                "Session Name cannot be empty".into(),
            ));
        }
        if session.protocol == SessionProtocol::Ssh {
            if session.host.trim().is_empty() {
                return Err(SessionManagerError::Validation(
                    "Host is required for SSH sessions".into(),
                ));
            }
            if session.port == 0 {
                return Err(SessionManagerError::Validation(
                    "Port must be between 1 and 65535".into(),
                ));
            }
        }
        self.resolve_ssh_route(session)?;
        Ok(())
    }

    pub fn resolve_ssh_route(
        &self,
        session: &SessionProfile,
    ) -> Result<ResolvedSshRoute, CircularJumpHostError> {
        match session.jump_host_mode {
            JumpHostMode::Direct => Ok(ResolvedSshRoute {
                target_session: session.clone(),
                jump_host: None,
                jump_port: 22,
                jump_fallback_host: None,
                jump_username: None,
                jump_password: None,
            }),
            JumpHostMode::CustomJumpHost => Ok(ResolvedSshRoute {
                target_session: session.clone(),
                jump_host: session.custom_jump_host.clone(),
                jump_port: session.custom_jump_port,
                jump_fallback_host: session.custom_jump_fallback_host.clone(),
                jump_username: session.custom_jump_username.clone(),
                jump_password: session.custom_jump_password.clone(),
            }),
            JumpHostMode::ExistingSession => {
                let mut visited = HashSet::new();
                visited.insert(session.id.clone());

                let mut current_jump_id = session.jump_session_id.clone();
                let mut immediate_jump: Option<&SessionProfile> = None;

                while let Some(jid) = current_jump_id {
                    if !visited.insert(jid.clone()) {
                        return Err(CircularJumpHostError(format!(
                            "Cycle detected involving session '{}'",
                            jid
                        )));
                    }
                    if let Some(j_sess) = self.get_session(&jid) {
                        if immediate_jump.is_none() {
                            immediate_jump = Some(j_sess);
                        }
                        if j_sess.jump_host_mode == JumpHostMode::ExistingSession {
                            current_jump_id = j_sess.jump_session_id.clone();
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }

                if let Some(jump) = immediate_jump {
                    Ok(ResolvedSshRoute {
                        target_session: session.clone(),
                        jump_host: Some(jump.host.clone()),
                        jump_port: jump.port,
                        jump_fallback_host: jump.fallback_host.clone(),
                        jump_username: Some(jump.username.clone()),
                        jump_password: Some(jump.password.clone()),
                    })
                } else {
                    Ok(ResolvedSshRoute {
                        target_session: session.clone(),
                        jump_host: None,
                        jump_port: 22,
                        jump_fallback_host: None,
                        jump_username: None,
                        jump_password: None,
                    })
                }
            }
        }
    }

    pub fn search(
        &self,
        query: &str,
        current_folder_id: Option<&str>,
    ) -> (Vec<SessionFolder>, Vec<SessionProfile>) {
        let trimmed = query.trim().to_lowercase();
        if trimmed.is_empty() {
            return (
                self.get_child_folders(current_folder_id),
                self.get_child_sessions(current_folder_id),
            );
        }

        let mut matching_folders: Vec<SessionFolder> = self
            .folders
            .iter()
            .filter(|f| {
                f.name.to_lowercase().contains(&trimmed)
                    || f.description.to_lowercase().contains(&trimmed)
            })
            .cloned()
            .collect();
        matching_folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

        let mut matching_sessions: Vec<SessionProfile> = self
            .sessions
            .iter()
            .filter(|s| {
                s.name.to_lowercase().contains(&trimmed)
                    || s.host.to_lowercase().contains(&trimmed)
                    || s.username.to_lowercase().contains(&trimmed)
                    || s.description.to_lowercase().contains(&trimmed)
            })
            .cloned()
            .collect();
        matching_sessions.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

        (matching_folders, matching_sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::session_models::{JumpHostMode, SessionProfile};

    #[test]
    fn resolve_ssh_route_detects_direct_and_multi_hop_cycles() {
        let mut mgr = SessionManager::new_in_memory();
        let mut s_a = SessionProfile::new_ssh("NodeA", "10.0.0.1", 22, "root");
        let mut s_b = SessionProfile::new_ssh("NodeB", "10.0.0.2", 22, "root");
        let mut s_c = SessionProfile::new_ssh("NodeC", "10.0.0.3", 22, "root");
        s_a.jump_host_mode = JumpHostMode::ExistingSession;
        s_a.jump_session_id = Some(s_b.id.clone());
        s_b.jump_host_mode = JumpHostMode::ExistingSession;
        s_b.jump_session_id = Some(s_c.id.clone());
        s_c.jump_host_mode = JumpHostMode::ExistingSession;
        s_c.jump_session_id = Some(s_a.id.clone());
        mgr.create_session(s_a.clone());
        mgr.create_session(s_b);
        mgr.create_session(s_c);

        assert!(matches!(
            mgr.resolve_ssh_route(&s_a),
            Err(CircularJumpHostError(_))
        ));
    }

    #[test]
    fn copy_paste_session_increments_duplicate_names_and_rejects_folder_self_paste() {
        let mut mgr = SessionManager::new_in_memory();
        let f_parent = mgr.create_folder("Parent", None, "");
        let f_child = mgr.create_folder("Child", Some(f_parent.id.clone()), "");
        mgr.cut_folder(&f_parent.id);
        assert!(mgr.paste(Some(f_child.id.clone())).is_err());

        let sess = mgr.create_session(SessionProfile::new_ssh("DOCKER", "10.1.1.1", 22, "ubuntu"));
        mgr.copy_session(&sess.id);
        mgr.paste(None).unwrap();
        mgr.paste(None).unwrap();
        let names: Vec<String> = mgr
            .get_child_sessions(None)
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert!(names.contains(&"DOCKER - Copy".to_string()));
        assert!(names.contains(&"DOCKER (2)".to_string()));
    }

    #[test]
    fn deleting_jump_host_session_resets_dependent_sessions_to_direct() {
        let mut mgr = SessionManager::new_in_memory();
        let jump = mgr.create_session(SessionProfile::new_ssh("JUMP", "10.0.0.1", 22, "root"));
        let mut target = SessionProfile::new_ssh("TARGET", "192.168.1.10", 22, "admin");
        target.jump_host_mode = JumpHostMode::ExistingSession;
        target.jump_session_id = Some(jump.id.clone());
        let target = mgr.create_session(target);
        assert_eq!(mgr.find_dependent_sessions(&jump.id).len(), 1);
        mgr.delete_session(&jump.id);
        let updated = mgr.get_session(&target.id).unwrap();
        assert_eq!(updated.jump_host_mode, JumpHostMode::Direct);
        assert_eq!(updated.jump_session_id, None);
    }
}
