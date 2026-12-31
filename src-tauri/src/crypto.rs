//! Transparent at-rest encryption for Veron state files.
//!
//! Protects `servers.json`, `configs.json`, `settings.json`, `workspaces.json`,
//! and session snapshots against naive plaintext scraping and cross-user access
//! without requiring a password prompt on every launch.
//!
//! Format (`VRN1` binary envelope):
//!   [0..4]   Magic bytes: b"VRN1"
//!   [4..16]  12-byte random AES-GCM nonce
//!   [16..]   AES-256-GCM ciphertext + 16-byte authentication tag (AAD = "veron-state-v1")
//!
//! Key storage:
//!   - On Windows: a random 32-byte master key is wrapped with Windows DPAPI
//!     (`CryptProtectData` with `CRYPTPROTECT_UI_FORBIDDEN`) and saved to
//!     `<data_dir>/.master.key` with an owner-only NTFS DACL.
//!   - On Unix: a random 32-byte master key is saved to `<data_dir>/.master.key`
//!     with `0o600` permissions inside a `0o700` directory.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use std::path::{Path, PathBuf};

const ENVELOPE_MAGIC: &[u8; 4] = b"VRN1";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const AAD_STATE_V1: &[u8] = b"veron-state-v1";
#[cfg(windows)]
const DPAPI_ENTROPY: &[u8] = b"veron-dpapi-master-v1";
#[cfg(windows)]
const KEY_MAGIC_DPAPI: &[u8; 4] = b"VDP1";
#[cfg(not(windows))]
const KEY_MAGIC_RAW: &[u8; 4] = b"VRK1";

/// Symmetric authenticated vault for local state files.
#[derive(Clone)]
pub struct StateVault {
    key: [u8; KEY_LEN],
    ephemeral: bool,
}

impl std::fmt::Debug for StateVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StateVault")
            .field("key", &"<redacted>")
            .finish()
    }
}

impl StateVault {
    /// Loads the master key from `<root>/.master.key` or creates a new one.
    pub fn load_or_create(root: &Path) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(root);
        let _ = crate::win_platform::restrict_path_to_current_user(root);

        let key_path = root.join(".master.key");
        if key_path.exists() {
            let raw = std::fs::read(&key_path)
                .map_err(|e| format!("Failed to read {}: {}", key_path.display(), e))?;
            let key = unwrap_key(&raw)?;
            return Ok(Self {
                key,
                ephemeral: false,
            });
        }

        let mut key = [0u8; KEY_LEN];
        rand::rng().fill_bytes(&mut key);
        let wrapped = wrap_key(&key)?;
        write_secret_file(&key_path, &wrapped)?;
        Ok(Self {
            key,
            ephemeral: false,
        })
    }

    /// Creates an in-memory vault with a fresh random key (used in tests or fallback).
    pub fn ephemeral() -> Self {
        let mut key = [0u8; KEY_LEN];
        rand::rng().fill_bytes(&mut key);
        Self {
            key,
            ephemeral: true,
        }
    }

    /// Returns true if this vault uses a temporary in-memory key rather than a persisted master key.
    pub fn is_ephemeral(&self) -> bool {
        self.ephemeral
    }

    /// Returns true if `bytes` start with the encrypted `VRN1` header.
    pub fn is_encrypted(bytes: &[u8]) -> bool {
        bytes.len() > ENVELOPE_MAGIC.len() + NONCE_LEN && &bytes[..4] == ENVELOPE_MAGIC
    }

    /// Encrypts plaintext bytes into a `VRN1` envelope.
    pub fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: AAD_STATE_V1,
                },
            )
            .map_err(|_| "AES-256-GCM encryption failed".to_string())?;

        let mut out = Vec::with_capacity(ENVELOPE_MAGIC.len() + NONCE_LEN + ciphertext.len());
        out.extend_from_slice(ENVELOPE_MAGIC);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Decrypts a `VRN1` envelope or returns legacy plaintext bytes untouched.
    ///
    /// Returns `(plaintext, was_encrypted)` so callers know whether to upgrade a
    /// legacy plaintext file on disk.
    pub fn decrypt_or_plaintext(&self, bytes: &[u8]) -> Result<(Vec<u8>, bool), String> {
        if !Self::is_encrypted(bytes) {
            return Ok((bytes.to_vec(), false));
        }

        let nonce = Nonce::from_slice(&bytes[4..4 + NONCE_LEN]);
        let ciphertext = &bytes[4 + NONCE_LEN..];
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));

        let plaintext = cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: AAD_STATE_V1,
                },
            )
            .map_err(|_| {
                "AES-256-GCM decryption failed (wrong key or tampered file)".to_string()
            })?;

        Ok((plaintext, true))
    }
}

