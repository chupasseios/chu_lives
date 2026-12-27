//! Hardware (NVENC, Intel Quick Sync, AMD AMF via Windows Media Foundation DXGI MFTs)
//! and software (OpenH264) H.264 video encoding & decoding pipeline.

pub mod mf_h264;
pub mod sw_h264;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bytes::Bytes;
use chulives_capture::{D3D11Context, GpuVideoFrame};
use chulives_core::config::EncoderPreference;
use crossbeam_channel::{Receiver, Sender, TrySendError};
use parking_lot::RwLock;
use thiserror::Error;

pub use mf_h264::{detect_available_encoders, AvailableEncoderInfo, EncoderBackendKind};
pub use sw_h264::H264VideoDecoder;

#[derive(Debug, Error)]
pub enum EncodeError {
    #[error("Media Foundation error: {0}")]
    MediaFoundation(String),
    #[error("OpenH264 error: {0}")]
    OpenH264(String),
    #[error("no suitable video encoder available")]
    NoEncoder,
    #[error("platform not supported")]
    UnsupportedPlatform,
}

#[derive(Debug, Clone)]
pub struct VideoEncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_bps: u32,
    pub preference: EncoderPreference,
}

/// Encoded H.264 Annex-B access unit ready for WebRTC RTP packetization.
#[derive(Debug, Clone)]
pub struct EncodedVideoPacket {
    pub data: Bytes,
    pub is_keyframe: bool,
    pub width: u32,
    pub height: u32,
    pub duration: Duration,
    pub captured_at: Instant,
    pub encode_latency_ms: f32,
}

/// Decoded remote RGBA8 video frame ready for UI texture upload.
#[derive(Debug, Clone)]
pub struct DecodedVideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub received_at: Instant,
}

pub enum EncoderCommand {
    UpdateBitrate(u32),
    ForceKeyframe,
    UpdatePreference(EncoderPreference),
    Stop,
}

#[derive(Debug, Clone, Default)]
pub struct EncoderRuntimeInfo {
    pub active_name: String,
    pub is_hardware: bool,
    pub backend: Option<EncoderBackendKind>,
    pub width: u32,
    pub height: u32,
    pub target_bitrate_bps: u32,
}

/// Dedicated background encode pipeline reading `GpuVideoFrame` from a bounded channel
/// and emitting H.264 Annex-B `EncodedVideoPacket` into a bounded output channel.
pub struct VideoEncoderPipeline {
    cmd_tx: Sender<EncoderCommand>,
    packet_rx: Receiver<EncodedVideoPacket>,
    runtime_info: Arc<RwLock<EncoderRuntimeInfo>>,
    stop_flag: Arc<AtomicBool>,
    frames_encoded: Arc<AtomicU64>,
    frames_dropped: Arc<AtomicU64>,
    last_latency_bits: Arc<AtomicU32>,
    worker: Option<JoinHandle<()>>,
}

