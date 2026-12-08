//! One session as the text of a `.nxsh` file, and back. Port of
//! `lib/services/nxsh/nxsh_format.dart`; the written bytes equal Dart's.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::sessions::model::{parse_session, session_body, SessionProfile};
use crate::sessions::vault::{decrypt, encrypt, PREFIX};
use crate::sessions::SessionsError;

pub const NXSH_EXTENSION: &str = ".nxsh";
/// Optional per-directory file holding the folder's description.
pub const NXSH_FOLDER_FILE: &str = "folder.nxfolder";

pub struct DecodedSession {
    pub profile: SessionProfile,
    pub extra: Map<String, Value>,
    pub locked_secrets: BTreeMap<String, String>,
}

const SECRET_FIELDS: [&str; 3] = ["password", "privateKeyPassphrase", "customJumpPassword"];

/// Keys a session body may write. Anything else in a file belongs to someone
/// else and is kept on rewrite.
const KNOWN_KEYS: &[&str] = &[
    "format", "version", "id", "parentId", "name", "protocol", "host", "port", "fallbackHost",
    "sshMacs", "customSshOptions", "description", "webEnabled", "webLinks", "webUrl",
    "autoReconnect", "reconnectIntervalSec", "reconnectLimitMin", "username", "authMethod",
    "password", "privateKeyPath", "privateKeyPassphrase", "loginScript", "jumpHostMode",
    "jumpSessionId", "customJumpHost", "customJumpPort", "customJumpFallbackHost",
    "customJumpUsername", "customJumpPassword", "tunnelMode", "customThemeName",
    "customFontSize", "scrollbackLines", "enableSessionLogging", "modifiedAt",
];

/// Fields Dart reads with `as String?`, `as num?` and `as bool?`: a value of
/// another type makes the whole file unusable there, so it does here.
const STRING_FIELDS: &[&str] = &[
    "id", "host", "fallbackHost", "sshMacs", "customSshOptions", "description", "username",
    "password", "privateKeyPath", "privateKeyPassphrase", "loginScript", "jumpSessionId",
    "customJumpHost", "customJumpFallbackHost", "customJumpUsername", "customJumpPassword",
    "customThemeName", "modifiedAt",
];
const NUMBER_FIELDS: &[&str] =
    &["port", "reconnectIntervalSec", "reconnectLimitMin", "customJumpPort", "customFontSize", "scrollbackLines"];
const BOOL_FIELDS: &[&str] = &["webEnabled", "autoReconnect", "enableSessionLogging"];

fn is_bad_char(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c < ' '
}

/// Windows device names (`con`, `com1`, ..) with an optional `.extension`:
/// the part before the first dot, if it is one.
fn reserved_stem(name: &str) -> Option<&str> {
    let stem = name.split('.').next().unwrap_or(name);
    let lower = stem.to_ascii_lowercase();
    let numbered = |p: &str| lower.strip_prefix(p).is_some_and(|d| matches!(d.as_bytes(), [b'1'..=b'9']));
    let reserved = matches!(lower.as_str(), "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt");
    reserved.then_some(stem)
}

/// Why `name` cannot be a file or folder name on Windows, or `None` if it can.
pub fn file_name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("Enter a name.".into());
    }
    if name.chars().any(is_bad_char) {
        return Some("A name cannot contain < > : \" / \\ | ? *".into());
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("A name cannot end with a dot or a space.".into());
    }
    if reserved_stem(name).is_some() {
        return Some(format!("\"{name}\" is reserved by Windows."));
    }
    None
}

/// `name` changed as little as needed for [`file_name_problem`] to accept it.
pub fn safe_file_name(name: &str) -> String {
    let replaced: String = name.chars().map(|c| if is_bad_char(c) { '_' } else { c }).collect();
    let safe = replaced.trim_end_matches(['.', ' ']);
    if safe.is_empty() {
        return "_".into();
    }
    match reserved_stem(safe) {
        Some(stem) => format!("{stem}_{}", &safe[stem.len()..]),
        None => safe.to_owned(),
    }
}

fn check_types(map: &Map<String, Value>) -> Result<(), SessionsError> {
    let check = |keys: &[&str], ok: fn(&Value) -> bool| {
        keys.iter()
            .find(|k| map.get(**k).is_some_and(|v| !v.is_null() && !ok(v)))
            .map_or(Ok(()), |k| Err(SessionsError::Parse(format!("wrong value type for {k}"))))
    };
    check(STRING_FIELDS, Value::is_string)?;
    check(NUMBER_FIELDS, Value::is_number)?;
    check(BOOL_FIELDS, Value::is_boolean)
}

