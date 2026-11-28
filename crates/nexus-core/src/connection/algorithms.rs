//! SSH algorithm preferences: the dropdown and "custom options" of a session
//! turned into ordered lists, ported from the Dart `SshAlgorithmHelper`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use russh::{Preferred, cipher, kex, mac};

/// The MAC dropdown. `hmac-md5`, `hmac-sha2-256-96` and `hmac-sha2-512-96`
/// are not supported by russh and are no longer offered (spec 7.5).
pub const MAC_OPTIONS: [&str; 6] = [
    "auto",
    "hmac-sha1",
    "hmac-sha2-256",
    "hmac-sha2-512",
    "hmac-sha2-256-etm@openssh.com",
    "hmac-sha2-512-etm@openssh.com",
];

const ALL_KEX: [&str; 10] = [
    "curve25519-sha256",
    "curve25519-sha256@libssh.org",
    "ecdh-sha2-nistp521",
    "ecdh-sha2-nistp384",
    "ecdh-sha2-nistp256",
    "diffie-hellman-group-exchange-sha256",
    "diffie-hellman-group14-sha256",
    "diffie-hellman-group-exchange-sha1",
    "diffie-hellman-group14-sha1",
    "diffie-hellman-group1-sha1",
];

const ALL_HOST_KEYS: [&str; 7] = [
    "ssh-ed25519",
    "rsa-sha2-512",
    "rsa-sha2-256",
    "ecdsa-sha2-nistp521",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp256",
    "ssh-rsa",
];

const ALL_CIPHERS: [&str; 9] = [
    "aes256-gcm@openssh.com",
    "aes128-gcm@openssh.com",
    "chacha20-poly1305@openssh.com",
    "aes256-ctr",
    "aes192-ctr",
    "aes128-ctr",
    "aes256-cbc",
    "aes192-cbc",
    "aes128-cbc",
];

const ALL_MACS: [&str; 5] = [
    "hmac-sha2-256-etm@openssh.com",
    "hmac-sha2-512-etm@openssh.com",
    "hmac-sha2-256",
    "hmac-sha2-512",
    "hmac-sha1",
];

fn is_aead(cipher: &str) -> bool {
    cipher.contains("gcm") || cipher.starts_with("chacha20")
}

/// Wire names, in order of preference, for each algorithm family.
#[derive(Clone, Debug, PartialEq)]
pub struct AlgorithmPrefs {
    pub kex: Vec<&'static str>,
    pub host_key: Vec<&'static str>,
    pub cipher: Vec<&'static str>,
    pub mac: Vec<&'static str>,
}

static OPTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:-o\s+)?([A-Za-z0-9_]+)\s*=\s*([^\s]+)").expect("valid regex")
});

/// `Key=value` pairs (optionally written `-o Key=value`) with lowercased keys.
pub fn parse_options(custom_ssh_options: &str) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    if custom_ssh_options.trim().is_empty() {
        return result;
    }
    for caps in OPTION_RE.captures_iter(custom_ssh_options) {
        let key = caps[1].to_lowercase();
        let val = caps[2].trim();
        if !val.is_empty() {
            result.insert(key, val.to_string());
        }
    }
    result
}

fn resolve_list(
    defaults: &[&'static str],
    spec: Option<&str>,
    prioritize_only: bool,
) -> Vec<&'static str> {
    let Some(spec) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return defaults.to_vec();
    };
    let append_or_prioritize = spec.starts_with('+') || prioritize_only;
    let body = spec.strip_prefix('+').unwrap_or(spec);

    let mut matched: Vec<&'static str> = Vec::new();
    for name in body.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = defaults.iter().find(|d| d.eq_ignore_ascii_case(name)) {
            if !matched.contains(found) {
                matched.push(found);
            }
        }
    }
    if matched.is_empty() {
        return defaults.to_vec();
    }
    if append_or_prioritize {
        let rest: Vec<&'static str> =
            defaults.iter().copied().filter(|d| !matched.contains(d)).collect();
        matched.extend(rest);
    }
    matched
}

