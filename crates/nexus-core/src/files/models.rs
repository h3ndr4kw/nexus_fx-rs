use std::collections::HashSet;

use chrono::{DateTime, Datelike, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::sessions::model::{SessionProfile, SessionProtocol};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ExplorerTargetType {
    #[default]
    Local,
    SessionSsh,
    CustomSsh,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerNodeTarget {
    pub is_local: bool,
    pub target_type: ExplorerTargetType,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub jump_host: Option<String>,
    pub jump_port: u16,
    pub jump_username: Option<String>,
    pub jump_password: Option<String>,
    pub session_id: Option<String>,
}

impl std::fmt::Debug for ExplorerNodeTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExplorerNodeTarget")
            .field("is_local", &self.is_local)
            .field("target_type", &self.target_type)
            .field("label", &self.label)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &crate::redact::Secret(&self.password))
            .field("jump_host", &self.jump_host)
            .field("jump_port", &self.jump_port)
            .field("jump_username", &self.jump_username)
            .field("jump_password", &crate::redact::SecretOpt(&self.jump_password))
            .field("session_id", &self.session_id)
            .finish()
    }
}

impl ExplorerNodeTarget {
    pub fn local() -> Self {
        Self {
            is_local: true,
            target_type: ExplorerTargetType::Local,
            label: "Local Filesystem".to_string(),
            host: "localhost".to_string(),
            port: 0,
            username: String::new(),
            password: String::new(),
            jump_host: None,
            jump_port: 22,
            jump_username: None,
            jump_password: None,
            session_id: None,
        }
    }

    pub fn from_session(
        session: &SessionProfile,
        full_path_label: String,
        jump_host: Option<String>,
        jump_port: u16,
    ) -> Self {
        Self::from_session_with_credentials(
            session,
            full_path_label,
            jump_host,
            jump_port,
            None,
            None,
        )
    }

    pub fn from_session_with_credentials(
        session: &SessionProfile,
        full_path_label: String,
        jump_host: Option<String>,
        jump_port: u16,
        jump_username: Option<String>,
        jump_password: Option<String>,
    ) -> Self {
        if session.protocol == SessionProtocol::Local {
            return Self::local();
        }
        Self {
            is_local: false,
            target_type: ExplorerTargetType::SessionSsh,
            label: full_path_label,
            host: session.host.clone(),
            port: session.port,
            username: session.username.clone(),
            password: session.password.clone(),
            jump_host,
            jump_port,
            jump_username,
            jump_password,
            session_id: Some(session.id.clone()),
        }
    }

