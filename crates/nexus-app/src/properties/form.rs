//! Form model behind the Properties dialog: every editable field as text,
//! bool or choice, plus the validation and save rules of the Dart
//! `_validateAndSave` (`session_properties_dialog.dart`, commit 313ba7f).
//!
//! The Dart source wins over the task brief where they differ: Dart has no
//! "key path required" or "custom jump host required" rule, and its jump
//! session list only excludes the session being edited.

use chrono::Local;
use nexus_core::connection::algorithms::MAC_OPTIONS;
use nexus_core::sessions::manager::SessionManager;
use nexus_core::sessions::model::{
    AuthMethod, DEFAULT_SCROLLBACK_LINES, JumpHostMode, SessionProfile, SessionProtocol, TunnelMode, WebLink, new_session_id,
    normalize_web_url,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Connection,
    Authentication,
    Tunneling,
    Appearance,
    Logging,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Connection,
        Category::Authentication,
        Category::Tunneling,
        Category::Appearance,
        Category::Logging,
    ];

    /// Dart `_buildCategoryTree` titles (lines 408-412).
    pub fn label(self) -> &'static str {
        match self {
            Category::Connection => "Connection",
            Category::Authentication => "Authentication",
            Category::Tunneling => "Tunneling (Jump Host)",
            Category::Appearance => "Appearance",
            Category::Logging => "Logging",
        }
    }

    pub fn indent(self) -> f32 {
        match self {
            Category::Authentication | Category::Tunneling => 16.0,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldError {
    pub category: Category,
    pub field: &'static str,
    pub message: String,
}

fn error(category: Category, field: &'static str, message: &str) -> Vec<FieldError> {
    vec![FieldError { category, field, message: message.into() }]
}

pub fn protocol_label(p: SessionProtocol) -> &'static str {
    match p {
        SessionProtocol::Ssh => "SSH",
        SessionProtocol::Local => "LOCAL (System Shell)",
    }
}

pub fn auth_label(m: AuthMethod) -> &'static str {
    match m {
        AuthMethod::Password => "Password",
        AuthMethod::PrivateKey => "Public Key / PEM File",
    }
}

pub fn jump_mode_label(m: JumpHostMode) -> &'static str {
    match m {
        JumpHostMode::Direct => "Direct Connection (No Jump Host)",
        JumpHostMode::ExistingSession => "Via Existing SSH Session (Jump Host)",
        JumpHostMode::CustomJumpHost => "Via Custom Jump Host (Manual Input)",
    }
}

pub fn tunnel_mode_label(m: TunnelMode) -> &'static str {
    match m {
        TunnelMode::Multiplexed => "Multiplexed (Shared Master Connection)",
        TunnelMode::LegacyInteractive => "Dedicated (New Socket)",
    }
}

pub fn mac_label(mac: &str) -> String {
    if mac == "auto" {
        "Auto (Modern + Legacy Compatible)".into()
    } else {
        mac.into()
    }
}

/// The MAC dropdown items (spec 7.5: no `hmac-md5` or `-96` variants).
pub fn mac_choices() -> Vec<&'static str> {
    MAC_OPTIONS.to_vec()
}

/// One name/URL row of the web links list (Dart `_webLinkRows`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebLinkRow {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertiesForm {
    /// `None` for a session that does not exist yet.
    pub id: Option<String>,
    pub parent_id: Option<String>,

    pub name: String,
    pub protocol: SessionProtocol,
    pub host: String,
    pub port: String,
    pub fallback_host: String,
    pub web_enabled: bool,
    pub web_links: Vec<WebLinkRow>,
    pub ssh_macs: String,
    pub custom_ssh_options: String,
    pub description: String,
    pub auto_reconnect: bool,
    pub reconnect_interval_sec: String,
    pub reconnect_limit_min: String,

    pub username: String,
    pub auth_method: AuthMethod,
    pub password: String,
    pub private_key_path: String,
    pub private_key_passphrase: String,
    pub login_script: String,

    pub jump_host_mode: JumpHostMode,
    pub jump_session_id: Option<String>,
    pub custom_jump_host: String,
    pub custom_jump_port: String,
    pub custom_jump_fallback_host: String,
    pub custom_jump_username: String,
    pub custom_jump_password: String,
    pub tunnel_mode: TunnelMode,

    pub custom_font_size: String,
    pub scrollback_lines: String,
    pub enable_session_logging: bool,

    /// Not editable in the dialog; carried through so a save keeps it.
    custom_theme_name: Option<String>,
}

