//! Session model and the `sessions.json` format shared with the Dart app
//! (`lib/models/session_models.dart`). Parsing mirrors Dart `fromJson`: a
//! missing or wrongly typed field takes its default, except `id`.

use chrono::{DateTime, Local, NaiveDateTime, Timelike};
use serde_json::{Map, Number, Value};

use super::vault::{decrypt, encrypt};
use super::SessionsError;

pub const DEFAULT_SCROLLBACK_LINES: u32 = 10_000;
pub const MIN_SCROLLBACK_LINES: u32 = 500;
pub const MAX_SCROLLBACK_LINES: u32 = 200_000;
/// The default before 10000: stored with every profile while it had no
/// effect, so a stored 5000 means "default", not a user choice.
const LEGACY_DEFAULT_SCROLLBACK_LINES: i64 = 5000;

macro_rules! json_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? } default $default:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
            /// Dart `firstWhere(.. orElse: default)`.
            pub fn from_name(name: Option<&str>) -> Self {
                match name { $(Some($text) => Self::$variant,)+ _ => Self::$default }
            }
        }
    };
}

json_enum!(SessionProtocol { Ssh => "ssh", Local => "local" } default Ssh);
json_enum!(AuthMethod { Password => "password", PrivateKey => "privateKey" } default Password);
json_enum!(JumpHostMode {
    Direct => "direct",
    ExistingSession => "existingSession",
    CustomJumpHost => "customJumpHost",
} default Direct);
json_enum!(TunnelMode { Multiplexed => "multiplexed", LegacyInteractive => "legacyInteractive" } default Multiplexed);

#[derive(Debug, Clone, PartialEq)]
pub struct SessionFolder {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub description: String,
    pub modified_at: NaiveDateTime,
}

/// A named web address of a session (Dart `WebLink`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebLink {
    pub name: String,
    pub url: String,
}

/// Dart `SessionProfile.normalizeWebUrl`: `url` with an `https://` scheme
/// added when it has none, or `None` when it names no host.
pub fn normalize_web_url(url: &str) -> Option<String> {
    let raw = url.trim();
    if raw.is_empty() {
        return None;
    }
    let with_scheme = if raw.contains("://") { raw.to_owned() } else { format!("https://{raw}") };
    let (_, rest) = with_scheme.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host_port.split(':').next().unwrap_or(""),
    };
    let valid = !host.is_empty() && !with_scheme.chars().any(|c| c.is_whitespace() || c.is_control());
    valid.then_some(with_scheme)
}

/// Every field of the Dart `SessionProfile`, in `toJson` order. Passwords are
/// held in plain text in memory and encrypted only when rendered.
#[derive(Clone, PartialEq)]
pub struct SessionProfile {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub protocol: SessionProtocol,
    pub host: String,
    pub port: u16,
    pub fallback_host: Option<String>,
    pub ssh_macs: String,
    pub custom_ssh_options: String,
    pub description: String,
    pub web_enabled: bool,
    pub web_links: Vec<WebLink>,
    pub auto_reconnect: bool,
    pub reconnect_interval_sec: i64,
    pub reconnect_limit_min: i64,
    pub username: String,
    pub auth_method: AuthMethod,
    pub password: String,
    pub private_key_path: Option<String>,
    pub private_key_passphrase: Option<String>,
    pub login_script: String,
    pub jump_host_mode: JumpHostMode,
    pub jump_session_id: Option<String>,
    pub custom_jump_host: Option<String>,
    pub custom_jump_port: u16,
    pub custom_jump_fallback_host: Option<String>,
    pub custom_jump_username: Option<String>,
    pub custom_jump_password: Option<String>,
    pub tunnel_mode: TunnelMode,
    pub custom_theme_name: Option<String>,
    pub custom_font_size: Option<f64>,
    pub scrollback_lines: u32,
    pub enable_session_logging: bool,
    pub modified_at: NaiveDateTime,
}

