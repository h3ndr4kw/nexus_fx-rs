//! Loading a private key file for SSH login, with the Dart messages.

use std::path::{Path, PathBuf};

use russh::keys::{self, PrivateKey};

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct KeyLoadError(pub String);

/// Expands a leading `~` (alone, or followed by `/` or `\`) to `home`.
pub fn expand_key_path(path: &str, home: &Path) -> PathBuf {
    let p = path.trim();
    if p == "~" || p.starts_with("~/") || p.starts_with("~\\") {
        let mut s = home.to_string_lossy().into_owned();
        s.push_str(&p[1..]);
        return PathBuf::from(s);
    }
    PathBuf::from(p)
}

pub fn load_private_key(
    path: &str,
    passphrase: Option<&str>,
    home: &Path,
) -> Result<PrivateKey, KeyLoadError> {
    let path = expand_key_path(path, home);
    let shown = path.display().to_string();
    if !path.is_file() {
        return Err(KeyLoadError(format!("Private key file not found: {shown}")));
    }
    let bytes = std::fs::read(&path)
        .map_err(|e| KeyLoadError(format!("Cannot read private key {shown}: {e}")))?;
    // A file that is not valid UTF-8 cannot be a PEM/OpenSSH key.
    let pem = String::from_utf8(bytes).unwrap_or_default();
    parse_private_key(&pem, passphrase, &shown)
}

fn parse_private_key(
    pem: &str,
    passphrase: Option<&str>,
    source: &str,
) -> Result<PrivateKey, KeyLoadError> {
    if pem.contains("PuTTY-User-Key-File") {
        return Err(KeyLoadError(format!(
            "{source} is a PuTTY .ppk key. In PuTTYgen choose Conversions > \
             Export OpenSSH key and use that file instead."
        )));
    }
    if !pem.contains("-----BEGIN ") {
        return Err(KeyLoadError(format!("{source} is not a PEM/OpenSSH private key.")));
    }
    if pem.contains("-----BEGIN PRIVATE KEY-----")
        || pem.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----")
    {
        return Err(KeyLoadError(format!(
            "{source} is in PKCS#8 format, which is not supported. Convert it with \
             \"ssh-keygen -p -f <file>\" (rewrites it as an OpenSSH key)."
        )));
    }

    let pass = passphrase.filter(|p| !p.is_empty());
    if let Some(legacy) = legacy_encrypted(pem) {
        let Some(pass) = pass else {
            return Err(KeyLoadError(format!(
                "{source} is protected by a passphrase; enter it in the session properties."
            )));
        };
        let decrypted = decrypt_legacy(&legacy, pass, source)?;
        // A wrong passphrase can still leave valid padding; the key then
        // fails to parse.
        return keys::decode_secret_key(&decrypted, None)
            .map_err(|_| KeyLoadError(format!("Wrong passphrase for {source}.")));
    }
    match keys::decode_secret_key(pem, pass) {
        Ok(key) => Ok(key),
        Err(keys::Error::KeyIsEncrypted) => Err(KeyLoadError(format!(
            "{source} is protected by a passphrase; enter it in the session properties."
        ))),
        Err(e) => {
            // With a passphrase, an error on a key that is encrypted means the
            // passphrase did not unlock it.
            let encrypted =
                matches!(keys::decode_secret_key(pem, None), Err(keys::Error::KeyIsEncrypted));
            if pass.is_some() && encrypted {
                Err(KeyLoadError(format!("Wrong passphrase for {source}.")))
            } else {
                Err(KeyLoadError(format!("{source} is not a supported key type: {e}")))
            }
        }
    }
}

/// An OpenSSL-style encrypted `RSA PRIVATE KEY` / `EC PRIVATE KEY` block.
struct LegacyEncrypted {
    label: &'static str,
    cipher: String,
    iv: Vec<u8>,
    data: Vec<u8>,
}