impl PropertiesForm {
    pub fn from_profile(p: &SessionProfile) -> Self {
        PropertiesForm {
            id: Some(p.id.clone()),
            parent_id: p.parent_id.clone(),
            name: p.name.clone(),
            protocol: p.protocol,
            host: p.host.clone(),
            port: p.port.to_string(),
            fallback_host: p.fallback_host.clone().unwrap_or_default(),
            web_enabled: p.web_enabled,
            web_links: if p.web_links.is_empty() {
                vec![WebLinkRow { name: "Web".into(), url: String::new() }]
            } else {
                p.web_links.iter().map(|l| WebLinkRow { name: l.name.clone(), url: l.url.clone() }).collect()
            },
            ssh_macs: p.ssh_macs.clone(),
            custom_ssh_options: p.custom_ssh_options.clone(),
            description: p.description.clone(),
            auto_reconnect: p.auto_reconnect,
            reconnect_interval_sec: p.reconnect_interval_sec.to_string(),
            reconnect_limit_min: p.reconnect_limit_min.to_string(),
            username: p.username.clone(),
            auth_method: p.auth_method,
            password: p.password.clone(),
            private_key_path: p.private_key_path.clone().unwrap_or_default(),
            private_key_passphrase: p.private_key_passphrase.clone().unwrap_or_default(),
            login_script: p.login_script.clone(),
            jump_host_mode: p.jump_host_mode,
            jump_session_id: p.jump_session_id.clone(),
            custom_jump_host: p.custom_jump_host.clone().unwrap_or_default(),
            custom_jump_port: p.custom_jump_port.to_string(),
            custom_jump_fallback_host: p.custom_jump_fallback_host.clone().unwrap_or_default(),
            custom_jump_username: p.custom_jump_username.clone().unwrap_or_default(),
            custom_jump_password: p.custom_jump_password.clone().unwrap_or_default(),
            tunnel_mode: p.tunnel_mode,
            custom_font_size: p.custom_font_size.map(|f| f.to_string()).unwrap_or_default(),
            scrollback_lines: p.scrollback_lines.to_string(),
            enable_session_logging: p.enable_session_logging,
            custom_theme_name: p.custom_theme_name.clone(),
        }
    }

    /// Dart `initState` with no initial session: name "New Session", port 22,
    /// scrollback 10000, logging on, the given folder as parent.
    pub fn new_session(parent: Option<String>) -> Self {
        let mut p = SessionProfile::new(String::new(), "New Session".into(), Local::now().naive_local());
        p.parent_id = parent;
        let mut form = Self::from_profile(&p);
        form.id = None;
        form
    }

    /// Dart "Add link": the first row is named `Web`, later ones `Link N`.
    pub fn add_web_link(&mut self) {
        let n = self.web_links.len() + 1;
        let name = if n == 1 { "Web".to_owned() } else { format!("Link {n}") };
        self.web_links.push(WebLinkRow { name, url: String::new() });
    }

    /// Dart's remove button on a link row; an index past the end is ignored.
    pub fn remove_web_link(&mut self, index: usize) {
        if index < self.web_links.len() {
            self.web_links.remove(index);
        }
    }

