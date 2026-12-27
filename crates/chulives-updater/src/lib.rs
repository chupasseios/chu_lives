//! Cryptographically verified GitHub Releases auto-updater for CHULIVES.
//!
//! Security separation:
//! 1. **Updater package signature (Ed25519)**: verifies authenticity & integrity of the
//!    `latest.json` release manifest and SHA-256 digest of the installer payload using
//!    the embedded Ed25519 public key (private key lives only in GitHub Secrets).
//! 2. **Windows Authenticode signature**: separate OS-level code signing applied to `.exe`
//!    and installer binaries in CI via `signtool.exe` when a code-signing certificate is configured.
//!
//! An update is ONLY visible after GitHub Actions finishes building, testing, signing,
//! and atomically publishing a non-draft GitHub Release.

pub mod manifest;
pub mod service;

use std::path::PathBuf;

use thiserror::Error;

pub use manifest::{
    compute_sha256_file, verify_manifest_signature, ReleaseManifest, SignedManifestEnvelope,
};
pub use service::{UpdateCheckOutcome, UpdateState, UpdaterHandle};

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("updater public key not configured in this build")]
    PublicKeyMissing,
    #[error("invalid Ed25519 public key: {0}")]
    InvalidPublicKey(String),
    #[error("manifest cryptographic signature verification failed: {0}")]
    InvalidSignature(String),
    #[error("downloaded file SHA-256 mismatch (expected {expected}, got {actual})")]
    HashMismatch { expected: String, actual: String },
    #[error("invalid semantic version: {0}")]
    InvalidVersion(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("manifest JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("update deferred because a broadcast is currently live")]
    DeferredWhileLive {
        version: String,
        installer_path: PathBuf,
    },
    #[error("installer launch failed: {0}")]
    LaunchFailed(String),
}