/// Reads one `.nxsh` file. `name` and `parent_id` come from where the file is.
pub fn decode_nxsh(
    text: &str,
    name: &str,
    parent_id: Option<&str>,
    fallback_id: &str,
) -> Result<DecodedSession, SessionsError> {
    let root: Value = serde_json::from_str(text).map_err(|e| SessionsError::Parse(e.to_string()))?;
    let decoded = match root {
        Value::Object(o) if o.get("format").and_then(Value::as_str) == Some("nxsh") => o,
        _ => return Err(SessionsError::Parse("not an nxsh session file".into())),
    };
    check_types(&decoded)?;
    let mut map = decoded.clone();
    let mut locked = BTreeMap::new();
    for field in SECRET_FIELDS {
        let Some(value) = decoded.get(field).and_then(Value::as_str).filter(|v| !v.is_empty()) else {
            continue;
        };
        if !value.starts_with(PREFIX) {
            // Plain text from a hand-written file; encrypted here so the
            // session reader does not take it for the old XOR format.
            map.insert(field.into(), encrypt(value).into());
        } else if decrypt(value).is_err() {
            locked.insert(field.to_owned(), value.to_owned());
            map.insert(field.into(), "".into());
        }
    }
    let id = decoded.get("id").and_then(Value::as_str).filter(|i| !i.is_empty()).unwrap_or(fallback_id);
    map.insert("id".into(), id.into());
    map.insert("name".into(), name.into());
    map.insert("parentId".into(), parent_id.map_or(Value::Null, Into::into));
    let extra = decoded.into_iter().filter(|(k, _)| !KNOWN_KEYS.contains(&k.as_str())).collect();
    Ok(DecodedSession { profile: parse_session(&Value::Object(map))?, extra, locked_secrets: locked })
}

fn body_without_path_fields(profile: &SessionProfile, secret: &dyn Fn(&str) -> String) -> Map<String, Value> {
    let mut body = session_body(profile, secret);
    body.shift_remove("name");
    body.shift_remove("parentId");
    body
}

/// The text of a `.nxsh` file for `profile`: the bytes Dart's `encodeNxsh`
/// writes (two-space indent, no trailing newline).
pub fn encode_nxsh(
    profile: &SessionProfile,
    extra: &Map<String, Value>,
    locked_secrets: &BTreeMap<String, String>,
) -> String {
    let mut body = body_without_path_fields(profile, &encrypt);
    for (key, stored) in locked_secrets {
        if body.get(key).and_then(Value::as_str).is_none_or(str::is_empty) {
            body.insert(key.clone(), stored.clone().into());
        }
    }
    let mut root = Map::new();
    root.insert("format".into(), "nxsh".into());
    root.insert("version".into(), 1.into());
    root.extend(extra.clone());
    root.extend(body);
    serde_json::to_string_pretty(&Value::Object(root)).expect("a JSON value always serializes")
}

