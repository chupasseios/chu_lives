//! Real-time 48 kHz stereo audio mixer with lock-free bounded SPSC inputs,
//! smooth gain ramping, soft-clipping prevention, lock-free VU meters, and
//! Opus encoding on a precise 20 ms cadence.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bytes::Bytes;
use chulives_core::metrics::AudioMeters;
use crossbeam_channel::{Receiver, Sender, TrySendError};
use ringbuf::traits::{Consumer, Observer};
use ringbuf::HeapCons;

use crate::opus_codec::OpusAudioEncoder;
use crate::resampler::soft_limit;
use crate::{AudioError, EncodedAudioPacket, OPUS_FRAME_FLOATS, OPUS_FRAME_SAMPLES};

/// Maximum buffered stereo floats per source before dropping excess stale latency (~80 ms).
const MAX_SOURCE_LATENCY_FLOATS: usize = OPUS_FRAME_FLOATS * 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusRole {
    Desktop,
    Microphone,
}

pub struct MixerInput {
    pub id: u64,
    pub role: BusRole,
    pub consumer: HeapCons<f32>,
}

pub enum MixerControl {
    AddInput(MixerInput),
    RemoveInput(u64),
    ClearRole(BusRole),
    SetBitrateKbps(u32),
    Stop,
}

/// Lock-free atomic mixer gain/mute parameters updated instantaneously by UI sliders.
#[derive(Debug)]
pub struct MixerParams {
    desktop_gain_bits: AtomicU32,
    mic_gain_bits: AtomicU32,
    master_gain_bits: AtomicU32,
    desktop_muted: AtomicBool,
    mic_muted: AtomicBool,
    mix_mic_into_screen: AtomicBool,
}

impl Default for MixerParams {
    fn default() -> Self {
        Self {
            desktop_gain_bits: AtomicU32::new(1.0f32.to_bits()),
            mic_gain_bits: AtomicU32::new(1.0f32.to_bits()),
            master_gain_bits: AtomicU32::new(1.0f32.to_bits()),
            desktop_muted: AtomicBool::new(false),
            mic_muted: AtomicBool::new(false),
            mix_mic_into_screen: AtomicBool::new(true),
        }
    }
}