fn wrap_key(key: &[u8; KEY_LEN]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        let protected = crate::win_platform::dpapi_protect(key, DPAPI_ENTROPY)?;
        let mut out = Vec::with_capacity(KEY_MAGIC_DPAPI.len() + protected.len());
        out.extend_from_slice(KEY_MAGIC_DPAPI);
        out.extend_from_slice(&protected);
        Ok(out)
    }
    #[cfg(not(windows))]
    {
        let mut out = Vec::with_capacity(KEY_MAGIC_RAW.len() + KEY_LEN);
        out.extend_from_slice(KEY_MAGIC_RAW);
        out.extend_from_slice(key);
        Ok(out)
    }
}

fn unwrap_key(raw: &[u8]) -> Result<[u8; KEY_LEN], String> {
    #[cfg(windows)]
    {
        if raw.len() > 4 && &raw[..4] == KEY_MAGIC_DPAPI {
            let plain = crate::win_platform::dpapi_unprotect(&raw[4..], DPAPI_ENTROPY)?;
            return plain
                .try_into()
                .map_err(|_| "Unwrapped DPAPI master key has invalid length".to_string());
        }
        Err("Invalid master key header on Windows".to_string())
    }
    #[cfg(not(windows))]
    {
        if raw.len() == 4 + KEY_LEN && &raw[..4] == KEY_MAGIC_RAW {
            let mut key = [0u8; KEY_LEN];
            key.copy_from_slice(&raw[4..]);
            return Ok(key);
        }
        Err("Invalid master key file format".to_string())
    }
}

/// Writes sensitive bytes atomically with owner-only permissions.
pub fn write_secret_file(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create_dir_all {}: {}", parent.display(), e))?;
        let _ = crate::win_platform::restrict_path_to_current_user(parent);
    }

    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("open {}: {}", tmp.display(), e))?;
        f.write_all(data)
            .map_err(|e| format!("write {}: {}", tmp.display(), e))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, data).map_err(|e| format!("write {}: {}", tmp.display(), e))?;
        let _ = crate::win_platform::restrict_path_to_current_user(&tmp);
    }

    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("rename {} -> {}: {}", tmp.display(), path.display(), e)
    })?;
    let _ = crate::win_platform::restrict_path_to_current_user(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_encrypt_and_decrypt() {
        let vault = StateVault::ephemeral();
        let plain = br#"{"host":"10.0.0.1","user":"root"}"#;
        let enc = vault.encrypt(plain).expect("encrypt");
        assert!(StateVault::is_encrypted(&enc));
        assert_ne!(&enc, plain);

        let (dec, was_enc) = vault.decrypt_or_plaintext(&enc).expect("decrypt");
        assert!(was_enc);
        assert_eq!(dec, plain);
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let vault = StateVault::ephemeral();
        let mut enc = vault.encrypt(b"secret").expect("encrypt");
        let last = enc.len() - 1;
        enc[last] ^= 0xFF;
        assert!(vault.decrypt_or_plaintext(&enc).is_err());
    }

    #[test]
    fn legacy_plaintext_passes_through_unmodified() {
        let vault = StateVault::ephemeral();
        let plain = br#"{"default_cwd":"/tmp"}"#;
        let (out, was_enc) = vault.decrypt_or_plaintext(plain).expect("plaintext");
        assert!(!was_enc);
        assert_eq!(out, plain);
    }

    #[test]
    fn load_or_create_persists_master_key() {
        let dir = std::env::temp_dir().join(format!("veron_vault_{}", uuid::Uuid::new_v4()));
        let v1 = StateVault::load_or_create(&dir).expect("create");
        let enc = v1.encrypt(b"hello vault").expect("encrypt");

        let v2 = StateVault::load_or_create(&dir).expect("reload");
        let (dec, was_enc) = v2.decrypt_or_plaintext(&enc).expect("decrypt");
        assert!(was_enc);
        assert_eq!(dec, b"hello vault");

        let _ = std::fs::remove_dir_all(dir);
    }
}
