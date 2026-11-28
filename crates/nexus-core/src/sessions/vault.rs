//! Credential vault: AES-256-CBC (PKCS7) `enc:v1:<iv>:<ciphertext>` values,
//! byte-compatible with the Dart app, plus the legacy XOR 0x5A fallback.

use aes::Aes256;
use base64::{Engine, engine::general_purpose::STANDARD};
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use rand::RngCore;
use sha2::{Digest, Sha256};

pub const PREFIX: &str = "enc:v1:";
const LEGACY_XOR_KEY: u8 = 0x5A;
const KEY_SEED: &str = "NexusFX::VaultSecretSalt::v1::2026::DesktopSSH";

/// A stored `enc:v1:` credential that cannot be decrypted. Never carries the stored value.
#[derive(Debug, thiserror::Error)]
#[error("VaultDecryptError: {reason}")]
pub struct VaultDecryptError {
    pub reason: String,
}

fn err(reason: &str) -> VaultDecryptError {
    VaultDecryptError { reason: reason.to_string() }
}

fn key() -> [u8; 32] {
    Sha256::digest(KEY_SEED.as_bytes()).into()
}

pub fn encrypt(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    let mut iv = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut iv);
    let ct = cbc::Encryptor::<Aes256>::new(&key().into(), &iv.into())
        .encrypt_padded_vec_mut::<Pkcs7>(plain.as_bytes());
    format!("{PREFIX}{}:{}", STANDARD.encode(iv), STANDARD.encode(ct))
}

pub fn decrypt(encoded: &str) -> Result<String, VaultDecryptError> {
    if encoded.is_empty() {
        return Ok(String::new());
    }
    if let Some(rest) = encoded.strip_prefix(PREFIX) {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() != 2 {
            return Err(err("expected <iv>:<ciphertext>"));
        }
        let iv: [u8; 16] = STANDARD
            .decode(parts[0])
            .map_err(|_| err("iv is not base64"))?
            .try_into()
            .map_err(|_| err("iv must be 16 bytes"))?;
        let ct = STANDARD.decode(parts[1]).map_err(|_| err("ciphertext is not base64"))?;
        let plain = cbc::Decryptor::<Aes256>::new(&key().into(), &iv.into())
            .decrypt_padded_vec_mut::<Pkcs7>(&ct)
            .map_err(|_| err("bad padding or block size"))?;
        return String::from_utf8(plain).map_err(|_| err("plaintext is not UTF-8"));
    }
    // Legacy XOR 0x5A; anything that does not decode is returned as is.
    let legacy = STANDARD
        .decode(encoded)
        .ok()
        .and_then(|b| String::from_utf8(b.into_iter().map(|x| x ^ LEGACY_XOR_KEY).collect()).ok());
    Ok(legacy.unwrap_or_else(|| encoded.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypts_a_value_written_by_the_dart_app() {
        // key = SHA-256("NexusFX::VaultSecretSalt::v1::2026::DesktopSSH"), IV = bytes 0..=15
        assert_eq!(decrypt("enc:v1:AAECAwQFBgcICQoLDA0ODw==:OKDVPRvLUg7r8xCMebGydA==").unwrap(), "hunter2");
    }

    #[test]
    fn encrypt_round_trips_and_uses_a_fresh_iv() {
        let a = encrypt("p@ss wörd");
        let b = encrypt("p@ss wörd");
        assert!(a.starts_with(PREFIX));
        assert_ne!(a, b);
        assert_eq!(decrypt(&a).unwrap(), "p@ss wörd");
    }

    #[test]
    fn encrypt_has_the_four_part_shape_and_unicode_round_trips() {
        let plain = "P@ssw0rd_Kompilasi_🇮🇩_#992!";
        let e = encrypt("super_secret_ssh_password_123!");
        let parts: Vec<&str> = e.split(':').collect();
        assert_eq!(parts.len(), 4);
        assert!(!parts[2].is_empty() && !parts[3].is_empty());
        assert_eq!(decrypt(&encrypt(plain)).unwrap(), plain);
    }

    #[test]
    fn empty_stays_empty() {
        assert_eq!(encrypt(""), "");
        assert_eq!(decrypt("").unwrap(), "");
    }

    #[test]
    fn reads_the_legacy_xor_format() {
        assert_eq!(decrypt("KT85KD8u").unwrap(), "secret");
        // port of the Dart test: base64(utf8 ^ 0x5A)
        use base64::{Engine, engine::general_purpose::STANDARD};
        let raw = "legacy-admin-pwd-2026";
        let xored: Vec<u8> = raw.bytes().map(|b| b ^ 0x5A).collect();
        assert_eq!(decrypt(&STANDARD.encode(xored)).unwrap(), raw);
    }

    #[test]
    fn text_that_is_not_base64_is_returned_unchanged() {
        assert_eq!(decrypt("plain text!").unwrap(), "plain text!");
        let m = "not-valid-base64-or-encryption-%%%";
        assert_eq!(decrypt(m).unwrap(), m);
    }

    #[test]
    fn a_corrupt_enc_v1_value_is_an_error_not_the_ciphertext() {
        assert!(decrypt("enc:v1:AAECAwQFBgcICQoLDA0ODw==:not-base64").is_err());
        assert!(decrypt("enc:v1:onlyonepart").is_err());
        assert!(decrypt("enc:v1:only-one-field").is_err());
        assert!(decrypt("enc:v1:%%%:%%%").is_err());
        assert!(decrypt("enc:v1:AAECAwQFBgcICQoLDA0ODw==:AAAAAAAAAAAAAAAAAAAAAA==").is_err()); // bad padding
    }

    #[test]
    fn a_corrupted_real_payload_is_an_error() {
        // Deterministic: the known-answer ciphertext truncated to 15 bytes is never a whole block.
        use base64::{Engine, engine::general_purpose::STANDARD};
        let ct = STANDARD.decode("OKDVPRvLUg7r8xCMebGydA==").unwrap();
        let truncated = format!("enc:v1:AAECAwQFBgcICQoLDA0ODw==:{}", STANDARD.encode(&ct[..15]));
        assert!(decrypt(&truncated).is_err());
    }
}
