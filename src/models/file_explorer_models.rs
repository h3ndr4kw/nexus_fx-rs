use crate::models::session_models::SessionProfile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplorerNodeTarget {
    pub is_local: bool,
    pub session_id: Option<String>,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub jump_host: Option<String>,
    pub jump_port: u16,
}

impl ExplorerNodeTarget {
    pub fn local() -> Self {
        Self {
            is_local: true,
            session_id: None,
            label: "Local Filesystem".to_string(),
            host: "localhost".to_string(),
            port: 0,
            username: String::new(),
            jump_host: None,
            jump_port: 22,
        }
    }

    pub fn from_session(
        session: &SessionProfile,
        full_path_label: String,
        jump_host: Option<String>,
        jump_port: u16,
    ) -> Self {
        Self {
            is_local: false,
            session_id: Some(session.id.clone()),
            label: full_path_label,
            host: session.host.clone(),
            port: session.port,
            username: session.username.clone(),
            jump_host,
            jump_port,
        }
    }

    pub fn display_label(&self) -> String {
        if self.is_local {
            "Local Filesystem".to_string()
        } else {
            format!("{} ({}:{})", self.label, self.host, self.port)
        }
    }
}
