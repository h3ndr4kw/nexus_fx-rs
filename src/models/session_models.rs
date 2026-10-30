use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

use crate::models::ssh_tunnel_models::TunnelMode;

/// Reversible XOR (0x5A) + Base64 obfuscator 100% compatible with Flutter `nexus_fx`.
pub struct Obfuscator;

impl Obfuscator {
    const KEY: u8 = 0x5A;

    pub fn encode(raw: &str) -> String {
        if raw.is_empty() {
            return String::new();
        }
        let xored: Vec<u8> = raw.as_bytes().iter().map(|b| b ^ Self::KEY).collect();
        BASE64_STANDARD.encode(xored)
    }

    pub fn decode(encoded: &str) -> String {
        if encoded.is_empty() {
            return String::new();
        }
        let Ok(bytes) = BASE64_STANDARD.decode(encoded) else {
            return encoded.to_string();
        };
        let unxored: Vec<u8> = bytes.into_iter().map(|b| b ^ Self::KEY).collect();
        match String::from_utf8(unxored) {
            Ok(decoded) => decoded,
            Err(_) => encoded.to_string(),
        }
    }
}

fn serialize_obfuscated<S: Serializer>(val: &String, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&Obfuscator::encode(val))
}

fn deserialize_obfuscated<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(Obfuscator::decode(&opt.unwrap_or_default()))
}

fn serialize_opt_obfuscated<S: Serializer>(
    val: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match val {
        Some(inner) => serializer.serialize_some(&Obfuscator::encode(inner)),
        None => serializer.serialize_none(),
    }
}

fn deserialize_opt_obfuscated<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(opt.map(|s| Obfuscator::decode(&s)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SessionProtocol {
    #[default]
    Ssh,
    Local,
}

impl SessionProtocol {
    pub const ALL: &'static [SessionProtocol] = &[SessionProtocol::Ssh, SessionProtocol::Local];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Ssh => "SSH",
            Self::Local => "LOCAL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AuthMethod {
    #[default]
    Password,
    PrivateKey,
}

impl AuthMethod {
    pub const ALL: &'static [AuthMethod] = &[AuthMethod::Password, AuthMethod::PrivateKey];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Password => "Password",
            Self::PrivateKey => "Public Key / PEM File",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum JumpHostMode {
    #[default]
    Direct,
    ExistingSession,
    CustomJumpHost,
}

impl JumpHostMode {
    pub const ALL: &'static [JumpHostMode] = &[
        JumpHostMode::Direct,
        JumpHostMode::ExistingSession,
        JumpHostMode::CustomJumpHost,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Direct => "Direct Connection (No Jump Host)",
            Self::ExistingSession => "Via Existing SSH Session (Jump Host)",
            Self::CustomJumpHost => "Via Custom Jump Host",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFolder {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "Utc::now")]
    pub modified_at: DateTime<Utc>,
}

impl SessionFolder {
    pub fn new(name: impl Into<String>, parent_id: Option<String>, description: impl Into<String>) -> Self {
        Self {
            id: format!("fld_{}", Uuid::new_v4().simple()),
            parent_id,
            name: name.into(),
            description: description.into(),
            modified_at: Utc::now(),
        }
    }
}

fn default_port_22() -> u16 {
    22
}

fn default_reconnect_interval() -> u32 {
    30
}

fn default_scrollback() -> u32 {
    5000
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionProfile {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub protocol: SessionProtocol,

    // Connection
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_port_22")]
    pub port: u16,
    pub fallback_host: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub auto_reconnect: bool,
    #[serde(default = "default_reconnect_interval")]
    pub reconnect_interval_sec: u32,
    #[serde(default)]
    pub reconnect_limit_min: u32,

    // Authentication
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub auth_method: AuthMethod,
    #[serde(
        default,
        serialize_with = "serialize_obfuscated",
        deserialize_with = "deserialize_obfuscated"
    )]
    pub password: String,
    pub private_key_path: Option<String>,
    #[serde(
        default,
        serialize_with = "serialize_opt_obfuscated",
        deserialize_with = "deserialize_opt_obfuscated"
    )]
    pub private_key_passphrase: Option<String>,
    #[serde(default)]
    pub login_script: String,

    // SSH -> Tunneling
    #[serde(default)]
    pub jump_host_mode: JumpHostMode,
    pub jump_session_id: Option<String>,
    pub custom_jump_host: Option<String>,
    #[serde(default = "default_port_22")]
    pub custom_jump_port: u16,
    pub custom_jump_fallback_host: Option<String>,
    pub custom_jump_username: Option<String>,
    #[serde(
        default,
        serialize_with = "serialize_opt_obfuscated",
        deserialize_with = "deserialize_opt_obfuscated"
    )]
    pub custom_jump_password: Option<String>,
    #[serde(default)]
    pub tunnel_mode: TunnelMode,

    // Terminal & Appearance
    pub custom_theme_name: Option<String>,
    pub custom_font_size: Option<f32>,
    #[serde(default = "default_scrollback")]
    pub scrollback_lines: u32,

    // Logging
    #[serde(default)]
    pub enable_session_logging: bool,

    #[serde(default = "Utc::now")]
    pub modified_at: DateTime<Utc>,
}

impl SessionProfile {
    pub fn new_ssh(
        name: impl Into<String>,
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
    ) -> Self {
        Self {
            id: format!("sess_{}", Uuid::new_v4().simple()),
            parent_id: None,
            name: name.into(),
            protocol: SessionProtocol::Ssh,
            host: host.into(),
            port,
            fallback_host: None,
            description: String::new(),
            auto_reconnect: false,
            reconnect_interval_sec: 30,
            reconnect_limit_min: 0,
            username: username.into(),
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
            scrollback_lines: 5000,
            enable_session_logging: false,
            modified_at: Utc::now(),
        }
    }

    pub fn default_local() -> Self {
        let mut s = Self::new_ssh("LOCAL", "", 22, "");
        s.id = "sess_local_default".to_string();
        s.protocol = SessionProtocol::Local;
        s.description = "Local system shell".to_string();
        s
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionsFilePayload {
    #[serde(default)]
    pub folders: Vec<SessionFolder>,
    #[serde(default)]
    pub sessions: Vec<SessionProfile>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obfuscator_matches_flutter_xor_5a_base64_and_gracefully_handles_invalid_input() {
        let encoded = Obfuscator::encode("Secret123!");
        assert_eq!(encoded, "CT85KD8ua2hpew==");
        assert_eq!(Obfuscator::decode(&encoded), "Secret123!");
        assert_eq!(Obfuscator::decode("not-valid-base64!!!"), "not-valid-base64!!!");
        assert_eq!(Obfuscator::encode(""), "");
    }

    #[test]
    fn session_profile_serializes_with_camel_case_and_obfuscated_passwords() {
        let mut profile = SessionProfile::new_ssh("OAM_1", "10.0.0.1", 22, "admin");
        profile.password = "Secret123!".to_string();
        let json = serde_json::to_value(&profile).unwrap();
        assert_eq!(json["password"], "CT85KD8ua2hpew==");
        assert_eq!(json["jumpHostMode"], "direct");
        let decoded: SessionProfile = serde_json::from_value(json).unwrap();
        assert_eq!(decoded.password, "Secret123!");
    }
}
