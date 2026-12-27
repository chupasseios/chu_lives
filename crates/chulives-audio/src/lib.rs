//! Native Windows WASAPI audio engine supporting:
//! - Mode A: Single-application capture (with multi-process tree & sibling resolution)
//! - Mode B: System audio with per-app exclusions (native single-root exclude + dynamic
//!   multi-app include-tree mixing, NEVER muting apps locally in Windows)
//! - Mode C: Independent microphone capture, output device selection, sample-rate conversion,
//!   soft-clipping real-time 48 kHz stereo mixer, lock-free VU meters, device hot-plug recovery,
//!   Opus encoding/decoding (`mousiki`), and remote stream playback.

pub mod devices;
pub mod engine;
pub mod mixer;
pub mod opus_codec;
pub mod resampler;
pub mod wasapi;

use std::time::Instant;

use bytes::Bytes;
use thiserror::Error;

pub use devices::{
    enumerate_audio_apps, enumerate_capture_devices, enumerate_render_devices, AudioAppInfo,
    AudioDeviceInfo, DeviceEvent, DeviceNotificationWatcher, ProcessTree,
};
pub use engine::{AudioCommand, AudioEngine, AudioEngineStatus, AudioRoutingStrategy};
pub use opus_codec::{OpusAudioDecoder, OpusAudioEncoder};
pub use wasapi::WasapiPlayer;

/// Canonical internal mixing & WebRTC Opus sample rate (48 kHz).
pub const MIXER_SAMPLE_RATE: u32 = 48_000;
/// Canonical internal stereo channel count.
pub const MIXER_CHANNELS: usize = 2;
/// 20 ms Opus frame duration at 48 kHz = 960 frames per channel.
pub const OPUS_FRAME_SAMPLES: usize = 960;
/// Interleaved stereo floats per 20 ms frame (960 * 2).
pub const OPUS_FRAME_FLOATS: usize = OPUS_FRAME_SAMPLES * MIXER_CHANNELS;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("Windows WASAPI process loopback requires Windows 10 build 20348 / Windows 11 21H2+")]
    ProcessLoopbackUnsupported,
    #[error("WASAPI error: {0}")]
    Wasapi(String),
    #[error("Opus codec error: {0}")]
    Opus(String),
    #[error("audio device unavailable or disconnected: {0}")]
    DeviceLost(String),
    #[error("platform not supported")]
    UnsupportedPlatform,
}

/// Encoded 20 ms Opus packet emitted by the real-time mixer for WebRTC transmission.
#[derive(Debug, Clone)]
pub struct EncodedAudioPacket {
    pub data: Bytes,
    /// Duration in milliseconds (20 ms).
    pub duration_ms: u32,
    /// Monotonic RTP timestamp increment (960 samples @ 48 kHz).
    pub rtp_samples: u32,
    pub captured_at: Instant,
    /// `true` if this packet contains mixed desktop/app audio + mic (screen share audio);
    /// `false` if this packet is microphone-only (voice track).
    pub is_screen_mix: bool,
}
