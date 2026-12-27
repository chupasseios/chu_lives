//! Windows DPAPI encrypted secret storage (`CryptProtectData` / `CryptUnprotectData`).
//! Used for saved room PINs and session/auth tokens so credentials are never
//! persisted in plaintext on disk.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::config_dir;

const ENTROPY_LABEL: &[u8] = b"CHULIVES-DPAPI-SECRET-STORE-V1";

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("config directory unavailable: {0}")]
    Config(#[from] crate::config::ConfigError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("Windows DPAPI error: {0}")]
    Dpapi(String),
}

/// Wrapper that prevents accidental credential leakage in `Debug` or `Display` logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Redacted(String);

impl Redacted {
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SecretMap {
    /// Key -> base64(DPAPI-encrypted bytes)
    entries: BTreeMap<String, String>,
}

/// Encrypted key-value store backed by Windows DPAPI (current user scope).
pub struct SecretStore {
    path: PathBuf,
    map: SecretMap,
}

impl SecretStore {
    pub fn open_default() -> Result<Self, SecretError> {
        let path = config_dir()?.join("secrets.dpapi.json");
        Self::open_at(path)
    }

    pub fn open_at(path: PathBuf) -> Result<Self, SecretError> {
        let map = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            SecretMap::default()
        };
        Ok(Self { path, map })
    }

    pub fn set(&mut self, key: &str, plaintext: &str) -> Result<(), SecretError> {
        let protected = protect_bytes(plaintext.as_bytes())?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(protected);
        self.map.entries.insert(key.to_string(), encoded);
        self.flush()
    }

    pub fn get(&self, key: &str) -> Result<Option<Redacted>, SecretError> {
        let Some(encoded) = self.map.entries.get(key) else {
            return Ok(None);
        };
        let cipher = base64::engine::general_purpose::STANDARD.decode(encoded)?;
        let plain = unprotect_bytes(&cipher)?;
        let text = String::from_utf8(plain)
            .map_err(|e| SecretError::Dpapi(format!("invalid utf8 after unprotect: {e}")))?;
        Ok(Some(Redacted::new(text)))
    }

    pub fn remove(&mut self, key: &str) -> Result<bool, SecretError> {
        let removed = self.map.entries.remove(key).is_some();
        if removed {
            self.flush()?;
        }
        Ok(removed)
    }

    pub fn clear_all(&mut self) -> Result<(), SecretError> {
        self.map.entries.clear();
        self.flush()
    }

    pub fn is_empty(&self) -> bool {
        self.map.entries.is_empty()
    }

    pub fn set_room_pin(&mut self, room_code: &str, pin: &str) -> Result<(), SecretError> {
        self.set(&format!("pin:{}", room_code.to_ascii_lowercase()), pin)
    }

    pub fn get_room_pin(&self, room_code: &str) -> Result<Option<Redacted>, SecretError> {
        self.get(&format!("pin:{}", room_code.to_ascii_lowercase()))
    }

    pub fn remove_room_pin(&mut self, room_code: &str) -> Result<bool, SecretError> {
        self.remove(&format!("pin:{}", room_code.to_ascii_lowercase()))
    }

    fn flush(&self) -> Result<(), SecretError> {
        save_atomic(&self.path, &serde_json::to_string_pretty(&self.map)?)
    }
}

fn save_atomic(path: &Path, content: &str) -> Result<(), SecretError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, content)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(windows)]
fn protect_bytes(plaintext: &[u8]) -> Result<Vec<u8>, SecretError> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: ENTROPY_LABEL.len() as u32,
        pbData: ENTROPY_LABEL.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    // SAFETY: `input` and `entropy` point to valid byte slices for the duration of the call.
    // On success, Windows allocates `output.pbData` with LocalAlloc, which we free with LocalFree.
    unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| SecretError::Dpapi(e.to_string()))?;

        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(result)
    }
}

#[cfg(windows)]
fn unprotect_bytes(ciphertext: &[u8]) -> Result<Vec<u8>, SecretError> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: ENTROPY_LABEL.len() as u32,
        pbData: ENTROPY_LABEL.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    // SAFETY: `input` and `entropy` point to valid byte slices; `output.pbData` is freed via LocalFree.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| SecretError::Dpapi(e.to_string()))?;

        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let result = slice.to_vec();
        let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
        Ok(result)
    }
}

#[cfg(not(windows))]
fn protect_bytes(plaintext: &[u8]) -> Result<Vec<u8>, SecretError> {
    Ok(plaintext.to_vec())
}

#[cfg(not(windows))]
fn unprotect_bytes(ciphertext: &[u8]) -> Result<Vec<u8>, SecretError> {
    Ok(ciphertext.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip_encrypts_on_disk() {
        let dir = std::env::temp_dir().join(format!("chulives_sec_test_{}", std::process::id()));
        let path = dir.join("secrets.dpapi.json");
        let mut store = SecretStore::open_at(path.clone()).unwrap();
        store
            .set_room_pin("daily-devs", "super-secret-pin-9942")
            .unwrap();

        // Confirm plaintext PIN does NOT appear on disk.
        let disk_raw = fs::read_to_string(&path).unwrap();
        assert!(!disk_raw.contains("super-secret-pin-9942"));

        let reopened = SecretStore::open_at(path).unwrap();
        let recovered = reopened.get_room_pin("daily-devs").unwrap().unwrap();
        assert_eq!(recovered.expose(), "super-secret-pin-9942");
        assert_eq!(format!("{recovered:?}"), "[REDACTED]");
        let _ = fs::remove_dir_all(&dir);
    }
}