impl MixerParams {
    pub fn set_desktop_gain(&self, gain: f32) {
        self.desktop_gain_bits
            .store(gain.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_mic_gain(&self, gain: f32) {
        self.mic_gain_bits
            .store(gain.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_master_gain(&self, gain: f32) {
        self.master_gain_bits
            .store(gain.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_desktop_muted(&self, muted: bool) {
        self.desktop_muted.store(muted, Ordering::Relaxed);
    }

    pub fn set_mic_muted(&self, muted: bool) {
        self.mic_muted.store(muted, Ordering::Relaxed);
    }

    pub fn set_mix_mic_into_screen(&self, enabled: bool) {
        self.mix_mic_into_screen.store(enabled, Ordering::Relaxed);
    }

    fn effective_desktop_gain(&self) -> f32 {
        if self.desktop_muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.desktop_gain_bits.load(Ordering::Relaxed))
        }
    }

    fn effective_mic_gain(&self) -> f32 {
        if self.mic_muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.mic_gain_bits.load(Ordering::Relaxed))
        }
    }

    fn effective_master_gain(&self) -> f32 {
        f32::from_bits(self.master_gain_bits.load(Ordering::Relaxed))
    }

    fn mix_mic(&self) -> bool {
        self.mix_mic_into_screen.load(Ordering::Relaxed)
    }
}

pub struct RealtimeMixer {
    ctrl_tx: Sender<MixerControl>,
    packet_rx: Receiver<EncodedAudioPacket>,
    params: Arc<MixerParams>,
    meters: Arc<AudioMeters>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl RealtimeMixer {
    pub fn start(
        bitrate_kbps: u32,
        params: Arc<MixerParams>,
        meters: Arc<AudioMeters>,
    ) -> Result<Self, AudioError> {
        let mut screen_encoder = OpusAudioEncoder::new_music(bitrate_kbps)?;
        let (ctrl_tx, ctrl_rx) = crossbeam_channel::bounded(64);
        // Bounded to 25 packets (500 ms) so slow network never accumulates unbounded RAM.
        let (packet_tx, packet_rx) = crossbeam_channel::bounded(25);
        let stop_flag = Arc::new(AtomicBool::new(false));

        let params_c = Arc::clone(&params);
        let meters_c = Arc::clone(&meters);
        let stop_c = Arc::clone(&stop_flag);

        let worker = std::thread::Builder::new()
            .name("chulives-audio-mix".into())
            .spawn(move || {
                run_mixer_loop(
                    &mut screen_encoder,
                    ctrl_rx,
                    packet_tx,
                    params_c,
                    meters_c,
                    stop_c,
                );
            })
            .map_err(|e| AudioError::Wasapi(format!("spawn mixer thread: {e}")))?;

        Ok(Self {
            ctrl_tx,
            packet_rx,
            params,
            meters,
            stop_flag,
            worker: Some(worker),
        })
    }

    pub fn control_sender(&self) -> Sender<MixerControl> {
        self.ctrl_tx.clone()
    }

    pub fn packet_receiver(&self) -> Receiver<EncodedAudioPacket> {
        self.packet_rx.clone()
    }

    pub fn params(&self) -> &Arc<MixerParams> {
        &self.params
    }

    pub fn meters(&self) -> &Arc<AudioMeters> {
        &self.meters
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = self.ctrl_tx.try_send(MixerControl::Stop);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RealtimeMixer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_mixer_loop(
    screen_encoder: &mut OpusAudioEncoder,
    ctrl_rx: Receiver<MixerControl>,
    packet_tx: Sender<EncodedAudioPacket>,
    params: Arc<MixerParams>,
    meters: Arc<AudioMeters>,
    stop_flag: Arc<AtomicBool>,
) {
    let mut inputs: Vec<MixerInput> = Vec::with_capacity(16);

    // Fixed stack/preallocated buffers: ZERO heap allocations per 20 ms tick!
    let mut scratch = [0.0f32; OPUS_FRAME_FLOATS];
    let mut desktop_bus = [0.0f32; OPUS_FRAME_FLOATS];
    let mut mic_bus = [0.0f32; OPUS_FRAME_FLOATS];
    let mut master_bus = [0.0f32; OPUS_FRAME_FLOATS];

    let mut cur_desktop_gain = params.effective_desktop_gain();
    let mut cur_mic_gain = params.effective_mic_gain();
    let mut cur_master_gain = params.effective_master_gain();

    let frame_period = Duration::from_millis(20);
    let mut next_tick = Instant::now() + frame_period;

    while !stop_flag.load(Ordering::Relaxed) {
        while let Ok(cmd) = ctrl_rx.try_recv() {
            match cmd {
                MixerControl::AddInput(inp) => inputs.push(inp),
                MixerControl::RemoveInput(id) => inputs.retain(|i| i.id != id),
                MixerControl::ClearRole(role) => inputs.retain(|i| i.role != role),
                MixerControl::SetBitrateKbps(kbps) => screen_encoder.set_bitrate_kbps(kbps),
                MixerControl::Stop => {
                    stop_flag.store(true, Ordering::SeqCst);
                    break;
                }
            }
        }
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }

        desktop_bus.fill(0.0);
        mic_bus.fill(0.0);

        let mut has_desktop = false;
        let mut has_mic = false;

        for input in &mut inputs {
            // Trim stale latency if a source producer outpaced the 20 ms clock.
            let avail = input.consumer.occupied_len();
            if avail > MAX_SOURCE_LATENCY_FLOATS {
                let to_skip = (avail - OPUS_FRAME_FLOATS * 2) & !1;
                let _ = input.consumer.skip(to_skip);
            }

            let read = input.consumer.pop_slice(&mut scratch);
            if read == 0 {
                continue;
            }
            if read < OPUS_FRAME_FLOATS {
                scratch[read..].fill(0.0);
            }

            match input.role {
                BusRole::Desktop => {
                    has_desktop = true;
                    for (dst, &src) in desktop_bus.iter_mut().zip(scratch.iter()) {
                        *dst += src;
                    }
                }
                BusRole::Microphone => {
                    has_mic = true;
                    for (dst, &src) in mic_bus.iter_mut().zip(scratch.iter()) {
                        *dst += src;
                    }
                }
            }
        }

        meters.set_desktop_active(has_desktop);
        meters.set_mic_active(has_mic);

        let target_desktop_gain = params.effective_desktop_gain();
        let target_mic_gain = params.effective_mic_gain();
        let target_master_gain = params.effective_master_gain();
        let mix_mic = params.mix_mic();

        let desktop_step = (target_desktop_gain - cur_desktop_gain) / OPUS_FRAME_SAMPLES as f32;
        let mic_step = (target_mic_gain - cur_mic_gain) / OPUS_FRAME_SAMPLES as f32;
        let master_step = (target_master_gain - cur_master_gain) / OPUS_FRAME_SAMPLES as f32;

        let mut desktop_peak = 0.0f32;
        let mut mic_peak = 0.0f32;
        let mut master_peak = 0.0f32;
        let mut clipped = 0u64;

        for frame_idx in 0..OPUS_FRAME_SAMPLES {
            cur_desktop_gain += desktop_step;
            cur_mic_gain += mic_step;
            cur_master_gain += master_step;

            let i = frame_idx * 2;
            let dl = desktop_bus[i] * cur_desktop_gain;
            let dr = desktop_bus[i + 1] * cur_desktop_gain;
            let ml = mic_bus[i] * cur_mic_gain;
            let mr = mic_bus[i + 1] * cur_mic_gain;

            desktop_peak = desktop_peak.max(dl.abs()).max(dr.abs());
            mic_peak = mic_peak.max(ml.abs()).max(mr.abs());

            let raw_l = (dl + if mix_mic { ml } else { 0.0 }) * cur_master_gain;
            let raw_r = (dr + if mix_mic { mr } else { 0.0 }) * cur_master_gain;

            let (out_l, c_l) = soft_limit(raw_l);
            let (out_r, c_r) = soft_limit(raw_r);
            if c_l {
                clipped += 1;
            }
            if c_r {
                clipped += 1;
            }

            master_bus[i] = out_l;
            master_bus[i + 1] = out_r;
            master_peak = master_peak.max(out_l.abs()).max(out_r.abs());
        }

        cur_desktop_gain = target_desktop_gain;
        cur_mic_gain = target_mic_gain;
        cur_master_gain = target_master_gain;

        meters.set_desktop_peak(desktop_peak.min(1.0));
        meters.set_mic_peak(mic_peak.min(1.0));
        meters.set_master_peak(master_peak.min(1.0));
        meters.add_clipped(clipped);

        if let Ok(encoded) = screen_encoder.encode_frame(&master_bus) {
            let pkt = EncodedAudioPacket {
                data: Bytes::copy_from_slice(encoded),
                duration_ms: 20,
                rtp_samples: OPUS_FRAME_SAMPLES as u32,
                captured_at: Instant::now(),
                is_screen_mix: true,
            };
            if let Err(TrySendError::Full(_)) = packet_tx.try_send(pkt) {
                // Bounded channel drop on severe downstream stall prevents unbounded RAM growth.
            }
        }

        // Precise drift-free sleep until next 20 ms boundary.
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
            next_tick += frame_period;
        } else {
            // Re-anchor after system sleep/suspend without burst catch-up.
            next_tick = now + frame_period;
        }
    }

    meters.reset();
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::traits::Producer;

    #[test]
    fn mixer_mixes_desktop_and_mic_without_clipping_and_emits_opus() {
        let params = Arc::new(MixerParams::default());
        let meters = Arc::new(AudioMeters::default());
        let mut mixer =
            RealtimeMixer::start(128, Arc::clone(&params), Arc::clone(&meters)).unwrap();

        let (mut d_prod, d_cons) =
            ringbuf::traits::Split::split(ringbuf::HeapRb::<f32>::new(16_384));
        let (mut m_prod, m_cons) =
            ringbuf::traits::Split::split(ringbuf::HeapRb::<f32>::new(16_384));

        let _ = mixer
            .control_sender()
            .send(MixerControl::AddInput(MixerInput {
                id: 1,
                role: BusRole::Desktop,
                consumer: d_cons,
            }));
        let _ = mixer
            .control_sender()
            .send(MixerControl::AddInput(MixerInput {
                id: 2,
                role: BusRole::Microphone,
                consumer: m_cons,
            }));

        // Push loud overlapping sine waves (0.8 + 0.8 = 1.6 -> must soft-limit cleanly)
        let mut d_buf = vec![0.0f32; OPUS_FRAME_FLOATS * 3];
        let mut m_buf = vec![0.0f32; OPUS_FRAME_FLOATS * 3];
        for i in 0..(OPUS_FRAME_SAMPLES * 3) {
            let sd = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.8;
            let sm = (2.0 * std::f32::consts::PI * 660.0 * i as f32 / 48_000.0).sin() * 0.8;
            d_buf[i * 2] = sd;
            d_buf[i * 2 + 1] = sd;
            m_buf[i * 2] = sm;
            m_buf[i * 2 + 1] = sm;
        }
        let _ = d_prod.push_slice(&d_buf);
        let _ = m_prod.push_slice(&m_buf);

        let pkt = mixer
            .packet_receiver()
            .recv_timeout(Duration::from_millis(500))
            .expect("should receive mixed Opus packet");
        assert!(!pkt.data.is_empty());
        assert_eq!(pkt.duration_ms, 20);
        assert!(meters.master_peak() <= 0.996);
        mixer.stop();
    }
}