impl std::fmt::Debug for SessionProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionProfile")
            .field("id", &self.id)
            .field("parent_id", &self.parent_id)
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("fallback_host", &self.fallback_host)
            .field("ssh_macs", &self.ssh_macs)
            .field("custom_ssh_options", &self.custom_ssh_options)
            .field("description", &self.description)
            .field("web_enabled", &self.web_enabled)
            .field("web_links", &self.web_links)
            .field("auto_reconnect", &self.auto_reconnect)
            .field("reconnect_interval_sec", &self.reconnect_interval_sec)
            .field("reconnect_limit_min", &self.reconnect_limit_min)
            .field("username", &self.username)
            .field("auth_method", &self.auth_method)
            .field("password", &crate::redact::Secret(&self.password))
            .field("private_key_path", &self.private_key_path)
            .field("private_key_passphrase", &crate::redact::SecretOpt(&self.private_key_passphrase))
            .field("login_script", &self.login_script)
            .field("jump_host_mode", &self.jump_host_mode)
            .field("jump_session_id", &self.jump_session_id)
            .field("custom_jump_host", &self.custom_jump_host)
            .field("custom_jump_port", &self.custom_jump_port)
            .field("custom_jump_fallback_host", &self.custom_jump_fallback_host)
            .field("custom_jump_username", &self.custom_jump_username)
            .field("custom_jump_password", &crate::redact::SecretOpt(&self.custom_jump_password))
            .field("tunnel_mode", &self.tunnel_mode)
            .field("custom_theme_name", &self.custom_theme_name)
            .field("custom_font_size", &self.custom_font_size)
            .field("scrollback_lines", &self.scrollback_lines)
            .field("enable_session_logging", &self.enable_session_logging)
            .field("modified_at", &self.modified_at)
            .finish()
    }
}

impl SessionProfile {
    /// The Dart constructor defaults.
    pub fn new(id: String, name: String, now: NaiveDateTime) -> SessionProfile {
        SessionProfile {
            id,
            parent_id: None,
            name,
            protocol: SessionProtocol::Ssh,
            host: String::new(),
            port: 22,
            fallback_host: None,
            ssh_macs: "auto".into(),
            custom_ssh_options: String::new(),
            description: String::new(),
            web_enabled: false,
            web_links: Vec::new(),
            auto_reconnect: false,
            reconnect_interval_sec: 30,
            reconnect_limit_min: 0,
            username: String::new(),
            auth_method: AuthMethod::Password,
            password: String::new(),
            private_key_path: None,
            private_key_passphrase: None,
            login_script: String::new(),
            jump_host_mode: JumpHostMode::Direct,
            jump_session_id: None,
            custom_jump_host: None,
            custom_jump_port: 22,
            custom_jump_fallback_host: None,
            custom_jump_username: None,
            custom_jump_password: None,
            tunnel_mode: TunnelMode::Multiplexed,
            custom_theme_name: None,
            custom_font_size: None,
            scrollback_lines: DEFAULT_SCROLLBACK_LINES,
            enable_session_logging: true,
            modified_at: now,
        }
    }

