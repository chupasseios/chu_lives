//! Runtime telemetry and streaming metrics shared across capture, audio,
//! encode, transport, and UI modules.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StreamLifecycleState {
    #[default]
    Idle,
    Preparing,
    Live,
    Reconnecting,
    Error,
}

impl StreamLifecycleState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Pronto",
            Self::Preparing => "Preparando",
            Self::Live => "Ao vivo",
            Self::Reconnecting => "Reconectando",
            Self::Error => "Erro",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StreamMetricsSnapshot {
    pub state: StreamLifecycleState,
    pub connected_secs: u64,
    pub video_width: u32,
    pub video_height: u32,
    pub capture_fps: f32,
    pub encoded_fps: f32,
    pub effective_bitrate_bps: u64,
    pub target_bitrate_bps: u64,
    pub frames_captured: u64,
    pub frames_encoded: u64,
    pub frames_dropped_capture: u64,
    pub frames_dropped_encode: u64,
    pub frames_dropped_network: u64,
    pub encode_latency_ms: f32,
    pub rtt_ms: f32,
    pub packet_loss_pct: f32,
    pub encoder_name: String,
    pub is_hardware_encoder: bool,
    pub audio_mode_detail: String,
    pub desktop_peak: f32,
    pub mic_peak: f32,
    pub master_peak: f32,
    pub clipped_samples: u64,
    pub last_error: Option<String>,
}

impl StreamMetricsSnapshot {
    pub fn total_dropped_frames(&self) -> u64 {
        self.frames_dropped_capture + self.frames_dropped_encode + self.frames_dropped_network
    }

    pub fn formatted_bitrate(&self) -> String {
        format_bitrate(self.effective_bitrate_bps)
    }

    pub fn formatted_duration(&self) -> String {
        let s = self.connected_secs;
        let h = s / 3600;
        let m = (s % 3600) / 60;
        let sec = s % 60;
        if h > 0 {
            format!("{h:02}:{m:02}:{sec:02}")
        } else {
            format!("{m:02}:{sec:02}")
        }
    }
}

pub fn format_bitrate(bps: u64) -> String {
    if bps == 0 {
        return "0 kbps".into();
    }
    if bps >= 1_000_000 {
        format!("{:.1} Mbps", bps as f64 / 1_000_000.0)
    } else {
        format!("{} kbps", bps / 1_000)
    }
}

/// Lock-free atomic audio VU meter bank shared between real-time audio threads and UI.
#[derive(Debug, Default)]
pub struct AudioMeters {
    desktop_peak_bits: AtomicU32,
    mic_peak_bits: AtomicU32,
    master_peak_bits: AtomicU32,
    clipped_samples: AtomicU64,
    mic_active: AtomicBool,
    desktop_active: AtomicBool,
}

impl AudioMeters {
    pub fn set_desktop_peak(&self, peak: f32) {
        self.desktop_peak_bits
            .store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_mic_peak(&self, peak: f32) {
        self.mic_peak_bits
            .store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_master_peak(&self, peak: f32) {
        self.master_peak_bits
            .store(peak.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn add_clipped(&self, count: u64) {
        if count > 0 {
            self.clipped_samples.fetch_add(count, Ordering::Relaxed);
        }
    }

    pub fn set_desktop_active(&self, active: bool) {
        self.desktop_active.store(active, Ordering::Relaxed);
    }

    pub fn set_mic_active(&self, active: bool) {
        self.mic_active.store(active, Ordering::Relaxed);
    }

    pub fn desktop_peak(&self) -> f32 {
        f32::from_bits(self.desktop_peak_bits.load(Ordering::Relaxed))
    }

    pub fn mic_peak(&self) -> f32 {
        f32::from_bits(self.mic_peak_bits.load(Ordering::Relaxed))
    }

    pub fn master_peak(&self) -> f32 {
        f32::from_bits(self.master_peak_bits.load(Ordering::Relaxed))
    }

    pub fn clipped_samples(&self) -> u64 {
        self.clipped_samples.load(Ordering::Relaxed)
    }

    pub fn reset(&self) {
        self.set_desktop_peak(0.0);
        self.set_mic_peak(0.0);
        self.set_master_peak(0.0);
        self.clipped_samples.store(0, Ordering::Relaxed);
        self.set_desktop_active(false);
        self.set_mic_active(false);
    }
}

/// Sliding-window bitrate/FPS calculator for accurate effective rate display.
pub struct RateMeter {
    window_start: Instant,
    bytes: u64,
    frames: u64,
    last_bps: u64,
    last_fps: f32,
}

impl Default for RateMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateMeter {
    pub fn new() -> Self {
        Self {
            window_start: Instant::now(),
            bytes: 0,
            frames: 0,
            last_bps: 0,
            last_fps: 0.0,
        }
    }

    pub fn record(&mut self, bytes: u64, frames: u64) {
        self.bytes += bytes;
        self.frames += frames;
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if elapsed >= 0.5 {
            self.last_bps = ((self.bytes as f64 * 8.0) / elapsed).round() as u64;
            self.last_fps = (self.frames as f64 / elapsed) as f32;
            self.bytes = 0;
            self.frames = 0;
            self.window_start = Instant::now();
        }
    }

    pub fn bps(&self) -> u64 {
        self.last_bps
    }

    pub fn fps(&self) -> f32 {
        self.last_fps
    }

    pub fn reset(&mut self) {
        self.window_start = Instant::now();
        self.bytes = 0;
        self.frames = 0;
        self.last_bps = 0;
        self.last_fps = 0.0;
    }
}
