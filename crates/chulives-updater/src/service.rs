//! Asynchronous update checker, verified streaming downloader, live-safe deferral
//! gate, and rollback state tracking backed by GitHub Releases.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chulives_core::config::local_data_dir;
use futures_util::StreamExt;
use parking_lot::RwLock;
use semver::Version;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

use crate::manifest::{
    compute_sha256_file, verify_manifest_signature, ReleaseManifest, SignedManifestEnvelope,
};
use crate::UpdateError;

/// Public Ed25519 key embedded at build time via `CHULIVES_UPDATER_PUBLIC_KEY`.
/// Private key NEVER enters the repository or binary — it stays exclusively in GitHub Secrets.
pub const EMBEDDED_PUBLIC_KEY: Option<&str> = option_env!("CHULIVES_UPDATER_PUBLIC_KEY");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate,
    Available(Box<ReleaseManifest>),
}

#[derive(Debug, Clone)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate {
        checked_at: String,
    },
    Available {
        manifest: ReleaseManifest,
    },
    Downloading {
        version: String,
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    Verifying {
        version: String,
    },
    ReadyToInstall {
        version: String,
        installer_path: PathBuf,
    },
    DeferredWhileLive {
        version: String,
        installer_path: PathBuf,
    },
    Installing {
        version: String,
    },
    Error(String),
}

#[derive(Debug, Serialize, Deserialize)]
struct RollbackRecord {
    previous_version: String,
    previous_exe: PathBuf,
    target_version: String,
    installer_path: PathBuf,
    started_at: String,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

enum UpdaterCmd {
    CheckNow,
    DownloadAndStage,
    InstallNow,
    UpdateConfig {
        github_repo: String,
        periodic_hours: u32,
    },
    Shutdown,
}

pub struct UpdaterHandle {
    cmd_tx: mpsc::Sender<UpdaterCmd>,
    state: Arc<RwLock<UpdateState>>,
    is_live: Arc<AtomicBool>,
}

impl UpdaterHandle {
    pub fn spawn(
        runtime: &tokio::runtime::Handle,
        github_repo: String,
        check_on_startup: bool,
        periodic_hours: u32,
        is_live: Arc<AtomicBool>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(16);
        let state = Arc::new(RwLock::new(UpdateState::Idle));

        let state_c = Arc::clone(&state);
        let live_c = Arc::clone(&is_live);
        runtime.spawn(async move {
            cleanup_stale_rollback_if_upgraded();
            run_updater_task(
                github_repo,
                check_on_startup,
                periodic_hours,
                cmd_rx,
                state_c,
                live_c,
            )
            .await;
        });

        Self {
            cmd_tx,
            state,
            is_live,
        }
    }

    pub fn state(&self) -> UpdateState {
        self.state.read().clone()
    }

    pub fn set_live(&self, live: bool) {
        self.is_live.store(live, Ordering::Relaxed);
    }

    pub fn check_now(&self) {
        let _ = self.cmd_tx.try_send(UpdaterCmd::CheckNow);
    }

    pub fn download_update(&self) {
        let _ = self.cmd_tx.try_send(UpdaterCmd::DownloadAndStage);
    }

    pub fn install_staged(&self) {
        let _ = self.cmd_tx.try_send(UpdaterCmd::InstallNow);
    }