    pub fn is_local(&self) -> bool {
        self.protocol == SessionProtocol::Local
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionsFile {
    pub version: u32,
    pub folders: Vec<SessionFolder>,
    pub sessions: Vec<SessionProfile>,
}

pub fn new_session_id(now_micros: i64) -> String {
    format!("sess_{now_micros}")
}

pub fn new_folder_id(now_micros: i64) -> String {
    format!("folder_{now_micros}")
}

// ---- parsing -------------------------------------------------------------

fn opt_str(o: &Map<String, Value>, key: &str) -> Option<String> {
    o.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn str_or(o: &Map<String, Value>, key: &str, default: &str) -> String {
    opt_str(o, key).unwrap_or_else(|| default.to_owned())
}

fn bool_or(o: &Map<String, Value>, key: &str, default: bool) -> bool {
    o.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// Dart `(x as num?)?.toInt()`.
fn opt_int(o: &Map<String, Value>, key: &str) -> Option<i64> {
    let n = o.get(key)?.as_number()?;
    n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))
}

fn port_or_22(o: &Map<String, Value>, key: &str) -> u16 {
    opt_int(o, key).and_then(|n| u16::try_from(n).ok()).unwrap_or(22)
}

/// A stored credential; an undecryptable value becomes empty, never the ciphertext.
fn credential(encoded: &str) -> String {
    decrypt(encoded).unwrap_or_default()
}

fn parse_time(o: &Map<String, Value>) -> NaiveDateTime {
    o.get("modifiedAt")
        .and_then(Value::as_str)
        .and_then(parse_local_time)
        .unwrap_or_else(|| Local::now().naive_local())
}

fn parse_local_time(text: &str) -> Option<NaiveDateTime> {
    if let Ok(t) = NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(t);
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.with_timezone(&Local).naive_local())
}

/// Dart `toIso8601String`: milliseconds, or microseconds when there are some.
fn format_time(t: &NaiveDateTime) -> String {
    if (t.nanosecond() / 1000).is_multiple_of(1000) {
        t.format("%Y-%m-%dT%H:%M:%S%.3f").to_string()
    } else {
        t.format("%Y-%m-%dT%H:%M:%S%.6f").to_string()
    }
}

fn required_id(o: &Map<String, Value>, what: &str) -> Result<String, SessionsError> {
    opt_str(o, "id").ok_or_else(|| SessionsError::Parse(format!("{what} without a string id")))
}

fn parse_folder(v: &Value) -> Result<SessionFolder, SessionsError> {
    let o = v
        .as_object()
        .ok_or_else(|| SessionsError::Parse("folder is not an object".into()))?;
    Ok(SessionFolder {
        id: required_id(o, "folder")?,
        parent_id: opt_str(o, "parentId"),
        name: str_or(o, "name", "New Folder"),
        description: str_or(o, "description", ""),
        modified_at: parse_time(o),
    })
}

/// `webLinks`, or a saved single `webUrl` as a link named "Web".
fn parse_web_links(o: &Map<String, Value>) -> Vec<WebLink> {
    if let Some(list) = o.get("webLinks").and_then(Value::as_array) {
        return list
            .iter()
            .filter_map(Value::as_object)
            .map(|l| WebLink { name: str_or(l, "name", ""), url: str_or(l, "url", "") })
            .collect();
    }
    let legacy = str_or(o, "webUrl", "");
    let legacy = legacy.trim();
    if legacy.is_empty() {
        Vec::new()
    } else {
        vec![WebLink { name: "Web".into(), url: legacy.to_owned() }]
    }
}

pub(crate) fn parse_session(v: &Value) -> Result<SessionProfile, SessionsError> {
    let o = v
        .as_object()
        .ok_or_else(|| SessionsError::Parse("session is not an object".into()))?;
    let name_of = |k: &str| o.get(k).and_then(Value::as_str);
    let optional_credential =
        |k: &str| opt_str(o, k).map(|enc| credential(&enc));
    let scrollback = match opt_int(o, "scrollbackLines") {
        None | Some(LEGACY_DEFAULT_SCROLLBACK_LINES) => DEFAULT_SCROLLBACK_LINES,
        Some(n) => u32::try_from(n).unwrap_or(DEFAULT_SCROLLBACK_LINES),
    };
    Ok(SessionProfile {
        id: required_id(o, "session")?,
        parent_id: opt_str(o, "parentId"),
        name: str_or(o, "name", "New Session"),
        protocol: SessionProtocol::from_name(name_of("protocol")),
        host: str_or(o, "host", ""),
        port: port_or_22(o, "port"),
        fallback_host: opt_str(o, "fallbackHost"),
        ssh_macs: str_or(o, "sshMacs", "auto"),
        custom_ssh_options: str_or(o, "customSshOptions", ""),
        description: str_or(o, "description", ""),
        web_enabled: bool_or(o, "webEnabled", false),
        web_links: parse_web_links(o),
        auto_reconnect: bool_or(o, "autoReconnect", false),
        reconnect_interval_sec: opt_int(o, "reconnectIntervalSec").unwrap_or(30),
        reconnect_limit_min: opt_int(o, "reconnectLimitMin").unwrap_or(0),
        username: str_or(o, "username", ""),
        auth_method: AuthMethod::from_name(name_of("authMethod")),
        password: credential(&str_or(o, "password", "")),
        private_key_path: opt_str(o, "privateKeyPath"),
        private_key_passphrase: optional_credential("privateKeyPassphrase"),
        login_script: str_or(o, "loginScript", ""),
        jump_host_mode: JumpHostMode::from_name(name_of("jumpHostMode")),
        jump_session_id: opt_str(o, "jumpSessionId"),
        custom_jump_host: opt_str(o, "customJumpHost"),
        custom_jump_port: port_or_22(o, "customJumpPort"),
        custom_jump_fallback_host: opt_str(o, "customJumpFallbackHost"),
        custom_jump_username: opt_str(o, "customJumpUsername"),
        custom_jump_password: optional_credential("customJumpPassword"),
        tunnel_mode: TunnelMode::from_name(name_of("tunnelMode")),
        custom_theme_name: opt_str(o, "customThemeName"),
        custom_font_size: o.get("customFontSize").and_then(Value::as_f64),
        scrollback_lines: scrollback,
        enable_session_logging: bool_or(o, "enableSessionLogging", true),
        modified_at: parse_time(o),
    })
}

pub fn parse_sessions(json: &str) -> Result<SessionsFile, SessionsError> {
    let root: Value = serde_json::from_str(json).map_err(|e| SessionsError::Parse(e.to_string()))?;
    let root = root
        .as_object()
        .ok_or_else(|| SessionsError::Parse("top-level value is not an object".into()))?;
    let items = |key: &str| root.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    Ok(SessionsFile {
        version: root
            .get("version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1),
        folders: items("folders").iter().map(parse_folder).collect::<Result<_, _>>()?,
        sessions: items("sessions").iter().map(parse_session).collect::<Result<_, _>>()?,
    })
}

// ---- rendering -----------------------------------------------------------

fn opt_string(v: &Option<String>) -> Value {
    v.as_ref().map_or(Value::Null, |s| Value::String(s.clone()))
}

fn opt_secret(v: &Option<String>, secret: &dyn Fn(&str) -> String) -> Value {
    v.as_ref().map_or(Value::Null, |s| Value::String(secret(s)))
}

fn folder_json(f: &SessionFolder) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), f.id.clone().into());
    m.insert("parentId".into(), opt_string(&f.parent_id));
    m.insert("name".into(), f.name.clone().into());
    m.insert("description".into(), f.description.clone().into());
    m.insert("modifiedAt".into(), format_time(&f.modified_at).into());
    Value::Object(m)
}

