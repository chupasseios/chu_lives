//! Streaming real-time sample-rate and channel converter targeting 48 kHz stereo f32.
//! Zero heap allocations on the hot path (`push_bytes` writes into a caller-supplied
//! scratch buffer or ring buffer).

use crate::{MIXER_CHANNELS, MIXER_SAMPLE_RATE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    Float32,
    Int16,
    Int32,
}

/// Persistent linear-interpolation stereo resampler with fractional phase accumulator.
/// Converts arbitrary WASAPI capture formats (mono/stereo/surround, 8k-192kHz, f32/i16/i32)
/// into canonical 48 kHz stereo interleaved f32.
pub struct StreamResampler {
    src_rate: u32,
    dst_rate: u32,
    channels: usize,
    format: SampleFormat,
    step: f64,
    phase: f64,
    prev_l: f32,
    prev_r: f32,
    has_prev: bool,
}

impl StreamResampler {
    pub fn new(src_rate: u32, channels: usize, format: SampleFormat) -> Self {
        let safe_src = src_rate.max(8_000);
        let safe_ch = channels.max(1);
        Self {
            src_rate: safe_src,
            dst_rate: MIXER_SAMPLE_RATE,
            channels: safe_ch,
            format,
            step: safe_src as f64 / MIXER_SAMPLE_RATE as f64,
            phase: 0.0,
            prev_l: 0.0,
            prev_r: 0.0,
            has_prev: false,
        }
    }

    pub fn src_rate(&self) -> u32 {
        self.src_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Converts raw WASAPI packet bytes into 48 kHz stereo f32 samples appended to `out`.
    /// `out` is cleared before writing, keeping its existing allocation capacity.
    pub fn process_bytes(&mut self, raw: &[u8], frame_count: usize, out: &mut Vec<f32>) {
        out.clear();
        if frame_count == 0 {
            return;
        }
        let bytes_per_sample = match self.format {
            SampleFormat::Int16 => 2,
            SampleFormat::Float32 | SampleFormat::Int32 => 4,
        };
        let frame_stride = bytes_per_sample * self.channels;
        if raw.len() < frame_count * frame_stride {
            return;
        }

        // Fast path: already 48 kHz stereo float32 -> direct copy without interpolation.
        if self.src_rate == self.dst_rate
            && self.channels == MIXER_CHANNELS
            && self.format == SampleFormat::Float32
        {
            out.reserve(frame_count * 2);
            for chunk in raw[..frame_count * frame_stride].as_chunks::<4>().0 {
                let v = f32::from_le_bytes(*chunk);
                out.push(sanitize(v));
            }
            return;
        }

        let read_lr = |idx: usize| -> (f32, f32) {
            let base = idx * frame_stride;
            let l = read_sample(&raw[base..], self.format);
            let r = if self.channels >= 2 {
                read_sample(&raw[base + bytes_per_sample..], self.format)
            } else {
                l
            };
            // Downmix center/surround subtly if >2 channels (e.g. 5.1/7.1 headset virtualizers)
            if self.channels >= 6 {
                let c = read_sample(&raw[base + bytes_per_sample * 2..], self.format)
                    * std::f32::consts::FRAC_1_SQRT_2;
                let rl = read_sample(&raw[base + bytes_per_sample * 4..], self.format) * 0.5;
                let rr = read_sample(&raw[base + bytes_per_sample * 5..], self.format) * 0.5;
                (sanitize(l + c + rl), sanitize(r + c + rr))
            } else {
                (sanitize(l), sanitize(r))
            }
        };

        if self.src_rate == self.dst_rate {
            out.reserve(frame_count * 2);
            for i in 0..frame_count {
                let (l, r) = read_lr(i);
                out.push(l);
                out.push(r);
            }
            return;
        }

        // Streaming linear interpolation with continuous fractional phase across packets.
        let est_frames = ((frame_count as f64) / self.step).ceil() as usize + 4;
        out.reserve(est_frames * 2);

        if !self.has_prev {
            let (l0, r0) = read_lr(0);
            self.prev_l = l0;
            self.prev_r = r0;
            self.has_prev = true;
        }

        // Virtual input indexing: -1 is (prev_l, prev_r), 0..frame_count are current packet frames.
        let limit = (frame_count as f64) - 1.0;
        while self.phase < limit {
            let (l0, r0, l1, r1, frac) = if self.phase < 0.0 {
                let (nl, nr) = read_lr(0);
                (self.prev_l, self.prev_r, nl, nr, (self.phase + 1.0) as f32)
            } else {
                let idx = self.phase.floor() as usize;
                let frac = (self.phase - idx as f64) as f32;
                let (a_l, a_r) = read_lr(idx);
                let (b_l, b_r) = read_lr((idx + 1).min(frame_count - 1));
                (a_l, a_r, b_l, b_r, frac)
            };

            out.push(l0 + (l1 - l0) * frac);
            out.push(r0 + (r1 - r0) * frac);
            self.phase += self.step;
        }

        let (last_l, last_r) = read_lr(frame_count - 1);
        self.prev_l = last_l;
        self.prev_r = last_r;
        self.phase -= frame_count as f64;
    }
}

#[inline]
fn read_sample(bytes: &[u8], format: SampleFormat) -> f32 {
    match format {
        SampleFormat::Float32 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        SampleFormat::Int16 => {
            i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / (i16::MAX as f32 + 1.0)
        }
        SampleFormat::Int32 => {
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0
        }
    }
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// Smooth soft-clipping limiter to prevent digital distortion when mixing loud desktop audio + mic.
/// Linear below `0.89` (-1 dBFS), smoothly saturates toward `±0.995`.
#[inline]
pub fn soft_limit(x: f32) -> (f32, bool) {
    const THRESHOLD: f32 = 0.89;
    const KNEE: f32 = 1.0 - THRESHOLD;
    let ax = x.abs();
    if ax <= THRESHOLD {
        (x, false)
    } else {
        let excess = (ax - THRESHOLD) / KNEE;
        let compressed = THRESHOLD + KNEE * excess.tanh();
        (compressed.copysign(x).clamp(-0.995, 0.995), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_44100_mono_to_48000_stereo_ratio() {
        let mut r = StreamResampler::new(44_100, 1, SampleFormat::Float32);
        let mut in_bytes = Vec::with_capacity(4410 * 4);
        for i in 0..4410 {
            let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin() * 0.5;
            in_bytes.extend_from_slice(&s.to_le_bytes());
        }
        let mut out = Vec::new();
        r.process_bytes(&in_bytes, 4410, &mut out);
        let out_frames = out.len() / 2;
        // 4410 samples @ 44.1 kHz = 0.1s -> ~4800 stereo frames @ 48 kHz
        assert!(
            (4790..=4810).contains(&out_frames),
            "expected ~4800 frames, got {out_frames}"
        );
        // Mono upmixed to identical L/R
        assert!((out[100] - out[101]).abs() < 1e-6);
    }

    #[test]
    fn soft_limiter_preserves_clean_signal_and_caps_overload() {
        let (clean, clipped) = soft_limit(0.5);
        assert!(!clipped);
        assert!((clean - 0.5).abs() < 1e-6);

        let (loud, clipped) = soft_limit(2.5);
        assert!(clipped);
        assert!(loud <= 0.995 && loud > 0.89);

        let (neg, clipped) = soft_limit(-3.0);
        assert!(clipped);
        assert!((-0.995..-0.89).contains(&neg));
    }
}
