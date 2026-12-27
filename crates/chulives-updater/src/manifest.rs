//! Signed release manifest schema and Ed25519 + SHA-256 verification primitives.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::UpdateError;

/// Canonical manifest published as `latest.json` on each GitHub Release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    pub published_at: String,
    pub notes: String,
    pub target: String,
    pub installer_name: String,
    pub installer_url: String,
    pub installer_sha256: String,
    pub installer_size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portable_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portable_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portable_sha256: Option<String>,
    #[serde(default)]
    pub min_windows_build: u32,
}

impl ReleaseManifest {
    /// Produces deterministic canonical bytes signed by `chulives-signer` in GitHub Actions.
    /// Signing explicit canonical lines avoids JSON key-reordering ambiguity.
    pub fn canonical_signing_payload(&self) -> Vec<u8> {
        format!(
            "CHULIVES-UPDATE-V1\nversion={}\ntarget={}\ninstaller_name={}\ninstaller_url={}\ninstaller_sha256={}\ninstaller_size={}\npublished_at={}\n",
            self.version.trim(),
            self.target.trim(),
            self.installer_name.trim(),
            self.installer_url.trim(),
            self.installer_sha256.trim().to_ascii_lowercase(),
            self.installer_size,
            self.published_at.trim(),
        )
        .into_bytes()
    }
}

/// Top-level `latest.json` file containing the manifest and its detached Ed25519 signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedManifestEnvelope {
    pub manifest: ReleaseManifest,
    /// Base64-encoded 64-byte Ed25519 signature over `manifest.canonical_signing_payload()`.
    pub signature_ed25519: String,
}

/// Verifies `envelope.signature_ed25519` against a Base64-encoded 32-byte Ed25519 public key.
pub fn verify_manifest_signature(
    envelope: &SignedManifestEnvelope,
    public_key_b64: &str,
) -> Result<(), UpdateError> {
    let key_bytes = base64::engine::general_purpose::STANDARD
        .decode(public_key_b64.trim())
        .map_err(|e| UpdateError::InvalidPublicKey(e.to_string()))?;
    let key_arr: [u8; 32] = key_bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidPublicKey("expected 32-byte Ed25519 key".into()))?;
    let verifying_key = VerifyingKey::from_bytes(&key_arr)
        .map_err(|e| UpdateError::InvalidPublicKey(e.to_string()))?;

    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(envelope.signature_ed25519.trim())
        .map_err(|e| UpdateError::InvalidSignature(format!("invalid base64: {e}")))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidSignature("expected 64-byte signature".into()))?;
    let signature = Signature::from_bytes(&sig_arr);

    let payload = envelope.manifest.canonical_signing_payload();
    verifying_key
        .verify(&payload, &signature)
        .map_err(|e| UpdateError::InvalidSignature(e.to_string()))
}

/// Streaming SHA-256 hex digest of a downloaded file on disk.
pub fn compute_sha256_file(path: &Path) -> Result<String, UpdateError> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn ed25519_manifest_verification_accepts_valid_and_rejects_tampering() {
        let secret = SigningKey::from_bytes(&[7u8; 32]);
        let pub_b64 =
            base64::engine::general_purpose::STANDARD.encode(secret.verifying_key().to_bytes());

        let manifest = ReleaseManifest {
            version: "0.2.0".into(),
            published_at: "2026-12-26T22:00:00Z".into(),
            notes: "Melhorias de captura".into(),
            target: "windows-x86_64".into(),
            installer_name: "CHULIVES-Setup-0.2.0-x64.exe".into(),
            installer_url: "https://github.com/example/chu_lives/releases/download/v0.2.0/CHULIVES-Setup-0.2.0-x64.exe".into(),
            installer_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            installer_size: 12_345_678,
            portable_name: None,
            portable_url: None,
            portable_sha256: None,
            min_windows_build: 17134,
        };

        let sig = secret.sign(&manifest.canonical_signing_payload());
        let env = SignedManifestEnvelope {
            manifest: manifest.clone(),
            signature_ed25519: base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
        };

        assert!(verify_manifest_signature(&env, &pub_b64).is_ok());

        // Tamper URL -> MUST fail signature verification.
        let mut tampered = env.clone();
        tampered.manifest.installer_url = "https://evil.example/payload.exe".into();
        assert!(verify_manifest_signature(&tampered, &pub_b64).is_err());

        // Tamper SHA-256 -> MUST fail signature verification.
        let mut tampered_hash = env;
        tampered_hash.manifest.installer_sha256 =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into();
        assert!(verify_manifest_signature(&tampered_hash, &pub_b64).is_err());
    }
}