    pub fn update_config(&self, github_repo: String, periodic_hours: u32) {
        let _ = self.cmd_tx.try_send(UpdaterCmd::UpdateConfig {
            github_repo,
            periodic_hours,
        });
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.try_send(UpdaterCmd::Shutdown);
    }
}

async fn run_updater_task(
    mut github_repo: String,
    check_on_startup: bool,
    mut periodic_hours: u32,
    mut cmd_rx: mpsc::Receiver<UpdaterCmd>,
    state: Arc<RwLock<UpdateState>>,
    is_live: Arc<AtomicBool>,
) {
    let mut staged_manifest: Option<ReleaseManifest> = None;
    let mut staged_path: Option<PathBuf> = None;

    if check_on_startup && !github_repo.trim().is_empty() {
        // Non-blocking brief delay after startup so UI initializes smoothly first.
        tokio::time::sleep(Duration::from_secs(3)).await;
        perform_check(&github_repo, &state, &mut staged_manifest).await;
    }

    let mut tick_secs = periodic_hours.max(1) as u64 * 3600;
    let mut periodic = tokio::time::interval(Duration::from_secs(tick_secs));
    periodic.tick().await; // consume initial tick

    loop {
        tokio::select! {
            _ = periodic.tick() => {
                if !github_repo.trim().is_empty() && !is_live.load(Ordering::Relaxed) {
                    perform_check(&github_repo, &state, &mut staged_manifest).await;
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break };
                match cmd {
                    UpdaterCmd::Shutdown => break,
                    UpdaterCmd::UpdateConfig { github_repo: repo, periodic_hours: hrs } => {
                        github_repo = repo;
                        if hrs != periodic_hours {
                            periodic_hours = hrs;
                            tick_secs = periodic_hours.max(1) as u64 * 3600;
                            periodic = tokio::time::interval(Duration::from_secs(tick_secs));
                            periodic.tick().await;
                        }
                    }
                    UpdaterCmd::CheckNow => {
                        perform_check(&github_repo, &state, &mut staged_manifest).await;
                    }
                    UpdaterCmd::DownloadAndStage => {
                        let Some(ref manifest) = staged_manifest else {
                            continue;
                        };
                        match download_and_verify_installer(manifest, &state).await {
                            Ok(path) => {
                                staged_path = Some(path.clone());
                                if is_live.load(Ordering::Relaxed) {
                                    *state.write() = UpdateState::DeferredWhileLive {
                                        version: manifest.version.clone(),
                                        installer_path: path,
                                    };
                                } else {
                                    *state.write() = UpdateState::ReadyToInstall {
                                        version: manifest.version.clone(),
                                        installer_path: path,
                                    };
                                }
                            }
                            Err(err) => {
                                *state.write() = UpdateState::Error(err.to_string());
                            }
                        }
                    }
                    UpdaterCmd::InstallNow => {
                        let (Some(manifest), Some(path)) = (&staged_manifest, &staged_path) else {
                            continue;
                        };
                        if is_live.load(Ordering::Relaxed) {
                            *state.write() = UpdateState::DeferredWhileLive {
                                version: manifest.version.clone(),
                                installer_path: path.clone(),
                            };
                            continue;
                        }
                        match launch_verified_installer(manifest, path) {
                            Ok(()) => {
                                *state.write() = UpdateState::Installing {
                                    version: manifest.version.clone(),
                                };
                            }
                            Err(err) => {
                                *state.write() = UpdateState::Error(err.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn perform_check(
    github_repo: &str,
    state: &Arc<RwLock<UpdateState>>,
    staged_manifest: &mut Option<ReleaseManifest>,
) {
    *state.write() = UpdateState::Checking;
    let pub_key = EMBEDDED_PUBLIC_KEY.unwrap_or("");
    match check_github_release(github_repo, chulives_core::APP_VERSION, pub_key).await {
        Ok(UpdateCheckOutcome::UpToDate) => {
            *staged_manifest = None;
            *state.write() = UpdateState::UpToDate {
                checked_at: chrono::Local::now().format("%H:%M").to_string(),
            };
        }
        Ok(UpdateCheckOutcome::Available(manifest)) => {
            *staged_manifest = Some((*manifest).clone());
            *state.write() = UpdateState::Available {
                manifest: *manifest,
            };
        }
        Err(err) => {
            tracing::warn!(error = %err, repo = %github_repo, "update check failed");
            *state.write() = UpdateState::Error(err.to_string());
        }
    }
}

/// Checks GitHub Releases API `/releases/latest` (non-draft, published releases only),
/// downloads `latest.json`, verifies its Ed25519 signature, and compares SemVer.
pub async fn check_github_release(
    github_repo: &str,
    current_version: &str,
    public_key_b64: &str,
) -> Result<UpdateCheckOutcome, UpdateError> {
    if public_key_b64.trim().is_empty() {
        return Err(UpdateError::PublicKeyMissing);
    }

    let current = Version::parse(current_version.trim_start_matches('v'))
        .map_err(|e| UpdateError::InvalidVersion(e.to_string()))?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("CHULIVES/{current_version}"))
        .build()
        .map_err(|e| UpdateError::Network(e.to_string()))?;

    let api_url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        github_repo.trim()
    );
    let resp = client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| UpdateError::Network(e.to_string()))?;

    if resp.status().as_u16() == 404 {
        // No published release exists yet (e.g. commits exist but release pipeline hasn't published).
        return Ok(UpdateCheckOutcome::UpToDate);
    }
    if !resp.status().is_success() {
        return Err(UpdateError::Network(format!(
            "GitHub API HTTP {}",
            resp.status()
        )));
    }

    let release: GitHubRelease = resp
        .json()
        .await
        .map_err(|e| UpdateError::Network(e.to_string()))?;

    // Never offer draft or prerelease builds from the stable release channel.
    if release.draft || release.prerelease {
        return Ok(UpdateCheckOutcome::UpToDate);
    }

    let Some(manifest_asset) = release.assets.iter().find(|a| a.name == "latest.json") else {
        tracing::debug!(tag = %release.tag_name, "release has no latest.json metadata yet");
        return Ok(UpdateCheckOutcome::UpToDate);
    };

    let manifest_resp = client
        .get(&manifest_asset.browser_download_url)
        .send()
        .await
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    if !manifest_resp.status().is_success() {
        return Err(UpdateError::Network(format!(
            "latest.json HTTP {}",
            manifest_resp.status()
        )));
    }

    let envelope: SignedManifestEnvelope = manifest_resp
        .json()
        .await
        .map_err(|e| UpdateError::Network(e.to_string()))?;

    // Mandatory cryptographic signature check before trusting ANY field in latest.json.
    verify_manifest_signature(&envelope, public_key_b64)?;

    let remote = Version::parse(envelope.manifest.version.trim_start_matches('v'))
        .map_err(|e| UpdateError::InvalidVersion(e.to_string()))?;

    if remote > current {
        Ok(UpdateCheckOutcome::Available(Box::new(envelope.manifest)))
    } else {
        Ok(UpdateCheckOutcome::UpToDate)
    }
}

async fn download_and_verify_installer(
    manifest: &ReleaseManifest,
    state: &Arc<RwLock<UpdateState>>,
) -> Result<PathBuf, UpdateError> {
    if !manifest.installer_url.starts_with("https://") {
        return Err(UpdateError::Network(
            "Recusado: URL de atualização deve usar HTTPS.".into(),
        ));
    }

    let updates_dir = local_data_dir()
        .map_err(|e| UpdateError::Io(std::io::Error::other(e.to_string())))?
        .join("updates");
    fs::create_dir_all(&updates_dir)?;

    let safe_name = Path::new(&manifest.installer_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("CHULIVES-Setup.exe");
    let final_path = updates_dir.join(safe_name);
    let part_path = updates_dir.join(format!("{safe_name}.part"));

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(300))
        .user_agent(format!("CHULIVES/{}", chulives_core::APP_VERSION))
        .build()
        .map_err(|e| UpdateError::Network(e.to_string()))?;

    let resp = client
        .get(&manifest.installer_url)
        .send()
        .await
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(UpdateError::Network(format!(
            "Download HTTP {}",
            resp.status()
        )));
    }

    let total = resp.content_length().unwrap_or(manifest.installer_size);
    let mut downloaded = 0u64;
    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                return Err(UpdateError::Network(e.to_string()));
            }
        };
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        *state.write() = UpdateState::Downloading {
            version: manifest.version.clone(),
            downloaded_bytes: downloaded,
            total_bytes: total,
        };
    }
    file.flush().await?;
    drop(file);

    *state.write() = UpdateState::Verifying {
        version: manifest.version.clone(),
    };

    let actual_sha = compute_sha256_file(&part_path)?;
    let expected_sha = manifest.installer_sha256.trim().to_ascii_lowercase();
    if actual_sha != expected_sha {
        let _ = fs::remove_file(&part_path);
        return Err(UpdateError::HashMismatch {
            expected: expected_sha,
            actual: actual_sha,
        });
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path)?;
    Ok(final_path)
}

/// Records rollback recovery metadata and launches the verified Windows installer.
/// User settings in `%APPDATA%\CHULIVES\` are preserved untouched.
pub fn launch_verified_installer(
    manifest: &ReleaseManifest,
    installer_path: &Path,
) -> Result<(), UpdateError> {
    // Re-verify SHA-256 right before execution (TOCTOU defense).
    let actual_sha = compute_sha256_file(installer_path)?;
    let expected_sha = manifest.installer_sha256.trim().to_ascii_lowercase();
    if actual_sha != expected_sha {
        return Err(UpdateError::HashMismatch {
            expected: expected_sha,
            actual: actual_sha,
        });
    }

    if let Ok(base) = local_data_dir() {
        let updates_dir = base.join("updates");
        let _ = fs::create_dir_all(&updates_dir);
        let current_exe = std::env::current_exe().unwrap_or_default();
        let record = RollbackRecord {
            previous_version: chulives_core::APP_VERSION.to_string(),
            previous_exe: current_exe,
            target_version: manifest.version.clone(),
            installer_path: installer_path.to_path_buf(),
            started_at: chrono::Utc::now().to_rfc3339(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&record) {
            let _ = fs::write(updates_dir.join("rollback.json"), json);
        }
    }

    std::process::Command::new(installer_path)
        .arg("/S")
        .arg("/LAUNCH")
        .spawn()
        .map_err(|e| UpdateError::LaunchFailed(e.to_string()))?;

    Ok(())
}

/// Cleans up staged installer files once the upgraded version boots successfully.
fn cleanup_stale_rollback_if_upgraded() {
    let Ok(base) = local_data_dir() else { return };
    let record_path = base.join("updates").join("rollback.json");
    let Ok(raw) = fs::read_to_string(&record_path) else {
        return;
    };
    if let Ok(rec) = serde_json::from_str::<RollbackRecord>(&raw) {
        if rec.target_version.trim_start_matches('v') == chulives_core::APP_VERSION {
            let _ = fs::remove_file(&rec.installer_path);
            let _ = fs::remove_file(&record_path);
            tracing::info!(
                version = chulives_core::APP_VERSION,
                "upgrade completed cleanly; cleaned staged installer"
            );
        } else {
            tracing::warn!(
                expected = %rec.target_version,
                running = chulives_core::APP_VERSION,
                "detected unfinished previous upgrade; settings preserved and previous build active"
            );
        }
    }
}
