//! Native Windows screen & window capture using Windows Graphics Capture (WGC)
//! and Direct3D 11 with GPU-side scaling, BGRA->NV12 conversion, and bounded
//! frame delivery.

pub mod d3d11;
pub mod enumerate;
pub mod gpu_processor;
pub mod wgc;

use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use d3d11::{D3D11Context, GpuVendor};
pub use enumerate::{
    enable_per_monitor_dpi_awareness, enumerate_monitors, enumerate_windows, MonitorInfo,
    WindowInfo,
};
pub use gpu_processor::{GpuColorProcessor, PreviewReadback};
pub use wgc::{CaptureCommand, CaptureEvent, CaptureSession};

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("Windows Graphics Capture requires Windows 10 1803 (Build 17134) or newer")]
    UnsupportedWindowsVersion,
    #[error("Direct3D 11 initialization failed: {0}")]
    D3D11(String),
    #[error("Windows Graphics Capture failed: {0}")]
    Wgc(String),
    #[error("capture source not found or closed: {0}")]
    SourceUnavailable(String),
    #[error("platform not supported")]
    UnsupportedPlatform,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureSource {
    Monitor {
        /// Raw `HMONITOR` handle stored as `isize`.
        hmonitor: isize,
        name: String,
        width: u32,
        height: u32,
        dpi_percent: u32,
        is_primary: bool,
    },
    Window {
        /// Raw `HWND` handle stored as `isize`.
        hwnd: isize,
        title: String,
        exe_name: String,
        pid: u32,
        width: u32,
        height: u32,
        is_minimized: bool,
    },
}

impl CaptureSource {
    pub fn display_label(&self) -> String {
        match self {
            CaptureSource::Monitor {
                name,
                width,
                height,
                is_primary,
                ..
            } => {
                if *is_primary {
                    format!("{name} (Principal · {width}×{height})")
                } else {
                    format!("{name} ({width}×{height})")
                }
            }
            CaptureSource::Window {
                title,
                exe_name,
                is_minimized,
                ..
            } => {
                if *is_minimized {
                    format!("{title} [{exe_name}] (Minimizada)")
                } else {
                    format!("{title} [{exe_name}]")
                }
            }
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            CaptureSource::Monitor { width, height, .. }
            | CaptureSource::Window { width, height, .. } => (*width, *height),
        }
    }

    pub fn window_pid(&self) -> Option<u32> {
        match self {
            CaptureSource::Window { pid, .. } => Some(*pid),
            CaptureSource::Monitor { .. } => None,
        }
    }

    pub fn window_exe(&self) -> Option<&str> {
        match self {
            CaptureSource::Window { exe_name, .. } => Some(exe_name.as_str()),
            CaptureSource::Monitor { .. } => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    pub source: CaptureSource,
    /// Maximum short-side resolution cap (`None` = native source size).
    pub max_short_side: Option<u32>,
    pub target_fps: u32,
    pub capture_cursor: bool,
    /// Maximum width for the downscaled UI preview image (default 640).
    pub preview_max_width: u32,
    /// Preview frame cadence cap in FPS (default 20 to keep UI overhead minimal).
    pub preview_fps: u32,
}

impl CaptureConfig {
    pub fn compute_output_size(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        let src_w = src_w.max(2);
        let src_h = src_h.max(2);
        let Some(cap_short) = self.max_short_side else {
            return ((src_w & !1).max(2), (src_h & !1).max(2));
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
        let w = ((src_w as f64 * scale).round() as u32).max(16) & !1;
        let h = ((src_h as f64 * scale).round() as u32).max(16) & !1;
        (w.max(2), h.max(2))
    }
}

/// A captured GPU video frame kept in VRAM as an NV12 `ID3D11Texture2D` (zero CPU copy
/// for hardware encoders), paired with the shared `D3D11Context`.
#[cfg(windows)]
#[derive(Clone)]
pub struct GpuVideoFrame {
    pub d3d: Arc<D3D11Context>,
    /// NV12 texture in VRAM (`DXGI_FORMAT_NV12`) ready for hardware MFT input.
    pub nv12_texture: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D,
    /// Original BGRA texture in VRAM (useful for software fallback or GPU inspection).
    pub bgra_texture: Option<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D>,
    pub width: u32,
    pub height: u32,
    /// Monotonic capture timestamp in 100-nanosecond ticks (Media Foundation convention).
    pub timestamp_100ns: i64,
    pub captured_at: Instant,
    pub sequence: u64,
}

#[cfg(not(windows))]
#[derive(Clone)]
pub struct GpuVideoFrame {
    pub width: u32,
    pub height: u32,
    pub timestamp_100ns: i64,
    pub captured_at: Instant,
    pub sequence: u64,
}

/// Downscaled RGBA8 frame delivered on a bounded channel for UI preview and thumbnails.
#[derive(Clone)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub captured_at: Instant,
}