fn session_json(s: &SessionProfile) -> Value {
    Value::Object(session_body(s, &encrypt))
}

/// The session's JSON object in Dart `toJson` order. `secret` turns a stored
/// password into the text written for it (encrypted, or as is for a signature).
pub(crate) fn session_body(s: &SessionProfile, secret: &dyn Fn(&str) -> String) -> Map<String, Value> {
    let mut m = Map::new();
    let mut put = |k: &str, v: Value| {
        m.insert(k.to_owned(), v);
    };
    put("id", s.id.clone().into());
    put("parentId", opt_string(&s.parent_id));
    put("name", s.name.clone().into());
    put("protocol", s.protocol.as_str().into());
    put("host", s.host.clone().into());
    put("port", s.port.into());
    put("fallbackHost", opt_string(&s.fallback_host));
    put("sshMacs", s.ssh_macs.clone().into());
    put("customSshOptions", s.custom_ssh_options.clone().into());
    put("description", s.description.clone().into());
    put("webEnabled", s.web_enabled.into());
    put(
        "webLinks",
        s.web_links
            .iter()
            .map(|l| serde_json::json!({ "name": l.name, "url": l.url }))
            .collect(),
    );
    // Read by builds from before webLinks, so a downgrade keeps the address.
    if let Some(first) = s.web_links.first() {
        put("webUrl", first.url.clone().into());
    }
    put("autoReconnect", s.auto_reconnect.into());
    put("reconnectIntervalSec", s.reconnect_interval_sec.into());
    put("reconnectLimitMin", s.reconnect_limit_min.into());
    put("username", s.username.clone().into());
    put("authMethod", s.auth_method.as_str().into());
    put("password", secret(&s.password).into());
    put("privateKeyPath", opt_string(&s.private_key_path));
    put("privateKeyPassphrase", opt_secret(&s.private_key_passphrase, secret));
    put("loginScript", s.login_script.clone().into());
    put("jumpHostMode", s.jump_host_mode.as_str().into());
    put("jumpSessionId", opt_string(&s.jump_session_id));
    put("customJumpHost", opt_string(&s.custom_jump_host));
    put("customJumpPort", s.custom_jump_port.into());
    put("customJumpFallbackHost", opt_string(&s.custom_jump_fallback_host));
    put("customJumpUsername", opt_string(&s.custom_jump_username));
    put("customJumpPassword", opt_secret(&s.custom_jump_password, secret));
    put("tunnelMode", s.tunnel_mode.as_str().into());
    put("customThemeName", opt_string(&s.custom_theme_name));
    put(
        "customFontSize",
        s.custom_font_size
            .and_then(Number::from_f64)
            .map_or(Value::Null, Value::Number),
    );
    put("scrollbackLines", s.scrollback_lines.into());
    put("enableSessionLogging", s.enable_session_logging.into());
    put("modifiedAt", format_time(&s.modified_at).into());
    m
}