impl VideoEncoderPipeline {
    pub fn start(
        d3d: Arc<D3D11Context>,
        config: VideoEncoderConfig,
        frame_rx: Receiver<GpuVideoFrame>,
    ) -> Result<Self, EncodeError> {
        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded(32);
        // Tight bounded queue (4 encoded frames) prevents RAM growth when network stalls.
        let (packet_tx, packet_rx) = crossbeam_channel::bounded(4);

        let runtime_info = Arc::new(RwLock::new(EncoderRuntimeInfo {
            active_name: "Inicializando...".into(),
            is_hardware: false,
            backend: None,
            width: config.width,
            height: config.height,
            target_bitrate_bps: config.bitrate_bps,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let frames_encoded = Arc::new(AtomicU64::new(0));
        let frames_dropped = Arc::new(AtomicU64::new(0));
        let last_latency_bits = Arc::new(AtomicU32::new(0));

        let info_c = Arc::clone(&runtime_info);
        let stop_c = Arc::clone(&stop_flag);
        let enc_c = Arc::clone(&frames_encoded);
        let drop_c = Arc::clone(&frames_dropped);
        let lat_c = Arc::clone(&last_latency_bits);

        let worker = std::thread::Builder::new()
            .name("chulives-video-enc".into())
            .spawn(move || {
                run_encode_loop(
                    d3d, config, frame_rx, cmd_rx, packet_tx, info_c, stop_c, enc_c, drop_c, lat_c,
                );
            })
            .map_err(|e| EncodeError::MediaFoundation(format!("spawn encode thread: {e}")))?;

        Ok(Self {
            cmd_tx,
            packet_rx,
            runtime_info,
            stop_flag,
            frames_encoded,
            frames_dropped,
            last_latency_bits,
            worker: Some(worker),
        })
    }

    pub fn packet_receiver(&self) -> Receiver<EncodedVideoPacket> {
        self.packet_rx.clone()
    }

    pub fn force_keyframe(&self) {
        let _ = self.cmd_tx.try_send(EncoderCommand::ForceKeyframe);
    }

    pub fn set_bitrate_bps(&self, bps: u32) {
        let _ = self.cmd_tx.try_send(EncoderCommand::UpdateBitrate(bps));
    }

    pub fn set_preference(&self, pref: EncoderPreference) {
        let _ = self.cmd_tx.try_send(EncoderCommand::UpdatePreference(pref));
    }

    pub fn runtime_info(&self) -> EncoderRuntimeInfo {
        self.runtime_info.read().clone()
    }

    pub fn frames_encoded(&self) -> u64 {
        self.frames_encoded.load(Ordering::Relaxed)
    }

    pub fn frames_dropped(&self) -> u64 {
        self.frames_dropped.load(Ordering::Relaxed)
    }

    pub fn last_latency_ms(&self) -> f32 {
        f32::from_bits(self.last_latency_bits.load(Ordering::Relaxed))
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.try_send(EncoderCommand::Stop);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for VideoEncoderPipeline {
    fn drop(&mut self) {
        self.stop();
    }
}

enum ActiveEncoder {
    #[cfg(windows)]
    HardwareMf(mf_h264::MfHardwareH264Encoder),
    SoftwareOpenH264(Box<sw_h264::OpenH264SoftwareEncoder>),
}

impl ActiveEncoder {
    fn open(d3d: &Arc<D3D11Context>, cfg: &VideoEncoderConfig) -> Result<Self, EncodeError> {
        #[cfg(windows)]
        if cfg.preference != EncoderPreference::Software {
            match mf_h264::MfHardwareH264Encoder::new(
                Arc::clone(d3d),
                cfg.width,
                cfg.height,
                cfg.fps,
                cfg.bitrate_bps,
            ) {
                Ok(hw) => {
                    tracing::info!(
                        encoder = %hw.friendly_name(),
                        backend = ?hw.backend_kind(),
                        width = cfg.width,
                        height = cfg.height,
                        fps = cfg.fps,
                        bitrate_bps = cfg.bitrate_bps,
                        "activated hardware H.264 Media Foundation encoder (DXGI zero-copy)"
                    );
                    return Ok(ActiveEncoder::HardwareMf(hw));
                }
                Err(err) => {
                    if cfg.preference == EncoderPreference::HardwareOnly {
                        tracing::error!(error = %err, "hardware-only encoder failed; falling back to OpenH264 to avoid black stream");
                    } else {
                        tracing::warn!(error = %err, "hardware H.264 MFT unavailable; using OpenH264 software fallback");
                    }
                }
            }
        }

        let sw = sw_h264::OpenH264SoftwareEncoder::new(
            Arc::clone(d3d),
            cfg.width,
            cfg.height,
            cfg.fps,
            cfg.bitrate_bps,
        )?;
        tracing::info!(
            width = cfg.width,
            height = cfg.height,
            fps = cfg.fps,
            bitrate_bps = cfg.bitrate_bps,
            "activated OpenH264 software encoder"
        );
        Ok(ActiveEncoder::SoftwareOpenH264(Box::new(sw)))
    }

    fn info(&self) -> (String, bool, EncoderBackendKind) {
        match self {
            #[cfg(windows)]
            ActiveEncoder::HardwareMf(hw) => {
                (hw.friendly_name().to_string(), true, hw.backend_kind())
            }
            ActiveEncoder::SoftwareOpenH264(_) => (
                "OpenH264 (CPU Software)".to_string(),
                false,
                EncoderBackendKind::SoftwareOpenH264,
            ),
        }
    }

    fn is_hardware(&self) -> bool {
        match self {
            #[cfg(windows)]
            ActiveEncoder::HardwareMf(_) => true,
            ActiveEncoder::SoftwareOpenH264(_) => false,
        }
    }

    fn set_bitrate(&mut self, bps: u32) {
        match self {
            #[cfg(windows)]
            ActiveEncoder::HardwareMf(hw) => hw.set_bitrate_bps(bps),
            ActiveEncoder::SoftwareOpenH264(sw) => sw.set_bitrate_bps(bps),
        }
    }

    fn force_keyframe(&mut self) {
        match self {
            #[cfg(windows)]
            ActiveEncoder::HardwareMf(hw) => hw.force_keyframe(),
            ActiveEncoder::SoftwareOpenH264(sw) => sw.force_keyframe(),
        }
    }

    fn encode(&mut self, frame: &GpuVideoFrame) -> Result<Option<(Bytes, bool)>, EncodeError> {
        match self {
            #[cfg(windows)]
            ActiveEncoder::HardwareMf(hw) => hw.encode_frame(frame),
            ActiveEncoder::SoftwareOpenH264(sw) => sw.encode_frame(frame),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_encode_loop(
    d3d: Arc<D3D11Context>,
    mut cfg: VideoEncoderConfig,
    frame_rx: Receiver<GpuVideoFrame>,
    cmd_rx: Receiver<EncoderCommand>,
    packet_tx: Sender<EncodedVideoPacket>,
    runtime_info: Arc<RwLock<EncoderRuntimeInfo>>,
    stop_flag: Arc<AtomicBool>,
    frames_encoded: Arc<AtomicU64>,
    frames_dropped: Arc<AtomicU64>,
    last_latency_bits: Arc<AtomicU32>,
) {
    let mut encoder: Option<ActiveEncoder> = None;
    let mut hw_consecutive_errors = 0u32;
    let mut pending_keyframe = true;

    while !stop_flag.load(Ordering::Relaxed) {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                EncoderCommand::Stop => {
                    stop_flag.store(true, Ordering::SeqCst);
                    break;
                }
                EncoderCommand::ForceKeyframe => {
                    pending_keyframe = true;
                    if let Some(ref mut enc) = encoder {
                        enc.force_keyframe();
                    }
                }
                EncoderCommand::UpdateBitrate(bps) => {
                    let clamped = bps.clamp(300_000, 20_000_000);
                    cfg.bitrate_bps = clamped;
                    runtime_info.write().target_bitrate_bps = clamped;
                    if let Some(ref mut enc) = encoder {
                        enc.set_bitrate(clamped);
                    }
                }
                EncoderCommand::UpdatePreference(pref) => {
                    if pref != cfg.preference {
                        cfg.preference = pref;
                        encoder = None; // Reopen on next frame with new backend preference.
                        pending_keyframe = true;
                    }
                }
            }
        }
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }

        let frame = match frame_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(f) => f,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        };

        // Reconfigure encoder cleanly when source dimensions change (e.g. window resize / hot-swap).
        if encoder.is_none() || frame.width != cfg.width || frame.height != cfg.height {
            cfg.width = frame.width;
            cfg.height = frame.height;
            encoder = None;
            match ActiveEncoder::open(&d3d, &cfg) {
                Ok(enc) => {
                    let (name, is_hw, kind) = enc.info();
                    let mut info = runtime_info.write();
                    info.active_name = name;
                    info.is_hardware = is_hw;
                    info.backend = Some(kind);
                    info.width = cfg.width;
                    info.height = cfg.height;
                    info.target_bitrate_bps = cfg.bitrate_bps;
                    encoder = Some(enc);
                    pending_keyframe = true;
                    hw_consecutive_errors = 0;
                }
                Err(err) => {
                    tracing::error!(error = %err, "failed to initialize any H.264 encoder");
                    frames_dropped.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
        }

        let Some(ref mut enc) = encoder else {
            continue;
        };

        if pending_keyframe {
            enc.force_keyframe();
            pending_keyframe = false;
        }

        let encode_start = Instant::now();
        match enc.encode(&frame) {
            Ok(Some((data, is_keyframe))) => {
                hw_consecutive_errors = 0;
                let latency_ms = encode_start.elapsed().as_secs_f32() * 1000.0;
                last_latency_bits.store(latency_ms.to_bits(), Ordering::Relaxed);
                frames_encoded.fetch_add(1, Ordering::Relaxed);

                let pkt = EncodedVideoPacket {
                    data,
                    is_keyframe,
                    width: frame.width,
                    height: frame.height,
                    duration: Duration::from_secs_f64(1.0 / cfg.fps.max(1) as f64),
                    captured_at: frame.captured_at,
                    encode_latency_ms: latency_ms,
                };
                if let Err(TrySendError::Full(_)) = packet_tx.try_send(pkt) {
                    frames_dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
            Ok(None) => {
                // Encoder warming up / buffering 1 frame.
            }
            Err(err) => {
                frames_dropped.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(error = %err, "frame encode error");
                if enc.is_hardware() {
                    hw_consecutive_errors += 1;
                    if hw_consecutive_errors >= 5 {
                        tracing::warn!("hardware MFT failed 5 times consecutively; falling back to OpenH264 software");
                        cfg.preference = EncoderPreference::Software;
                        encoder = None;
                        pending_keyframe = true;
                    }
                }
            }
        }
    }
}

/// Checks if an Annex-B H.264 byte stream contains an IDR slice (NAL type 5) or SPS (NAL type 7).
pub fn is_h264_keyframe(annex_b: &[u8]) -> bool {
    let mut i = 0;
    while i + 4 < annex_b.len() {
        let start_len = if annex_b[i] == 0 && annex_b[i + 1] == 0 && annex_b[i + 2] == 1 {
            3
        } else if annex_b[i] == 0
            && annex_b[i + 1] == 0
            && annex_b[i + 2] == 0
            && annex_b[i + 3] == 1
        {
            4
        } else {
            i += 1;
            continue;
        };
        let nal_idx = i + start_len;
        if nal_idx < annex_b.len() {
            let nal_type = annex_b[nal_idx] & 0x1F;
            if nal_type == 5 || nal_type == 7 {
                return true;
            }
        }
        i = nal_idx + 1;
    }
    false
}