    pub fn custom_ssh(
        label: impl Into<String>,
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            is_local: false,
            target_type: ExplorerTargetType::CustomSsh,
            label: label.into(),
            host: host.into(),
            port,
            username: username.into(),
            password: password.into(),
            jump_host: None,
            jump_port: 22,
            jump_username: None,
            jump_password: None,
            session_id: None,
        }
    }

    pub fn display_label(&self) -> String {
        if self.is_local {
            "Local Filesystem".to_string()
        } else {
            format!("{} ({}:{})", self.label, self.host, self.port)
        }
    }

    pub fn has_jump_host(&self) -> bool {
        self.jump_host
            .as_ref()
            .is_some_and(|j| !j.trim().is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileExplorerItem {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: String,
    pub modified_date_time: Option<DateTime<Utc>>,
    pub is_selected: bool,
}

impl FileExplorerItem {
    pub fn new(
        name: impl Into<String>,
        path: impl Into<String>,
        is_dir: bool,
        size: u64,
        modified: impl Into<String>,
        modified_date_time: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            is_dir,
            size,
            modified: modified.into(),
            modified_date_time,
            is_selected: false,
        }
    }

    pub fn parent_dir(parent_path: &str) -> Self {
        Self {
            name: "..".to_string(),
            path: parent_path.to_string(),
            is_dir: true,
            size: 0,
            modified: "- -".to_string(),
            modified_date_time: None,
            is_selected: false,
        }
    }

    pub fn is_parent_dir(&self) -> bool {
        self.is_dir && self.name == ".."
    }

    pub fn format_size(bytes: u64) -> String {
        if bytes < 1024 {
            format!("{} B", bytes)
        } else if bytes < 1024 * 1024 {
            format!("{:.1} KB", bytes as f64 / 1024.0)
        } else if bytes < 1024 * 1024 * 1024 {
            format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        } else {
            format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
        }
    }

    pub fn format_datetime(dt: DateTime<Utc>) -> String {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let m = MONTHS[(dt.month().clamp(1, 12) - 1) as usize];
        format!(
            "{} {:02} {:02}:{:02}",
            m,
            dt.day(),
            dt.hour(),
            dt.minute()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PaneSide {
    #[default]
    Left,
    Right,
}

impl PaneSide {
    pub fn toggle(&self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FileExplorerDensity {
    Compact,
    #[default]
    Standard,
    Large,
}

impl FileExplorerDensity {
    pub fn row_height(&self) -> f32 {
        match self {
            Self::Compact => 22.0,
            Self::Standard => 28.0,
            Self::Large => 34.0,
        }
    }

    pub fn font_size(&self) -> f32 {
        match self {
            Self::Compact => 11.5,
            Self::Standard => 13.0,
            Self::Large => 15.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FileExplorerFontFamily {
    #[default]
    Monospace,
    SansSerif,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FileExplorerIconTheme {
    #[default]
    Smart,
    Classic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SmartIconKind {
    Folder,
    ParentFolder,
    Code,
    Shell,
    Config,
    Git,
    Archive,
    Image,
    Document,
    Log,
    Pcap,
    Binary,
    Cert,
    DefaultFile,
}

impl SmartIconKind {
    pub fn from_filename(name: &str, is_dir: bool) -> Self {
        if is_dir {
            if name == ".." {
                return Self::ParentFolder;
            }
            return Self::Folder;
        }

        let lower = name.to_ascii_lowercase();
        let ext = lower
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or("")
            .trim();

        match ext {
            "rs" | "dart" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "go" | "java" | "kt"
            | "php" | "rb" | "sql" | "html" | "css" => Self::Code,
            "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" => Self::Shell,
            "yaml" | "yml" | "json" | "xml" | "toml" | "ini" | "conf" | "cfg" | "env"
            | "properties" => Self::Config,
            "gitignore" | "gitattributes" | "lock" => Self::Git,
            "zip" | "tar" | "gz" | "tgz" | "7z" | "rar" | "bz2" | "xz" => Self::Archive,
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "ico" | "webp" | "bmp" => Self::Image,
            "txt" | "md" | "markdown" | "doc" | "docx" | "pdf" | "rtf" => Self::Document,
            "log" | "out" | "err" => Self::Log,
            "pcap" | "pcapng" | "cap" => Self::Pcap,
            "exe" | "dll" | "so" | "dylib" | "bin" | "msi" | "apk" => Self::Binary,
            "pem" | "crt" | "cer" | "key" | "pub" | "pfx" | "p12" => Self::Cert,
            _ => Self::DefaultFile,
        }
    }

    pub fn icon_glyph(&self) -> &'static str {
        match self {
            Self::Folder => "📁",
            Self::ParentFolder => "📂",
            Self::Code => "</>",
            Self::Shell => ">_",
            Self::Config => "⚙",
            Self::Git => "🔒",
            Self::Archive => "📦",
            Self::Image => "🖼",
            Self::Document => "📄",
            Self::Log => "📝",
            Self::Pcap => "📶",
            Self::Binary => "⚙",
            Self::Cert => "🔑",
            Self::DefaultFile => "📄",
        }
    }

    pub fn color_rgb(&self, is_selected: bool) -> u32 {
        if is_selected {
            return 0x98C379; // Bright Green when selected
        }
        match self {
            Self::ParentFolder => 0x61AFEF, // Light Blue
            Self::Folder => 0xE5C07B,       // Golden Yellow
            Self::Code => 0x56B6C2,         // Cyan
            Self::Shell => 0x98C379,        // Green
            Self::Config => 0xE5C07B,       // Yellow/Orange
            Self::Git => 0x828997,          // Grey
            Self::Archive => 0xD19A66,      // Orange
            Self::Image => 0xC678DD,        // Purple
            Self::Document => 0x61AFEF,     // Soft Blue
            Self::Log => 0xE06C75,          // Red/Salmon
            Self::Pcap => 0x98C379,         // Green
            Self::Binary => 0x98C379,       // Green
            Self::Cert => 0xE5C07B,         // Golden
            Self::DefaultFile => 0xD8DEE9,  // Off-white
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableColumnKey {
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableColumnFilter {
    pub is_sorted: bool,
    pub sort_ascending: bool,
    pub selected_values: Option<HashSet<String>>,
}

impl TableColumnFilter {
    pub fn matches(&self, value: &str) -> bool {
        match &self.selected_values {
            Some(selected) => selected.contains(value),
            None => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTransferProgress {
    pub title: String,
    pub current_file: String,
    pub completed_items: usize,
    pub total_items: usize,
    pub progress: f32,
    pub current_bytes: u64,
    pub total_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn format_size_handles_boundaries() {
        assert_eq!(FileExplorerItem::format_size(512), "512 B");
        assert_eq!(FileExplorerItem::format_size(1024), "1.0 KB");
        assert_eq!(FileExplorerItem::format_size(1024 * 1024 * 5), "5.0 MB");
        assert_eq!(
            FileExplorerItem::format_size(1024 * 1024 * 1024 * 2),
            "2.0 GB"
        );
    }

    #[test]
    fn format_datetime_formats_correctly() {
        let dt = Utc.with_ymd_and_hms(2026, 10, 30, 15, 5, 0).unwrap();
        assert_eq!(FileExplorerItem::format_datetime(dt), "Oct 30 15:05");
    }

    #[test]
    fn smart_icon_classifies_extensions() {
        assert_eq!(
            SmartIconKind::from_filename("main.rs", false),
            SmartIconKind::Code
        );
        assert_eq!(
            SmartIconKind::from_filename("deploy.sh", false),
            SmartIconKind::Shell
        );
        assert_eq!(
            SmartIconKind::from_filename("settings.yaml", false),
            SmartIconKind::Config
        );
        assert_eq!(
            SmartIconKind::from_filename("traffic.pcap", false),
            SmartIconKind::Pcap
        );
        assert_eq!(
            SmartIconKind::from_filename("docs", true),
            SmartIconKind::Folder
        );
        assert_eq!(
            SmartIconKind::from_filename("..", true),
            SmartIconKind::ParentFolder
        );
    }

    #[test]
    fn table_column_filter_evaluates_matches() {
        let mut filter = TableColumnFilter::default();
        assert!(filter.matches("main.rs"));

        let mut set = HashSet::new();
        set.insert("main.rs".to_string());
        filter.selected_values = Some(set);

        assert!(filter.matches("main.rs"));
        assert!(!filter.matches("lib.rs"));
    }
}