pub fn build_algorithms(ssh_macs: &str, custom_ssh_options: &str) -> AlgorithmPrefs {
    let parsed = parse_options(custom_ssh_options);

    let custom_mac_spec = parsed.get("macs").filter(|s| !s.is_empty());
    let dropdown = ssh_macs.trim();
    let effective_mac_spec: Option<&str> = match custom_mac_spec {
        Some(spec) => Some(spec.as_str()),
        None if !dropdown.is_empty() && !dropdown.eq_ignore_ascii_case("auto") => Some(dropdown),
        None => None,
    };
    let prioritize_mac_only = !parsed.contains_key("macs") && effective_mac_spec.is_some();

    let mac = resolve_list(&ALL_MACS, effective_mac_spec, prioritize_mac_only);
    let kex = resolve_list(&ALL_KEX, parsed.get("kexalgorithms").map(String::as_str), false);
    let host_key = resolve_list(
        &ALL_HOST_KEYS,
        parsed
            .get("hostkeyalgorithms")
            .or_else(|| parsed.get("pubkeyacceptedalgorithms"))
            .or_else(|| parsed.get("pubkeyacceptedkeytypes"))
            .map(String::as_str),
        false,
    );

    let cipher = match parsed.get("ciphers").filter(|s| !s.is_empty()) {
        Some(spec) => resolve_list(&ALL_CIPHERS, Some(spec), false),
        None if effective_mac_spec.is_some() => {
            // Non-AEAD ciphers go first so the selected MAC is actually used
            // instead of being bypassed by AES-GCM or ChaCha20-Poly1305.
            let mut v: Vec<&'static str> =
                ALL_CIPHERS.iter().copied().filter(|c| !is_aead(c)).collect();
            v.extend(ALL_CIPHERS.iter().copied().filter(|c| is_aead(c)));
            v
        }
        None => ALL_CIPHERS.to_vec(),
    };

    AlgorithmPrefs { kex, host_key, cipher, mac }
}