fn legacy_encrypted(pem: &str) -> Option<LegacyEncrypted> {
    let label = if pem.contains("-----BEGIN RSA PRIVATE KEY-----") {
        "RSA PRIVATE KEY"
    } else if pem.contains("-----BEGIN EC PRIVATE KEY-----") {
        "EC PRIVATE KEY"
    } else {
        return None;
    };
    let begin = format!("-----BEGIN {label}-----");
    let mut lines = pem.lines().skip_while(|l| l.trim() != begin);
    lines.next()?;
    let (mut encrypted, mut dek, mut body) = (false, None, String::new());
    for l in lines {
        let l = l.trim();
        if l.starts_with("-----END ") {
            break;
        }
        if let Some(v) = l.strip_prefix("Proc-Type:") {
            encrypted = v.contains("ENCRYPTED");
        } else if let Some(v) = l.strip_prefix("DEK-Info:") {
            dek = Some(v.trim().to_string());
        } else if !l.is_empty() {
            body.push_str(l);
        }
    }
    if !encrypted {
        return None;
    }
    let dek = dek.unwrap_or_default();
    let (cipher, iv_hex) = dek.split_once(',').unwrap_or((dek.as_str(), ""));
    let iv = (0..iv_hex.len() / 2)
        .map_while(|i| u8::from_str_radix(iv_hex.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect();
    use base64::Engine as _;
    let data = base64::engine::general_purpose::STANDARD.decode(body).unwrap_or_default();
    Some(LegacyEncrypted { label, cipher: cipher.trim().to_string(), iv, data })
}

/// Decrypts with OpenSSL's legacy scheme (MD5 EVP_BytesToKey, one round,
/// salt = first 8 bytes of the IV) and returns the key as an unencrypted PEM.
fn decrypt_legacy(k: &LegacyEncrypted, pass: &str, source: &str) -> Result<String, KeyLoadError> {
    use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
    use base64::Engine as _;
    use md5::{Digest, Md5};

    let key_len = match k.cipher.to_ascii_uppercase().as_str() {
        "AES-128-CBC" => 16,
        "AES-192-CBC" => 24,
        "AES-256-CBC" => 32,
        _ => {
            return Err(KeyLoadError(format!(
                "{source} uses an unsupported key encryption ({}).",
                k.cipher
            )));
        }
    };
    let wrong = || KeyLoadError(format!("Wrong passphrase for {source}."));
    if k.iv.len() != 16 {
        return Err(KeyLoadError(format!("{source} could not be parsed: invalid DEK-Info header")));
    }
    let mut key = Vec::new();
    let mut last: Vec<u8> = Vec::new();
    while key.len() < key_len {
        let mut h = Md5::new();
        h.update(&last);
        h.update(pass.as_bytes());
        h.update(&k.iv[..8]);
        last = h.finalize().to_vec();
        key.extend_from_slice(&last);
    }
    key.truncate(key_len);

    let plain = match key_len {
        16 => cbc::Decryptor::<aes::Aes128>::new_from_slices(&key, &k.iv)
            .map(|c| c.decrypt_padded_vec_mut::<Pkcs7>(&k.data)),
        24 => cbc::Decryptor::<aes::Aes192>::new_from_slices(&key, &k.iv)
            .map(|c| c.decrypt_padded_vec_mut::<Pkcs7>(&k.data)),
        _ => cbc::Decryptor::<aes::Aes256>::new_from_slices(&key, &k.iv)
            .map(|c| c.decrypt_padded_vec_mut::<Pkcs7>(&k.data)),
    }
    .map_err(|_| wrong())?
    .map_err(|_| wrong())?;

    let b64 = base64::engine::general_purpose::STANDARD.encode(plain);
    let mut out = format!("-----BEGIN {}-----\n", k.label);
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out.push_str(&format!("-----END {}-----\n", k.label));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use keys::ssh_key::{
        Algorithm, LineEnding,
        rand_core::{TryCryptoRng, TryRng},
    };
    use rand::RngCore;

    /// The OS generator, adapted to the rand_core 0.10 traits ssh-key wants.
    struct TestRng;

    impl TryRng for TestRng {
        type Error = std::convert::Infallible;
        fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
            Ok(rand::rngs::OsRng.next_u32())
        }
        fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
            Ok(rand::rngs::OsRng.next_u64())
        }
        fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
            rand::rngs::OsRng.fill_bytes(dst);
            Ok(())
        }
    }
    impl TryCryptoRng for TestRng {}

    fn rng() -> TestRng {
        TestRng
    }

    fn home() -> PathBuf {
        PathBuf::from(r"C:\Users\u")
    }

    fn write(dir: &tempfile::TempDir, name: &str, text: &str) -> String {
        let p = dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn ed25519_pem(passphrase: Option<&str>) -> String {
        let key = PrivateKey::random(&mut rng(), Algorithm::Ed25519).unwrap();
        let key = match passphrase {
            Some(p) => key.encrypt(&mut rng(), p).unwrap(),
            None => key,
        };
        key.to_openssh(LineEnding::LF).unwrap().to_string()
    }

    fn err(path: &str, pass: Option<&str>) -> String {
        load_private_key(path, pass, &home()).unwrap_err().to_string()
    }

    #[test]
    fn loads_an_openssh_ed25519_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "ed", &ed25519_pem(None));
        let key = load_private_key(&path, None, &home()).unwrap();
        assert_eq!(key.algorithm(), Algorithm::Ed25519);
    }

    #[test]
    fn loads_an_encrypted_key_with_the_right_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "enc", &ed25519_pem(Some("hunter2")));
        let key = load_private_key(&path, Some("hunter2"), &home()).unwrap();
        assert_eq!(key.algorithm(), Algorithm::Ed25519);
    }

    #[test]
    fn tilde_expands_to_home() {
        assert_eq!(
            expand_key_path(r"~\.ssh\id", Path::new(r"C:\Users\u")),
            PathBuf::from(r"C:\Users\u\.ssh\id")
        );
        assert_eq!(expand_key_path("~/.ssh/id", Path::new("/h")), PathBuf::from("/h/.ssh/id"));
        assert_eq!(expand_key_path("/abs/key", Path::new("/h")), PathBuf::from("/abs/key"));
    }

    #[test]
    fn error_messages_match_dart() {
        let dir = tempfile::tempdir().unwrap();

        let missing = dir.path().join("nope").to_string_lossy().into_owned();
        assert_eq!(err(&missing, None), format!("Private key file not found: {missing}"));

        let ppk = write(&dir, "ppk", "PuTTY-User-Key-File-3: ssh-ed25519\n");
        assert_eq!(
            err(&ppk, None),
            format!(
                "{ppk} is a PuTTY .ppk key. In PuTTYgen choose Conversions > Export OpenSSH key and use that file instead."
            )
        );

        let junk = write(&dir, "junk", "hello");
        assert_eq!(err(&junk, None), format!("{junk} is not a PEM/OpenSSH private key."));

        let binary = dir.path().join("bin");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        let binary = binary.to_string_lossy().into_owned();
        assert_eq!(err(&binary, None), format!("{binary} is not a PEM/OpenSSH private key."));

        let enc = write(&dir, "enc", &ed25519_pem(Some("hunter2")));
        let protected = format!("{enc} is protected by a passphrase; enter it in the session properties.");
        assert_eq!(err(&enc, None), protected);
        assert_eq!(err(&enc, Some("")), protected);
        assert_eq!(err(&enc, Some("wrong")), format!("Wrong passphrase for {enc}."));

        let p8 = write(&dir, "p8", "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n");
        assert!(err(&p8, None).starts_with(&format!("{p8} is in PKCS#8 format, which is not supported.")));
        assert!(err(&p8, None).contains("ssh-keygen -p"));
    }

    #[test]
    fn a_pem_header_with_garbage_is_not_a_supported_key() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(
            &dir,
            "bad",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n",
        );
        assert!(err(&p, None).starts_with(&format!("{p} is not a supported key type: ")));
    }

    const RSA_PLAIN: &str = include_str!("test_keys/rsa_plain.pem");
    const RSA_AES128: &str = include_str!("test_keys/rsa_aes128.pem");
    const RSA_AES256: &str = include_str!("test_keys/rsa_aes256.pem");
    const RSA_DES3: &str = include_str!("test_keys/rsa_des3.pem");
    const EC_AES256: &str = include_str!("test_keys/ec_aes256.pem");

    #[test]
    fn legacy_pem_keys_load_like_dart() {
        let dir = tempfile::tempdir().unwrap();
        let plain = write(&dir, "plain", RSA_PLAIN);
        assert!(load_private_key(&plain, None, &home()).unwrap().algorithm().is_rsa());

        let a128 = write(&dir, "a128", RSA_AES128);
        assert!(load_private_key(&a128, Some("hunter2"), &home()).unwrap().algorithm().is_rsa());
        assert_eq!(err(&a128, Some("wrong")), format!("Wrong passphrase for {a128}."));
        assert_eq!(
            err(&a128, None),
            format!("{a128} is protected by a passphrase; enter it in the session properties.")
        );

        let a256 = write(&dir, "a256", RSA_AES256);
        assert!(load_private_key(&a256, Some("hunter2"), &home()).unwrap().algorithm().is_rsa());
        assert_eq!(err(&a256, Some("wrong")), format!("Wrong passphrase for {a256}."));

        let ec = write(&dir, "ec", EC_AES256);
        let key = load_private_key(&ec, Some("hunter2"), &home()).unwrap();
        assert!(matches!(key.algorithm(), Algorithm::Ecdsa { .. }));
        assert_eq!(err(&ec, Some("wrong")), format!("Wrong passphrase for {ec}."));
        assert_eq!(
            err(&ec, None),
            format!("{ec} is protected by a passphrase; enter it in the session properties.")
        );
    }

    #[test]
    fn an_unsupported_legacy_cipher_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let des = write(&dir, "des", RSA_DES3);
        assert_eq!(
            err(&des, Some("hunter2")),
            format!("{des} uses an unsupported key encryption (DES-EDE3-CBC).")
        );
    }
}