    /// Dart `_buildFolderDropdown`: root first, then every folder by its
    /// breadcrumb path, sorted case-insensitively.
    pub fn folder_choices(m: &SessionManager) -> Vec<(Option<String>, String)> {
        let mut folders: Vec<(Option<String>, String)> = m
            .folders()
            .iter()
            .map(|f| {
                let path: Vec<&str> = m.breadcrumb(Some(&f.id)).iter().map(|c| c.name.as_str()).collect();
                (Some(f.id.clone()), path.join(" / "))
            })
            .collect();
        folders.sort_by_key(|(_, label)| label.to_lowercase());
        let mut items = vec![(None, "/ (Root / All Sessions)".to_string())];
        items.extend(folders);
        items
    }

    /// Dart `_buildTunnelingTab`: SSH sessions other than the one being
    /// edited, as `(id, "name (host:port)")`.
    pub fn jump_session_choices(&self, m: &SessionManager) -> Vec<(String, String)> {
        m.sessions()
            .iter()
            .filter(|s| s.protocol == SessionProtocol::Ssh && self.id.as_deref() != Some(s.id.as_str()))
            .map(|s| (s.id.clone(), format!("{} ({}:{})", s.name, s.host, s.port)))
            .collect()
    }

    /// Dart `_validateAndSave`. The first error's category is the tab to show.
    pub fn validate(&self, m: &SessionManager) -> Result<SessionProfile, Vec<FieldError>> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(error(Category::Connection, "name", "Session name cannot be empty."));
        }
        let ssh = self.protocol == SessionProtocol::Ssh;
        if ssh {
            if self.host.trim().is_empty() {
                return Err(error(Category::Connection, "host", "Host cannot be empty for SSH session."));
            }
            if parse_port(&self.port).is_none() {
                return Err(error(
                    Category::Connection,
                    "port",
                    "Port must be a number between 1 and 65535.",
                ));
            }
        }
        if ssh && self.jump_host_mode == JumpHostMode::ExistingSession {
            let Some(jump) = &self.jump_session_id else {
                return Err(error(Category::Tunneling, "jump_session", "Please select a Jump Host session."));
            };
            if self.id.as_deref() == Some(jump.as_str()) {
                return Err(error(
                    Category::Tunneling,
                    "jump_session",
                    "A session cannot use itself as a Jump Host.",
                ));
            }
        }

        let mut web_links = Vec::new();
        for row in &self.web_links {
            let url = row.url.trim();
            if url.is_empty() {
                continue;
            }
            let link_name = if row.name.trim().is_empty() { "Web" } else { row.name.trim() };
            if self.web_enabled && normalize_web_url(url).is_none() {
                return Err(error(
                    Category::Connection,
                    "web_links",
                    &format!("Web link \"{link_name}\" is not a valid address."),
                ));
            }
            web_links.push(WebLink { name: link_name.to_owned(), url: url.to_owned() });
        }

        let now = Local::now();
        let id = self.id.clone().unwrap_or_else(|| new_session_id(now.timestamp_micros()));
        // After the web links, as in Dart: once sessions are kept as files
        // the name has to be a file name that is free in the folder.
        if let Some(problem) = m.name_problem(name, self.parent_id.as_deref(), false, Some(&id)) {
            return Err(error(Category::Connection, "name", &problem));
        }
        let mut p = SessionProfile::new(id, name.to_owned(), now.naive_local());
        p.parent_id = self.parent_id.clone();
        p.protocol = self.protocol;
        p.host = self.host.trim().to_owned();
        p.port = parse_u16(&self.port).unwrap_or(22);
        p.fallback_host = non_empty(self.fallback_host.trim());
        p.ssh_macs = self.ssh_macs.clone();
        p.custom_ssh_options = self.custom_ssh_options.trim().to_owned();
        p.description = self.description.trim().to_owned();
        p.web_enabled = self.web_enabled;
        p.web_links = web_links;
        p.auto_reconnect = self.auto_reconnect;
        p.reconnect_interval_sec = self.reconnect_interval_sec.trim().parse().unwrap_or(30);
        p.reconnect_limit_min = self.reconnect_limit_min.trim().parse().unwrap_or(0);
        p.username = self.username.trim().to_owned();
        p.auth_method = self.auth_method;
        p.password = self.password.clone();
        p.private_key_path = non_empty(self.private_key_path.trim());
        p.private_key_passphrase = non_empty(&self.private_key_passphrase);
        p.login_script = self.login_script.clone();
        p.jump_host_mode = self.jump_host_mode;
        p.jump_session_id = (self.jump_host_mode == JumpHostMode::ExistingSession)
            .then(|| self.jump_session_id.clone())
            .flatten();
        p.custom_jump_host = non_empty(self.custom_jump_host.trim());
        p.custom_jump_port = parse_u16(&self.custom_jump_port).unwrap_or(22);
        p.custom_jump_fallback_host = non_empty(self.custom_jump_fallback_host.trim());
        p.custom_jump_username = non_empty(self.custom_jump_username.trim());
        p.custom_jump_password = non_empty(&self.custom_jump_password);
        p.tunnel_mode = self.tunnel_mode;
        p.custom_theme_name = self.custom_theme_name.clone();
        p.custom_font_size = self.custom_font_size.trim().parse::<f64>().ok().filter(|f| f.is_finite());
        p.scrollback_lines = self.scrollback_lines.trim().parse().unwrap_or(DEFAULT_SCROLLBACK_LINES);
        p.enable_session_logging = self.enable_session_logging;
        Ok(p)
    }
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_owned())
}