/// Two-space pretty JSON with the key order of the Dart `toJson`.
pub fn render_sessions(file: &SessionsFile) -> String {
    let mut root = Map::new();
    root.insert("version".into(), file.version.into());
    root.insert("folders".into(), file.folders.iter().map(folder_json).collect());
    root.insert("sessions".into(), file.sessions.iter().map(session_json).collect());
    serde_json::to_string_pretty(&Value::Object(root)).expect("a JSON value always serializes")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DART_FILE: &str = r#"{
  "version": 1,
  "folders": [
    { "id": "folder_1", "parentId": null, "name": "Prod", "description": "", "modifiedAt": "2026-11-03T21:28:05.876738" }
  ],
  "sessions": [
    {
      "id": "sess_1", "parentId": "folder_1", "name": "web-01", "protocol": "ssh",
      "host": "10.0.0.5", "port": 2222, "fallbackHost": null, "sshMacs": "hmac-sha1",
      "customSshOptions": "", "description": "", "webEnabled": true,
      "webLinks": [{ "name": "Web", "url": "https://edge.example" }], "webUrl": "https://edge.example",
      "autoReconnect": false, "reconnectIntervalSec": 30, "reconnectLimitMin": 0,
      "username": "ops", "authMethod": "password",
      "password": "enc:v1:AAECAwQFBgcICQoLDA0ODw==:OKDVPRvLUg7r8xCMebGydA==",
      "privateKeyPath": null, "privateKeyPassphrase": null, "loginScript": "",
      "jumpHostMode": "existingSession", "jumpSessionId": "sess_0",
      "customJumpHost": null, "customJumpPort": 22, "customJumpFallbackHost": null,
      "customJumpUsername": null, "customJumpPassword": null, "tunnelMode": "legacyInteractive",
      "customThemeName": null, "customFontSize": null, "scrollbackLines": 5000,
      "enableSessionLogging": true, "modifiedAt": "2026-11-03T21:28:05.876"
    }
  ]
}"#;

    const DART_KEY_ORDER: &[&str] = &[
        "id", "parentId", "name", "protocol", "host", "port", "fallbackHost", "sshMacs",
        "customSshOptions", "description", "webEnabled", "webLinks", "webUrl", "autoReconnect",
        "reconnectIntervalSec", "reconnectLimitMin", "username", "authMethod", "password",
        "privateKeyPath", "privateKeyPassphrase", "loginScript", "jumpHostMode", "jumpSessionId",
        "customJumpHost", "customJumpPort", "customJumpFallbackHost", "customJumpUsername",
        "customJumpPassword", "tunnelMode", "customThemeName", "customFontSize",
        "scrollbackLines", "enableSessionLogging", "modifiedAt",
    ];

    #[test]
    fn reads_a_file_written_by_the_dart_app() {
        let f = parse_sessions(DART_FILE).unwrap();
        let s = &f.sessions[0];
        assert_eq!(s.password, "hunter2");
        assert_eq!(s.port, 2222);
        assert_eq!(s.ssh_macs, "hmac-sha1");
        assert!(s.web_enabled);
        assert_eq!(s.web_links, vec![WebLink { name: "Web".into(), url: "https://edge.example".into() }]);
        assert_eq!(s.jump_host_mode, JumpHostMode::ExistingSession);
        assert_eq!(s.tunnel_mode, TunnelMode::LegacyInteractive);
        assert_eq!(s.scrollback_lines, 10_000);
        assert_eq!(s.modified_at.to_string(), "2026-11-03 21:28:05.876");
        assert_eq!(f.folders[0].modified_at.to_string(), "2026-11-03 21:28:05.876738");
    }

    #[test]
    fn missing_fields_take_the_dart_defaults() {
        let f = parse_sessions(r#"{"sessions":[{"id":"sess_9"}]}"#).unwrap();
        let s = &f.sessions[0];
        assert_eq!(
            (s.name.as_str(), s.port, s.ssh_macs.as_str(), s.username.as_str()),
            ("New Session", 22, "auto", "")
        );
        assert_eq!(s.scrollback_lines, 10_000);
        assert!(s.enable_session_logging);
        assert_eq!(s.reconnect_interval_sec, 30);
        assert_eq!(f.version, 1);
        assert!(f.folders.is_empty());
    }

    #[test]
    fn unknown_enum_names_fall_back_like_dart() {
        let f = parse_sessions(r#"{"sessions":[{"id":"s","protocol":"telnet","authMethod":"x","jumpHostMode":"y","tunnelMode":"dedicated"}]}"#).unwrap();
        let s = &f.sessions[0];
        assert_eq!(s.protocol, SessionProtocol::Ssh);
        assert_eq!(s.auth_method, AuthMethod::Password);
        assert_eq!(s.jump_host_mode, JumpHostMode::Direct);
        assert_eq!(s.tunnel_mode, TunnelMode::Multiplexed);
    }

    #[test]
    fn a_corrupt_credential_loads_as_empty_and_the_session_survives() {
        let f = parse_sessions(r#"{"sessions":[{"id":"s","name":"n","password":"enc:v1:AAAA:not-base64","privateKeyPassphrase":"enc:v1:AAAA:not-base64"}]}"#).unwrap();
        assert_eq!(f.sessions[0].password, "");
        assert_eq!(f.sessions[0].private_key_passphrase.as_deref(), Some(""));
        assert_eq!(f.sessions[0].name, "n");
    }

    #[test]
    fn render_writes_dart_key_order_nulls_and_encrypted_credentials() {
        let f = parse_sessions(DART_FILE).unwrap();
        let out = render_sessions(&f);
        assert!(out.starts_with("{\n  \"version\": 1,\n  \"folders\": ["));
        assert!(out.contains("\"fallbackHost\": null"));
        assert!(out.contains("\"tunnelMode\": \"legacyInteractive\""));
        assert!(out.contains("\"modifiedAt\": \"2026-11-03T21:28:05.876738\""));
        assert!(!out.contains("hunter2"));
        assert!(out.contains("\"password\": \"enc:v1:"));
        let again = parse_sessions(&out).unwrap();
        assert_eq!(again.sessions[0].password, "hunter2");

        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let keys: Vec<&str> = v["sessions"][0].as_object().unwrap().keys().map(|k| k.as_str()).collect();
        assert_eq!(keys, DART_KEY_ORDER);
        let top: Vec<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        assert_eq!(top, ["version", "folders", "sessions"]);
        let fkeys: Vec<&str> = v["folders"][0].as_object().unwrap().keys().map(|k| k.as_str()).collect();
        assert_eq!(fkeys, ["id", "parentId", "name", "description", "modifiedAt"]);
    }

    #[test]
    fn empty_password_is_written_as_empty_string_and_absent_passphrase_as_null() {
        let s = SessionProfile::new("sess_1".into(), "n".into(), chrono::Local::now().naive_local());
        let f = SessionsFile { version: 1, folders: vec![], sessions: vec![s] };
        let v: serde_json::Value = serde_json::from_str(&render_sessions(&f)).unwrap();
        let o = &v["sessions"][0];
        assert_eq!(o["password"], "");
        assert!(o["privateKeyPassphrase"].is_null());
        assert!(o["customJumpPassword"].is_null());
    }

    #[test]
    fn ids_use_the_dart_prefixes() {
        assert_eq!(new_session_id(1764331685876738), "sess_1764331685876738");
        assert_eq!(new_folder_id(7), "folder_7");
    }

    #[test]
    fn a_session_without_a_string_id_is_a_parse_error() {
        assert!(matches!(parse_sessions(r#"{"sessions":[{"name":"x"}]}"#), Err(SessionsError::Parse(_))));
        assert!(matches!(parse_sessions(r#"{"folders":[{"id":3}]}"#), Err(SessionsError::Parse(_))));
        assert!(matches!(parse_sessions("[]"), Err(SessionsError::Parse(_))));
        assert!(matches!(parse_sessions("{nope"), Err(SessionsError::Parse(_))));
    }

    #[test]
    fn port_and_font_size_leniency_and_float_rendering() {
        let f = parse_sessions(r#"{"sessions":[{"id":"s","port":70000,"customJumpPort":"x","customFontSize":14}]}"#).unwrap();
        let s = &f.sessions[0];
        assert_eq!((s.port, s.custom_jump_port), (22, 22));
        assert_eq!(s.custom_font_size, Some(14.0));
        assert!(render_sessions(&f).contains("\"customFontSize\": 14.0"));
    }

    #[test]
    fn modified_at_accepts_offsets_and_falls_back_to_now() {
        use chrono::{Local, TimeZone};
        let f = parse_sessions(r#"{"sessions":[{"id":"a","modifiedAt":"2026-11-03T21:28:05Z"},{"id":"b","modifiedAt":"garbage"},{"id":"c","modifiedAt":"2026-11-03T21:28:05"}]}"#).unwrap();
        let utc = chrono::Utc.with_ymd_and_hms(2026, 11, 3, 21, 28, 5).unwrap();
        assert_eq!(f.sessions[0].modified_at, utc.with_timezone(&Local).naive_local());
        let delta = Local::now().naive_local() - f.sessions[1].modified_at;
        assert!(delta.num_seconds().abs() < 60);
        assert_eq!(f.sessions[2].modified_at.to_string(), "2026-11-03 21:28:05");
    }

    fn first_session(json: &str) -> SessionProfile {
        parse_sessions(json).unwrap().sessions.remove(0)
    }

    fn rendered_session(s: SessionProfile) -> Value {
        let f = SessionsFile { version: 1, folders: vec![], sessions: vec![s] };
        serde_json::from_str::<Value>(&render_sessions(&f)).unwrap()["sessions"][0].clone()
    }

    #[test]
    fn a_legacy_web_url_becomes_one_link_named_web() {
        let s = first_session(r#"{"sessions":[{"id":"s","webUrl":"  https://edge.example:8443  "}]}"#);
        assert_eq!(s.web_links, vec![WebLink { name: "Web".into(), url: "https://edge.example:8443".into() }]);
        assert!(first_session(r#"{"sessions":[{"id":"s","webUrl":"   "}]}"#).web_links.is_empty());
        assert!(first_session(r#"{"sessions":[{"id":"s"}]}"#).web_links.is_empty());
    }

    #[test]
    fn web_links_win_over_a_legacy_web_url() {
        let s = first_session(
            r#"{"sessions":[{"id":"s","webUrl":"old.example","webLinks":[{"name":"Grafana","url":"grafana.example:3000"},{"url":"x"},3,{"name":7}]}]}"#,
        );
        let got: Vec<(&str, &str)> = s.web_links.iter().map(|l| (l.name.as_str(), l.url.as_str())).collect();
        assert_eq!(got, [("Grafana", "grafana.example:3000"), ("", "x"), ("", "")]);
        // an empty list is still a list: the legacy key is ignored
        assert!(first_session(r#"{"sessions":[{"id":"s","webUrl":"old.example","webLinks":[]}]}"#).web_links.is_empty());
    }

    #[test]
    fn render_writes_web_links_then_the_first_url_as_web_url() {
        let mut s = SessionProfile::new("sess_1".into(), "n".into(), chrono::Local::now().naive_local());
        s.web_links = vec![
            WebLink { name: "Grafana".into(), url: "grafana.example:3000".into() },
            WebLink { name: "Admin".into(), url: "https://admin.example".into() },
        ];
        let o = rendered_session(s);
        assert_eq!(
            o["webLinks"],
            serde_json::json!([
                {"name": "Grafana", "url": "grafana.example:3000"},
                {"name": "Admin", "url": "https://admin.example"}
            ])
        );
        assert_eq!(o["webUrl"], "grafana.example:3000");
    }

    #[test]
    fn no_links_writes_no_web_url_key() {
        let s = SessionProfile::new("sess_1".into(), "n".into(), chrono::Local::now().naive_local());
        let o = rendered_session(s);
        assert_eq!(o["webLinks"], serde_json::json!([]));
        assert!(o.as_object().unwrap().get("webUrl").is_none());
    }

    #[test]
    fn normalize_web_url_adds_https_and_rejects_hostless_input() {
        assert_eq!(normalize_web_url("device.local:8080").as_deref(), Some("https://device.local:8080"));
        assert_eq!(normalize_web_url("  http://10.0.0.1/ui ").as_deref(), Some("http://10.0.0.1/ui"));
        assert_eq!(normalize_web_url("https://[::1]:8443/").as_deref(), Some("https://[::1]:8443/"));
        for bad in ["", "   ", "https://", "has space.com"] {
            assert_eq!(normalize_web_url(bad), None, "{bad:?}");
        }
    }
}