/// Equal for two profiles exactly when their files would hold the same
/// session, whatever random IV the secrets are encrypted with.
pub fn session_signature(profile: &SessionProfile) -> String {
    let body = body_without_path_fields(profile, &|plain| plain.to_owned());
    serde_json::to_string(&Value::Object(body)).expect("a JSON value always serializes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::model::{JumpHostMode, WebLink};
    use chrono::NaiveDate;

    fn at() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()
    }

    fn profile() -> SessionProfile {
        let mut p = SessionProfile::new("s1".into(), "dps1-01".into(), at());
        p.parent_id = Some("f".into());
        p.host = "10.0.0.1".into();
        p.port = 2222;
        p.username = "root".into();
        p.password = "p@ss".into();
        p.jump_host_mode = JumpHostMode::ExistingSession;
        p.jump_session_id = Some("jh".into());
        p
    }

    fn decode(text: &str) -> DecodedSession {
        decode_nxsh(text, "a", None, "x").unwrap()
    }

    fn json(text: &str) -> Map<String, Value> {
        serde_json::from_str::<Value>(text).unwrap().as_object().unwrap().clone()
    }

    fn encode(p: &SessionProfile) -> String {
        encode_nxsh(p, &Map::new(), &BTreeMap::new())
    }

    #[test]
    fn encode_then_decode_keeps_every_field_and_stores_no_name_or_parent() {
        let p = profile();
        let text = encode(&p);
        let j = json(&text);
        assert_eq!(j["format"], "nxsh");
        assert_eq!(j["version"], 1);
        assert!(!j.contains_key("name") && !j.contains_key("parentId"));
        assert!(j["password"].as_str().unwrap().starts_with(PREFIX));

        let back = decode_nxsh(&text, "dps1-01", Some("f"), "x").unwrap().profile;
        assert_eq!(session_signature(&back), session_signature(&p));
        assert_eq!(back, p);
    }

    #[test]
    fn plain_text_secrets_are_used_as_is_even_when_they_look_like_base64() {
        let d = decode(r#"{"format":"nxsh","version":1,"password":"c2VjcmV0"}"#);
        assert_eq!(d.profile.password, "c2VjcmV0");
        assert_eq!(d.profile.id, "x");
        assert!(d.locked_secrets.is_empty());
    }

    #[test]
    fn unknown_fields_and_an_undecryptable_secret_survive_a_rewrite() {
        let d = decode(r#"{"format":"nxsh","version":1,"id":"s","password":"enc:v1:bad","tags":["f5"]}"#);
        assert_eq!(d.profile.password, "");
        let j = json(&encode_nxsh(&d.profile, &d.extra, &d.locked_secrets));
        assert_eq!(j["password"], "enc:v1:bad");
        assert_eq!(j["tags"], serde_json::json!(["f5"]));
    }

    #[test]
    fn a_typed_secret_replaces_a_locked_one() {
        let d = decode(r#"{"format":"nxsh","version":1,"id":"s","password":"enc:v1:bad"}"#);
        let mut p = d.profile.clone();
        p.password = "new".into();
        let j = json(&encode_nxsh(&p, &d.extra, &d.locked_secrets));
        let written = j["password"].as_str().unwrap();
        assert_ne!(written, "enc:v1:bad");
        assert_eq!(decrypt(written).unwrap(), "new");
    }

    #[test]
    fn an_undecryptable_secret_is_locked_and_written_back_untouched() {
        let text = r#"{"format":"nxsh","version":1,"id":"s","password":"enc:v1:bad","privateKeyPassphrase":"enc:v1:AAAA:BBBB"}"#;
        let d = decode(text);
        assert_eq!(d.profile.password, "");
        assert_eq!(d.profile.private_key_passphrase.as_deref(), Some(""));
        assert_eq!(d.locked_secrets["password"], "enc:v1:bad");
        assert_eq!(d.locked_secrets["privateKeyPassphrase"], "enc:v1:AAAA:BBBB");
        assert!(d.extra.is_empty());
        let out = encode_nxsh(&d.profile, &d.extra, &d.locked_secrets);
        assert!(out.contains(r#""password": "enc:v1:bad""#));
        assert!(out.contains(r#""privateKeyPassphrase": "enc:v1:AAAA:BBBB""#));
    }

    #[test]
    fn rejects_what_is_not_a_session_document() {
        for bad in ["", "[]", r#"{"format":"other"}"#, r#"{"format":"nxsh","version":1,"port":"22"}"#] {
            assert!(
                matches!(decode_nxsh(bad, "a", None, "x"), Err(SessionsError::Parse(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn names_windows_cannot_use_as_files_are_explained_and_repairable() {
        for bad in ["", "a/b", "a:b", "x.", "x ", "CON", "com1.txt"] {
            assert!(file_name_problem(bad).is_some(), "{bad:?}");
            assert_eq!(file_name_problem(&safe_file_name(bad)), None, "{bad:?}");
        }
        assert_eq!(file_name_problem("JH1 - Copy (2)"), None);
    }

    #[test]
    fn file_name_problems_use_darts_words() {
        assert_eq!(file_name_problem("").as_deref(), Some("Enter a name."));
        assert_eq!(
            file_name_problem("a:b").as_deref(),
            Some("A name cannot contain < > : \" / \\ | ? *")
        );
        assert_eq!(
            file_name_problem("x.").as_deref(),
            Some("A name cannot end with a dot or a space.")
        );
        assert_eq!(file_name_problem("CON").as_deref(), Some("\"CON\" is reserved by Windows."));
        assert_eq!(file_name_problem("con.txt").as_deref(), Some("\"con.txt\" is reserved by Windows."));
        assert_eq!(file_name_problem("LPT1").as_deref(), Some("\"LPT1\" is reserved by Windows."));
        assert_eq!(file_name_problem("com10"), None);
    }

    #[test]
    fn safe_file_names_change_as_little_as_needed() {
        assert_eq!(safe_file_name("a/b"), "a_b");
        assert_eq!(safe_file_name("x. ."), "x");
        assert_eq!(safe_file_name("..."), "_");
        assert_eq!(safe_file_name("CON"), "CON_");
        assert_eq!(safe_file_name("con.txt"), "con_.txt");
    }

    #[test]
    fn the_documented_test_vector_decrypts() {
        let doc = r#"{"format":"nxsh","password":"enc:v1:nO/ZLeg7PWODfKAJyoISGA==:mrFOBKt6+7RauQEq8jOjWQ=="}"#;
        let d = decode(doc);
        assert_eq!(d.profile.password, "nexus-example");
        assert!(d.locked_secrets.is_empty());
    }

    #[test]
    fn unknown_keys_survive_a_round_trip_in_place() {
        let d = decode(r#"{"format":"nxsh","version":1,"id":"s","zeta":1,"alpha":{"k":[true]},"host":"h"}"#);
        let text = encode_nxsh(&d.profile, &d.extra, &d.locked_secrets);
        let keys: Vec<String> = json(&text).keys().cloned().collect();
        assert_eq!(&keys[..4], ["format", "version", "zeta", "alpha"]);
        assert_eq!(keys[4], "id");
        assert_eq!(json(&text)["alpha"], serde_json::json!({"k": [true]}));
    }

    #[test]
    fn signature_ignores_the_iv() {
        let p = profile();
        let (a, b) = (encode(&p), encode(&p));
        assert_ne!(a, b);
        assert_eq!(session_signature(&decode(&a).profile), session_signature(&decode(&b).profile));
        assert_eq!(session_signature(&p), session_signature(&decode(&a).profile));
        let mut q = p.clone();
        q.password = "other".into();
        assert_ne!(session_signature(&p), session_signature(&q));
    }

    #[test]
    fn name_and_parent_are_not_written() {
        let text = encode(&profile());
        assert!(!text.contains("dps1-01"));
        assert!(!text.contains("parentId"));
        let sig = session_signature(&profile());
        assert!(!sig.contains("dps1-01") && !sig.contains("parentId"));
    }

    #[test]
    fn decode_takes_name_and_parent_from_the_caller_and_an_empty_id_gets_the_fallback() {
        let text = r#"{"format":"nxsh","id":"","name":"zz","parentId":"q"}"#;
        let d = decode_nxsh(text, "n", Some("p"), "gen").unwrap();
        assert_eq!((d.profile.id.as_str(), d.profile.name.as_str()), ("gen", "n"));
        assert_eq!(d.profile.parent_id.as_deref(), Some("p"));
    }

    #[test]
    fn the_time_has_milliseconds_or_microseconds_like_dart() {
        let (a, b) = (r#""modifiedAt": "2026-11-03T21:28:05.876""#, r#""modifiedAt": "2026-11-03T21:28:05.876738""#);
        for (stored, written) in [(a, a), (b, b)] {
            let text = format!("{{\"format\":\"nxsh\",{}}}", stored.replace(": ", ":"));
            assert!(encode(&decode(&text).profile).contains(written), "{stored}");
        }
    }

    #[test]
    fn the_text_is_byte_for_byte_what_dart_writes() {
        let mut p = SessionProfile::new("s1".into(), "ignored".into(), at());
        p.host = "10.0.0.1".into();
        p.username = "root".into();
        p.web_enabled = true;
        p.web_links = vec![WebLink { name: "Web".into(), url: "https://edge.example".into() }];
        p.custom_font_size = Some(14.0);
        let expected = r#"{
  "format": "nxsh",
  "version": 1,
  "id": "s1",
  "protocol": "ssh",
  "host": "10.0.0.1",
  "port": 22,
  "fallbackHost": null,
  "sshMacs": "auto",
  "customSshOptions": "",
  "description": "",
  "webEnabled": true,
  "webLinks": [
    {
      "name": "Web",
      "url": "https://edge.example"
    }
  ],
  "webUrl": "https://edge.example",
  "autoReconnect": false,
  "reconnectIntervalSec": 30,
  "reconnectLimitMin": 0,
  "username": "root",
  "authMethod": "password",
  "password": "",
  "privateKeyPath": null,
  "privateKeyPassphrase": null,
  "loginScript": "",
  "jumpHostMode": "direct",
  "jumpSessionId": null,
  "customJumpHost": null,
  "customJumpPort": 22,
  "customJumpFallbackHost": null,
  "customJumpUsername": null,
  "customJumpPassword": null,
  "tunnelMode": "multiplexed",
  "customThemeName": null,
  "customFontSize": 14.0,
  "scrollbackLines": 10000,
  "enableSessionLogging": true,
  "modifiedAt": "2026-01-01T00:00:00.000"
}"#;
        assert_eq!(encode(&p), expected);
    }
}
