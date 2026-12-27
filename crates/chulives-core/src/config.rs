//! Persistent user settings stored in `%APPDATA%\CHULIVES\config.json`.
//! Sensitive values (room PINs, auth tokens) are NOT stored here; they use
//! Windows DPAPI via [`crate::secrets`].

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to resolve application data directory")]
    NoDataDir,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ResolutionPreset {
    Native,
    P1440,
    P1080,
    #[default]
    P720,
    P540,
}

impl ResolutionPreset {
    pub const ALL: [ResolutionPreset; 5] = [
        ResolutionPreset::Native,
        ResolutionPreset::P1440,
        ResolutionPreset::P1080,
        ResolutionPreset::P720,
        ResolutionPreset::P540,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "Nativa",
            Self::P1440 => "1440p",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P540 => "540p",
        }
    }

    pub fn max_short_side(self) -> Option<u32> {
        match self {
            Self::Native => None,
            Self::P1440 => Some(1440),
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P540 => Some(540),
        }
    }

    /// Computes even target dimensions preserving aspect ratio without upscaling.
    pub fn clamp_dimensions(self, src_w: u32, src_h: u32) -> (u32, u32) {
        if src_w == 0 || src_h == 0 {
            return (1280, 720);
        }
        let Some(cap_short) = self.max_short_side() else {
            return (even(src_w), even(src_h));
        };
        let cap_long = (cap_short as f64 * 16.0 / 9.0).round() as u32;
        let (max_w, max_h) = if src_h > src_w {
            (cap_short, cap_long)
        } else {
            (cap_long, cap_short)
        };
        let scale = (max_w as f64 / src_w as f64)
            .min(max_h as f64 / src_h as f64)
            .min(1.0);
        let out_w = ((src_w as f64 * scale).round() as u32).max(16);
        let out_h = ((src_h as f64 * scale).round() as u32).max(16);
        (even(out_w), even(out_h))
    }
}

fn even(v: u32) -> u32 {
    (v & !1).max(2)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum QualityPreset {
    /// 30 fps balanced (matches reference `auto`)
    #[default]
    Auto,
    /// 60 fps motion (matches reference `fluido`)
    Fluido,
    /// 15 fps high-detail text/code (matches reference `nitido`)
    Nitido,
}

impl QualityPreset {
    pub const ALL: [QualityPreset; 3] = [Self::Auto, Self::Fluido, Self::Nitido];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (30 FPS)",
            Self::Fluido => "Fluido (60 FPS)",
            Self::Nitido => "Nítido (15 FPS)",
        }
    }

    pub fn default_fps(self) -> u32 {
        match self {
            Self::Auto => 30,
            Self::Fluido => 60,
            Self::Nitido => 15,
        }
    }

    /// Reference upload budget in bits/s at 1920x1080 (matches `screenCapture.ts`).
    pub fn reference_bitrate_bps(self) -> u32 {
        match self {
            Self::Auto => 6_000_000,
            Self::Fluido => 10_000_000,
            Self::Nitido => 3_000_000,
        }
    }

    /// Computes upload budget scaled by pixel area (matching `uploadBudget()` in `screenCapture.ts`).
    pub fn upload_budget_bps(self, width: u32, height: u32) -> u32 {
        let pixels = (width as f64 * height as f64).max(1.0);
        let reference = 1920.0 * 1080.0;
        let scaled = (self.reference_bitrate_bps() as f64 * (pixels / reference)).round() as u32;
        scaled.clamp(600_000, 20_000_000)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EncoderPreference {
    #[default]
    Auto,
    HardwareOnly,
    Software,
}

impl EncoderPreference {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automático (GPU preferencial)",
            Self::HardwareOnly => "Hardware (NVENC / QSV / AMF)",
            Self::Software => "Software (CPU)",
        }
    }
}

/// Core audio routing mode (Section 5 of specification).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AudioCaptureMode {
    /// No desktop/application audio captured.
    Off,
    /// Mode A: capture ONLY a single selected application (including child/sibling processes).
    SingleApp,
    /// Mode B: capture system audio while excluding 0, 1, or N selected applications
    /// WITHOUT muting them locally in Windows.
    #[default]
    SystemWithExclusions,
}

impl AudioCaptureMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Sem áudio do sistema",
            Self::SingleApp => "Modo A — Somente um aplicativo",
            Self::SystemWithExclusions => "Modo B — Sistema com exclusões",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub mode: AudioCaptureMode,
    /// Follow the currently captured window's application automatically in Mode A.
    pub follow_captured_window: bool,
    /// Explicit executable name (lowercase, e.g., `valorant-win64-shipping.exe`) for Mode A.
    pub target_app_exe: Option<String>,
    /// Excluded application executable names (lowercase, e.g., `discord.exe`, `spotify.exe`) for Mode B.
    pub excluded_apps: Vec<String>,
    /// Selected Windows render endpoint ID (`None` = system default output).
    pub output_device_id: Option<String>,
    /// Selected Windows capture endpoint ID (`None` = system default microphone).
    pub mic_device_id: Option<String>,
    /// Whether microphone is mixed into the broadcast / voice channel.
    pub mic_enabled: bool,
    pub mic_muted: bool,
    pub mic_volume: f32,
    pub desktop_muted: bool,
    pub desktop_volume: f32,
    pub master_volume: f32,
    pub deafened: bool,
    pub opus_bitrate_kbps: u32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            mode: AudioCaptureMode::SystemWithExclusions,
            follow_captured_window: true,
            target_app_exe: None,
            excluded_apps: vec!["discord.exe".into()],
            output_device_id: None,
            mic_device_id: None,
            mic_enabled: false,
            mic_muted: false,
            mic_volume: 1.0,
            desktop_muted: false,
            desktop_volume: 1.0,
            master_volume: 1.0,
            deafened: false,
            opus_bitrate_kbps: 128,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoSettings {
    pub resolution: ResolutionPreset,
    pub quality: QualityPreset,
    /// Optional explicit FPS override (`None` = follow quality preset).
    pub fps_override: Option<u32>,
    /// Optional explicit bitrate cap in kbps (`0` = automatic from quality+resolution).
    pub bitrate_kbps_override: u32,
    /// Optional total upload limit in bps (`0` = unlimited).
    pub upload_limit_bps: u32,
    pub capture_cursor: bool,
    pub encoder_preference: EncoderPreference,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            resolution: ResolutionPreset::P720,
            quality: QualityPreset::Auto,
            fps_override: None,
            bitrate_kbps_override: 0,
            upload_limit_bps: 0,
            capture_cursor: true,
            encoder_preference: EncoderPreference::Auto,
        }
    }
}