/// The russh preference lists for `prefs`. Names russh does not know are
/// skipped. Compression keeps russh's default.
pub fn to_russh(prefs: &AlgorithmPrefs) -> Preferred {
    let mut kex: Vec<kex::Name> =
        prefs.kex.iter().filter_map(|n| kex::Name::try_from(*n).ok()).collect();
    // Markers, not algorithms: russh decides on strict KEX (Terrapin
    // mitigation) and RFC 8308 ext-info by finding them in this list.
    kex.push(kex::EXTENSION_SUPPORT_AS_CLIENT);
    kex.push(kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT);
    let key: Vec<russh::keys::Algorithm> = prefs
        .host_key
        .iter()
        .filter_map(|n| russh::keys::Algorithm::new(n).ok())
        .collect();
    let cipher: Vec<cipher::Name> =
        prefs.cipher.iter().filter_map(|n| cipher::Name::try_from(*n).ok()).collect();
    let mac: Vec<mac::Name> =
        prefs.mac.iter().filter_map(|n| mac::Name::try_from(*n).ok()).collect();
    Preferred {
        kex: Cow::Owned(kex),
        key: Cow::Owned(key),
        cipher: Cow::Owned(cipher),
        mac: Cow::Owned(mac),
        ..Preferred::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_gives_the_default_lists() {
        let p = build_algorithms("auto", "");
        assert_eq!(p.kex[0], "curve25519-sha256");
        assert_eq!(p.cipher[0], "aes256-gcm@openssh.com");
        assert_eq!(
            p.mac,
            [
                "hmac-sha2-256-etm@openssh.com",
                "hmac-sha2-512-etm@openssh.com",
                "hmac-sha2-256",
                "hmac-sha2-512",
                "hmac-sha1"
            ]
        );
        assert_eq!(p.host_key.last(), Some(&"ssh-rsa"));
    }

    #[test]
    fn a_chosen_mac_is_prioritised_and_non_aead_ciphers_move_first() {
        let p = build_algorithms("hmac-sha1", "");
        assert_eq!(p.mac[0], "hmac-sha1");
        assert_eq!(p.mac.len(), 5);
        assert_eq!(p.cipher[0], "aes256-ctr");
        assert_eq!(
            &p.cipher[6..],
            ["aes256-gcm@openssh.com", "aes128-gcm@openssh.com", "chacha20-poly1305@openssh.com"]
        );
    }

    #[test]
    fn custom_options_restrict_unless_prefixed_with_plus() {
        let p = build_algorithms(
            "auto",
            "-o KexAlgorithms=diffie-hellman-group14-sha1 Ciphers=+aes128-cbc",
        );
        assert_eq!(p.kex, ["diffie-hellman-group14-sha1"]);
        assert_eq!(p.cipher[0], "aes128-cbc");
        assert_eq!(p.cipher.len(), 9);
    }

    #[test]
    fn macs_in_custom_options_override_the_dropdown_and_restrict() {
        let p = build_algorithms("hmac-sha1", "MACs=hmac-sha2-512");
        assert_eq!(p.mac, ["hmac-sha2-512"]);
    }

    #[test]
    fn host_key_options_accept_the_three_openssh_spellings() {
        for key in ["HostKeyAlgorithms", "PubkeyAcceptedAlgorithms", "PubkeyAcceptedKeyTypes"] {
            assert_eq!(build_algorithms("auto", &format!("{key}=ssh-rsa")).host_key, ["ssh-rsa"]);
        }
    }

    #[test]
    fn unknown_names_fall_back_to_the_defaults() {
        assert_eq!(
            build_algorithms("auto", "KexAlgorithms=nonsense"),
            build_algorithms("auto", "")
        );
        assert_eq!(build_algorithms("hmac-md5", "").mac, build_algorithms("auto", "").mac);
    }

    #[test]
    fn parse_options_lowercases_keys_and_accepts_the_dash_o_form() {
        let m = parse_options("-o MACs=hmac-sha1   KexAlgorithms = a,b");
        assert_eq!(m.get("macs").map(String::as_str), Some("hmac-sha1"));
        assert_eq!(m.get("kexalgorithms").map(String::as_str), Some("a,b"));
    }

    #[test]
    fn to_russh_keeps_the_order_and_every_default_name_is_supported() {
        let p = build_algorithms("auto", "");
        let r = to_russh(&p);
        let kex: Vec<&str> = r.kex.iter().map(AsRef::as_ref).collect();
        let cipher: Vec<&str> = r.cipher.iter().map(AsRef::as_ref).collect();
        let mac: Vec<&str> = r.mac.iter().map(AsRef::as_ref).collect();
        let key: Vec<String> = r.key.iter().map(|a| a.to_string()).collect();
        assert_eq!(&kex[..p.kex.len()], p.kex);
        assert_eq!(cipher, p.cipher);
        assert_eq!(mac, p.mac);
        assert_eq!(key, p.host_key);
    }

    #[test]
    fn to_russh_skips_names_russh_does_not_know() {
        let p = AlgorithmPrefs {
            kex: vec!["curve25519-sha256", "bogus"],
            host_key: vec!["bogus", "ssh-ed25519"],
            cipher: vec!["bogus"],
            mac: vec!["hmac-md5", "hmac-sha1"],
        };
        let r = to_russh(&p);
        assert_eq!(r.kex.len(), 1 + 2); // one algorithm and the two markers
        assert_eq!(r.key.len(), 1);
        assert!(r.cipher.is_empty());
        assert_eq!(r.mac.len(), 1);
    }

    #[test]
    fn to_russh_keeps_the_strict_kex_and_ext_info_markers() {
        for opts in ["", "KexAlgorithms=diffie-hellman-group14-sha1"] {
            let r = to_russh(&build_algorithms("auto", opts));
            assert!(r.kex.contains(&kex::EXTENSION_SUPPORT_AS_CLIENT), "{opts}");
            assert!(r.kex.contains(&kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT), "{opts}");
        }
    }
}