fn parse_u16(text: &str) -> Option<u16> {
    text.trim().parse().ok()
}

/// Dart `int.tryParse` then `1..=65535`.
fn parse_port(text: &str) -> Option<u16> {
    parse_u16(text).filter(|p| *p >= 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    fn now() -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 3, 7).unwrap().and_hms_opt(9, 5, 0).unwrap()
    }

    fn setup() -> (tempfile::TempDir, SessionManager) {
        let dir = tempfile::tempdir().unwrap();
        let m = SessionManager::load(dir.path().join("sessions.json"));
        (dir, m)
    }

    fn ssh(id: &str, name: &str, host: &str) -> SessionProfile {
        let mut p = SessionProfile::new(id.into(), name.into(), now());
        p.host = host.into();
        p
    }

    fn valid_form() -> PropertiesForm {
        let mut f = PropertiesForm::new_session(None);
        f.host = "10.0.0.1".into();
        f
    }

    fn only_error(f: &PropertiesForm, m: &SessionManager) -> FieldError {
        let mut errs = f.validate(m).unwrap_err();
        assert_eq!(errs.len(), 1);
        errs.remove(0)
    }

    #[test]
    fn category_labels_and_indents() {
        let got: Vec<_> = Category::ALL.iter().map(|c| (c.label(), c.indent())).collect();
        assert_eq!(
            got,
            vec![
                ("Connection", 0.0),
                ("Authentication", 16.0),
                ("Tunneling (Jump Host)", 16.0),
                ("Appearance", 0.0),
                ("Logging", 0.0)
            ]
        );
    }

    #[test]
    fn new_session_has_the_dart_defaults() {
        let f = PropertiesForm::new_session(Some("folder_1".into()));
        assert_eq!(f.id, None);
        assert_eq!(f.parent_id.as_deref(), Some("folder_1"));
        assert_eq!(f.name, "New Session");
        assert_eq!(f.port, "22");
        assert_eq!(f.ssh_macs, "auto");
        assert_eq!(f.reconnect_interval_sec, "30");
        assert_eq!(f.reconnect_limit_min, "0");
        assert_eq!(f.custom_jump_port, "22");
        assert_eq!(f.scrollback_lines, "10000");
        assert!(f.enable_session_logging);
        assert!(!f.auto_reconnect && !f.web_enabled);
        assert_eq!(f.custom_font_size, "");
    }

    #[test]
    fn new_session_saves_with_a_fresh_id() {
        let (_d, m) = setup();
        let p = valid_form().validate(&m).unwrap();
        assert!(p.id.starts_with("sess_"));
        assert_eq!(p.name, "New Session");
    }

    fn full_profile() -> SessionProfile {
        let mut p = SessionProfile::new("sess_1".into(), "Edge".into(), now());
        p.parent_id = Some("folder_9".into());
        p.host = "edge.example".into();
        p.port = 2222;
        p.fallback_host = Some("10.0.0.2".into());
        p.ssh_macs = "hmac-sha2-256".into();
        p.custom_ssh_options = "-o MACs=hmac-sha1".into();
        p.description = "the edge".into();
        p.web_enabled = true;
        p.web_links = vec![
            WebLink { name: "Edge".into(), url: "https://edge.example:8443".into() },
            WebLink { name: "Admin".into(), url: "admin.example".into() },
        ];
        p.auto_reconnect = true;
        p.reconnect_interval_sec = 45;
        p.reconnect_limit_min = 10;
        p.username = "root".into();
        p.auth_method = AuthMethod::PrivateKey;
        p.password = " keep spaces ".into();
        p.private_key_path = Some("/keys/id_rsa".into());
        p.private_key_passphrase = Some("pass".into());
        p.login_script = "sudo su -\nexport TERM=xterm".into();
        p.jump_host_mode = JumpHostMode::ExistingSession;
        p.jump_session_id = Some("sess_jump".into());
        p.custom_jump_host = Some("jump.example".into());
        p.custom_jump_port = 2200;
        p.custom_jump_fallback_host = Some("10.9.9.9".into());
        p.custom_jump_username = Some("jumper".into());
        p.custom_jump_password = Some("jp".into());
        p.tunnel_mode = TunnelMode::LegacyInteractive;
        p.custom_theme_name = Some("Dracula".into());
        p.custom_font_size = Some(15.5);
        p.scrollback_lines = 25_000;
        p.enable_session_logging = false;
        p
    }

    #[test]
    fn round_trip_keeps_every_field() {
        let (_d, m) = setup();
        let p = full_profile();
        let mut saved = PropertiesForm::from_profile(&p).validate(&m).unwrap();
        assert_ne!(saved.modified_at, p.modified_at);
        saved.modified_at = p.modified_at;
        assert_eq!(saved, p);
    }

    #[test]
    fn store_only_fields_are_kept() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.auto_reconnect = true;
        f.reconnect_interval_sec = " 12 ".into();
        f.reconnect_limit_min = "7".into();
        f.tunnel_mode = TunnelMode::LegacyInteractive;
        f.custom_font_size = "13.5".into();
        f.login_script = "ls\npwd".into();
        f.web_enabled = true;
        f.web_links[0].url = " device.local:8080 ".into();
        let p = f.validate(&m).unwrap();
        assert!(p.auto_reconnect);
        assert_eq!((p.reconnect_interval_sec, p.reconnect_limit_min), (12, 7));
        assert_eq!(p.tunnel_mode, TunnelMode::LegacyInteractive);
        assert_eq!(p.custom_font_size, Some(13.5));
        assert_eq!(p.login_script, "ls\npwd");
        assert!(p.web_enabled);
        assert_eq!(p.web_links, vec![WebLink { name: "Web".into(), url: "device.local:8080".into() }]);
    }

    #[test]
    fn unparsable_numbers_fall_back_like_dart() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.reconnect_interval_sec = "x".into();
        f.reconnect_limit_min = "".into();
        f.custom_jump_port = "99999".into();
        f.scrollback_lines = "abc".into();
        f.custom_font_size = "big".into();
        let p = f.validate(&m).unwrap();
        assert_eq!((p.reconnect_interval_sec, p.reconnect_limit_min), (30, 0));
        assert_eq!(p.custom_jump_port, 22);
        assert_eq!(p.scrollback_lines, 10_000);
        assert_eq!(p.custom_font_size, None);
    }

    #[test]
    fn text_fields_are_trimmed_and_blank_optionals_become_none() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.name = "  Box  ".into();
        f.host = " h ".into();
        f.fallback_host = "   ".into();
        f.private_key_path = " ".into();
        f.private_key_passphrase = "".into();
        f.custom_jump_username = "  ".into();
        f.custom_jump_password = "".into();
        let p = f.validate(&m).unwrap();
        assert_eq!((p.name.as_str(), p.host.as_str()), ("Box", "h"));
        assert_eq!(p.fallback_host, None);
        assert_eq!(p.private_key_path, None);
        assert_eq!(p.private_key_passphrase, None);
        assert_eq!(p.custom_jump_username, None);
        assert_eq!(p.custom_jump_password, None);
    }

    #[test]
    fn empty_name_is_rejected() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.name = "   ".into();
        let e = only_error(&f, &m);
        assert_eq!(
            (e.category, e.field, e.message.as_str()),
            (Category::Connection, "name", "Session name cannot be empty.")
        );
    }

    #[test]
    fn empty_host_is_rejected_for_ssh_only() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.host = " ".into();
        let e = only_error(&f, &m);
        assert_eq!((e.field, e.message.as_str()), ("host", "Host cannot be empty for SSH session."));
        f.protocol = SessionProtocol::Local;
        assert!(f.validate(&m).is_ok());
    }

    #[test]
    fn port_must_be_1_to_65535() {
        let (_d, m) = setup();
        for bad in ["0", "65536", "-1", "abc", ""] {
            let mut f = valid_form();
            f.port = bad.into();
            let e = only_error(&f, &m);
            assert_eq!(
                (e.category, e.field, e.message.as_str()),
                (Category::Connection, "port", "Port must be a number between 1 and 65535."),
                "port {bad:?}"
            );
        }
        for good in ["1", "65535", " 22 "] {
            let mut f = valid_form();
            f.port = good.into();
            assert!(f.validate(&m).is_ok(), "port {good:?}");
        }
        let mut f = valid_form();
        f.protocol = SessionProtocol::Local;
        f.host.clear();
        f.port = "abc".into();
        assert_eq!(f.validate(&m).unwrap().port, 22);
        f.port = "0".into(); // Dart only falls back when the text is not an int
        assert_eq!(f.validate(&m).unwrap().port, 0);
    }

    #[test]
    fn existing_session_jump_needs_a_selection() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.jump_host_mode = JumpHostMode::ExistingSession;
        let e = only_error(&f, &m);
        assert_eq!(
            (e.category, e.field, e.message.as_str()),
            (Category::Tunneling, "jump_session", "Please select a Jump Host session.")
        );
    }

    #[test]
    fn a_session_cannot_jump_through_itself() {
        let (_d, mut m) = setup();
        m.create_session(ssh("sess_a", "A", "a")).unwrap();
        let mut f = PropertiesForm::from_profile(m.session("sess_a").unwrap());
        f.jump_host_mode = JumpHostMode::ExistingSession;
        f.jump_session_id = Some("sess_a".into());
        let e = only_error(&f, &m);
        assert_eq!(
            (e.category, e.message.as_str()),
            (Category::Tunneling, "A session cannot use itself as a Jump Host.")
        );
    }

    #[test]
    fn jump_session_is_dropped_unless_mode_is_existing_session() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.jump_session_id = Some("sess_x".into());
        assert_eq!(f.validate(&m).unwrap().jump_session_id, None);
        f.jump_host_mode = JumpHostMode::ExistingSession;
        assert_eq!(f.validate(&m).unwrap().jump_session_id.as_deref(), Some("sess_x"));
    }

    #[test]
    fn jump_choices_are_other_ssh_sessions() {
        let (_d, mut m) = setup();
        m.create_session(ssh("sess_a", "A", "a.example")).unwrap();
        let mut b = ssh("sess_b", "B", "b.example");
        b.port = 2200;
        m.create_session(b).unwrap();
        let mut local = SessionProfile::new("sess_l".into(), "L".into(), now());
        local.protocol = SessionProtocol::Local;
        m.create_session(local).unwrap();

        let f = PropertiesForm::from_profile(m.session("sess_a").unwrap());
        assert_eq!(
            f.jump_session_choices(&m),
            vec![("sess_b".to_string(), "B (b.example:2200)".to_string())]
        );
        let new = PropertiesForm::new_session(None);
        let ids: Vec<_> = new.jump_session_choices(&m).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec!["sess_a", "sess_b"]);
    }

    fn row(name: &str, url: &str) -> WebLinkRow {
        WebLinkRow { name: name.into(), url: url.into() }
    }

    #[test]
    fn a_new_form_has_one_empty_row_named_web_and_add_names_later_rows() {
        let mut f = PropertiesForm::new_session(None);
        assert_eq!(f.web_links, vec![row("Web", "")]);
        f.add_web_link();
        f.add_web_link();
        assert_eq!(f.web_links, vec![row("Web", ""), row("Link 2", ""), row("Link 3", "")]);
        f.remove_web_link(1);
        f.remove_web_link(9);
        assert_eq!(f.web_links, vec![row("Web", ""), row("Link 3", "")]);
        f.web_links.clear();
        f.add_web_link();
        assert_eq!(f.web_links, vec![row("Web", "")]);
    }

    #[test]
    fn blank_url_rows_are_dropped_and_blank_names_become_web() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.web_links = vec![row("Skipped", "   "), row("  ", " grafana.example:3000 "), row(" Admin ", "https://a.example")];
        let p = f.validate(&m).unwrap();
        assert_eq!(
            p.web_links,
            vec![
                WebLink { name: "Web".into(), url: "grafana.example:3000".into() },
                WebLink { name: "Admin".into(), url: "https://a.example".into() },
            ]
        );
        f.web_links = vec![row("Web", "")];
        assert!(f.validate(&m).unwrap().web_links.is_empty());
    }

    /// A manager on the sessions folder: names are file names there.
    fn folder_setup() -> (tempfile::TempDir, SessionManager) {
        let dir = tempfile::tempdir().unwrap();
        let m = SessionManager::open_storage(dir.path().join("sessions"), dir.path().join("sessions.json"));
        assert!(m.uses_folder());
        (dir, m)
    }

    /// Review Focus 4.
    #[test]
    fn a_session_name_taken_in_the_folder_is_refused_with_darts_message() {
        let (_d, mut m) = folder_setup();
        let folder = m.create_folder(None, "F", "").unwrap();
        let mut inside = ssh("a", "web01", "10.0.0.1");
        inside.parent_id = Some(folder.id.clone());
        m.create_session(inside).unwrap();
        m.create_session(ssh("b", "db01", "10.0.0.2")).unwrap();

        let mut f = valid_form();
        f.parent_id = Some(folder.id.clone());
        f.name = " WEB01 ".into();
        let e = only_error(&f, &m);
        assert_eq!((e.category, e.message.as_str()), (Category::Connection, "\"WEB01\" already exists in this folder."));
        // The same name in another folder is free.
        f.name = "db01".into();
        assert!(f.validate(&m).is_ok());
        f.parent_id = None;
        assert_eq!(only_error(&f, &m).message, "\"db01\" already exists in this folder.");
        // A name that cannot be a file name is refused too.
        f.name = "a/b".into();
        assert_eq!(only_error(&f, &m).category, Category::Connection);
    }

    #[test]
    fn the_sessions_own_name_is_accepted() {
        let (_d, mut m) = folder_setup();
        m.create_session(ssh("a", "web01", "10.0.0.1")).unwrap();
        let mut f = PropertiesForm::from_profile(m.session("a").unwrap());
        assert!(f.validate(&m).is_ok());
        // Its own name in another case is a rename, not a clash.
        f.name = "WEB01".into();
        assert!(f.validate(&m).is_ok());
    }

    // `_validateAndSave`: the web links are checked before the name.
    #[test]
    fn the_web_link_check_comes_before_the_name_check() {
        let (_d, mut m) = folder_setup();
        m.create_session(ssh("a", "web01", "10.0.0.1")).unwrap();
        let mut f = valid_form();
        f.name = "web01".into();
        f.web_enabled = true;
        f.web_links = vec![row("Panel", "https://")];
        assert_eq!(only_error(&f, &m).message, "Web link \"Panel\" is not a valid address.");
        f.web_links[0].url = "panel.example".into();
        assert_eq!(only_error(&f, &m).message, "\"web01\" already exists in this folder.");
    }

    #[test]
    fn an_invalid_link_is_named_in_the_error() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.web_links = vec![row("Good", "device.local:8080"), row("Panel", "https://"), row("", "has space.com")];
        assert!(f.validate(&m).is_ok(), "disabled: not checked");
        f.web_enabled = true;
        let e = only_error(&f, &m);
        assert_eq!(
            (e.category, e.message.as_str()),
            (Category::Connection, "Web link \"Panel\" is not a valid address.")
        );
        f.web_links[1].url = "http://10.0.0.1/ui".into();
        assert_eq!(only_error(&f, &m).message, "Web link \"Web\" is not a valid address.");
        f.web_links[2].url = "https://[::1]:8443/".into();
        assert!(f.validate(&m).is_ok());
    }

    #[test]
    fn links_beyond_the_first_survive_an_edit_of_the_first() {
        let (_d, m) = setup();
        let mut p = full_profile();
        p.web_links.push(WebLink { name: "Third".into(), url: "third.example".into() });
        let mut f = PropertiesForm::from_profile(&p);
        f.web_links[0].url = "edited.example".into();
        let saved = f.validate(&m).unwrap();
        let got: Vec<(&str, &str)> = saved.web_links.iter().map(|l| (l.name.as_str(), l.url.as_str())).collect();
        assert_eq!(got, [("Edge", "edited.example"), ("Admin", "admin.example"), ("Third", "third.example")]);
    }

    #[test]
    fn first_error_wins_in_dart_order() {
        let (_d, m) = setup();
        let mut f = valid_form();
        f.name.clear();
        f.host.clear();
        assert_eq!(f.validate(&m).unwrap_err()[0].field, "name");
    }

    #[test]
    fn unsupported_macs_are_not_offered() {
        let macs = mac_choices();
        assert_eq!(macs[0], "auto");
        for gone in ["hmac-md5", "hmac-sha2-256-96", "hmac-sha2-512-96"] {
            assert!(!macs.contains(&gone), "{gone}");
        }
        assert_eq!(mac_label("auto"), "Auto (Modern + Legacy Compatible)");
        assert_eq!(mac_label("hmac-sha1"), "hmac-sha1");
    }

    #[test]
    fn folder_choices_are_root_then_sorted_paths() {
        let (_d, mut m) = setup();
        let z = m.create_folder(None, "zeta", "").unwrap();
        let a = m.create_folder(None, "Alpha", "").unwrap();
        let sub = m.create_folder(Some(&a.id), "sub", "").unwrap();
        let labels: Vec<_> = PropertiesForm::folder_choices(&m).into_iter().map(|(_, l)| l).collect();
        assert_eq!(labels, vec!["/ (Root / All Sessions)", "Alpha", "Alpha / sub", "zeta"]);
        let ids: Vec<_> = PropertiesForm::folder_choices(&m).into_iter().map(|(i, _)| i).collect();
        assert_eq!(ids[0], None);
        assert_eq!(ids[2].as_deref(), Some(sub.id.as_str()));
        assert_eq!(ids[3].as_deref(), Some(z.id.as_str()));
    }
}