impl VideoSettings {
    pub fn effective_fps(&self) -> u32 {
        self.fps_override
            .unwrap_or_else(|| self.quality.default_fps())
            .clamp(5, 60)
    }

    pub fn effective_bitrate_bps(&self, width: u32, height: u32) -> u32 {
        let base = if self.bitrate_kbps_override > 0 {
            self.bitrate_kbps_override.saturating_mul(1000)
        } else {
            self.quality.upload_budget_bps(width, height)
        };
        if self.upload_limit_bps > 0 {
            base.min(self.upload_limit_bps)
        } else {
            base
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdaterSettings {
    /// GitHub repository in `owner/repo` format used for Releases polling.
    pub github_repo: String,
    pub check_on_startup: bool,
    pub periodic_check_hours: u32,
}

impl Default for UpdaterSettings {
    fn default() -> Self {
        Self {
            github_repo: option_env!("CHULIVES_GITHUB_REPO")
                .unwrap_or("chupasseios/chu_lives")
                .to_string(),
            check_on_startup: true,
            periodic_check_hours: 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub server_url: String,
    pub nickname: String,
    pub last_room_code: String,
    pub chat_open: bool,
    pub video: VideoSettings,
    pub audio: AudioSettings,
    pub updater: UpdaterSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            server_url: crate::DEFAULT_SERVER_URL.to_string(),
            nickname: String::new(),
            last_room_code: String::new(),
            chat_open: true,
            video: VideoSettings::default(),
            audio: AudioSettings::default(),
            updater: UpdaterSettings::default(),
        }
    }
}

/// Returns `%APPDATA%\CHULIVES` (roaming config directory preserved across updates).
pub fn config_dir() -> Result<PathBuf, ConfigError> {
    let dirs = ProjectDirs::from("com", "chulives", "CHULIVES").ok_or(ConfigError::NoDataDir)?;
    let path = dirs.config_dir().to_path_buf();
    fs::create_dir_all(&path)?;
    Ok(path)
}

/// Returns `%LOCALAPPDATA%\CHULIVES` (logs, staged update downloads, cache).
pub fn local_data_dir() -> Result<PathBuf, ConfigError> {
    let dirs = ProjectDirs::from("com", "chulives", "CHULIVES").ok_or(ConfigError::NoDataDir)?;
    let path = dirs.data_local_dir().to_path_buf();
    fs::create_dir_all(&path)?;
    Ok(path)
}

impl AppSettings {
    pub fn default_path() -> Result<PathBuf, ConfigError> {
        Ok(config_dir()?.join("config.json"))
    }

    pub fn load_or_default() -> Self {
        match Self::default_path().and_then(|p| Self::load_from(&p)) {
            Ok(settings) => settings,
            Err(err) => {
                tracing::debug!(error = %err, "using default settings");
                Self::default()
            }
        }
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        let parsed: Self = serde_json::from_str(&raw)?;
        Ok(parsed)
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        let path = Self::default_path()?;
        self.save_to(&path)
    }

    /// Atomic save: write temp file in same folder and rename so crashes never corrupt config.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, payload)?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_clamp_never_upscales_and_stays_even() {
        assert_eq!(
            ResolutionPreset::P720.clamp_dimensions(1920, 1080),
            (1280, 720)
        );
        assert_eq!(
            ResolutionPreset::P1080.clamp_dimensions(1280, 720),
            (1280, 720)
        );
        assert_eq!(
            ResolutionPreset::P720.clamp_dimensions(2560, 1440),
            (1280, 720)
        );
        assert_eq!(
            ResolutionPreset::P720.clamp_dimensions(1080, 1920),
            (720, 1280)
        );
        assert_eq!(
            ResolutionPreset::Native.clamp_dimensions(1921, 1081),
            (1920, 1080)
        );
    }

    #[test]
    fn upload_budget_matches_reference_scaling() {
        assert_eq!(QualityPreset::Auto.upload_budget_bps(1920, 1080), 6_000_000);
        // 720p is 4/9 of 1080p pixels -> ~2.67 Mbps
        let b720 = QualityPreset::Auto.upload_budget_bps(1280, 720);
        assert!((2_600_000..=2_700_000).contains(&b720), "got {b720}");
        assert_eq!(
            QualityPreset::Fluido.upload_budget_bps(1920, 1080),
            10_000_000
        );
    }

    #[test]
    fn config_round_trip() {
        let dir = std::env::temp_dir().join(format!("chulives_cfg_test_{}", std::process::id()));
        let path = dir.join("config.json");
        let mut settings = AppSettings {
            nickname: "Tester".into(),
            ..Default::default()
        };
        settings.audio.excluded_apps = vec!["discord.exe".into(), "spotify.exe".into()];
        settings.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(&path).unwrap();
        assert_eq!(loaded.nickname, "Tester");
        assert_eq!(loaded.audio.excluded_apps.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
