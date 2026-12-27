//! Pure-Rust Opus encoder & decoder powered by `mousiki` (MIT license, zero C/CMake deps).

use mousiki::{Application, Bandwidth, Bitrate, Channels, Decoder, Encoder, Signal};

use crate::{AudioError, MIXER_SAMPLE_RATE, OPUS_FRAME_FLOATS, OPUS_FRAME_SAMPLES};

pub struct OpusAudioEncoder {
    inner: Encoder,
    out_buf: Vec<u8>,
}

impl OpusAudioEncoder {
    pub fn new_music(bitrate_kbps: u32) -> Result<Self, AudioError> {
        let mut enc = Encoder::new(MIXER_SAMPLE_RATE, Channels::Stereo, Application::Audio)
            .map_err(|e| AudioError::Opus(format!("Opus encoder init: {e:?}")))?;
        let bps = (bitrate_kbps.clamp(32, 256) * 1000) as i32;
        let _ = enc.set_bitrate(Bitrate::Bits(bps));
        let _ = enc.set_signal(Signal::Music);
        let _ = enc.set_max_bandwidth(Bandwidth::Fullband);
        let _ = enc.set_inband_fec(true);
        let _ = enc.set_complexity(6);
        Ok(Self {
            inner: enc,
            out_buf: vec![0u8; 4000],
        })
    }

    pub fn new_voice(bitrate_kbps: u32) -> Result<Self, AudioError> {
        let mut enc = Encoder::new(MIXER_SAMPLE_RATE, Channels::Stereo, Application::Voip)
            .map_err(|e| AudioError::Opus(format!("Opus voice encoder init: {e:?}")))?;
        let bps = (bitrate_kbps.clamp(24, 128) * 1000) as i32;
        let _ = enc.set_bitrate(Bitrate::Bits(bps));
        let _ = enc.set_signal(Signal::Voice);
        let _ = enc.set_inband_fec(true);
        let _ = enc.set_complexity(5);
        Ok(Self {
            inner: enc,
            out_buf: vec![0u8; 4000],
        })
    }

    pub fn set_bitrate_kbps(&mut self, kbps: u32) {
        let bps = (kbps.clamp(24, 256) * 1000) as i32;
        let _ = self.inner.set_bitrate(Bitrate::Bits(bps));
    }

    /// Encodes a 20 ms stereo f32 PCM frame (`OPUS_FRAME_FLOATS` = 1920 samples).
    pub fn encode_frame(&mut self, pcm_stereo: &[f32]) -> Result<&[u8], AudioError> {
        if pcm_stereo.len() != OPUS_FRAME_FLOATS {
            return Err(AudioError::Opus(format!(
                "expected {OPUS_FRAME_FLOATS} stereo floats, got {}",
                pcm_stereo.len()
            )));
        }
        let len = self
            .inner
            .encode_float(pcm_stereo, &mut self.out_buf)
            .map_err(|e| AudioError::Opus(format!("encode_float: {e:?}")))?;
        Ok(&self.out_buf[..len])
    }
}

pub struct OpusAudioDecoder {
    inner: Decoder,
}

impl OpusAudioDecoder {
    pub fn new() -> Result<Self, AudioError> {
        let inner = Decoder::new(MIXER_SAMPLE_RATE, Channels::Stereo)
            .map_err(|e| AudioError::Opus(format!("Opus decoder init: {e:?}")))?;
        Ok(Self { inner })
    }

    /// Decodes an Opus packet into interleaved stereo f32 PCM (writes up to 120 ms).
    pub fn decode_packet(
        &mut self,
        packet: &[u8],
        out: &mut Vec<f32>,
    ) -> Result<usize, AudioError> {
        // Allocate max 60 ms frame capacity once and reuse.
        let max_samples_per_ch = OPUS_FRAME_SAMPLES * 3;
        out.resize(max_samples_per_ch * 2, 0.0);
        let decoded_per_ch = self
            .inner
            .decode_float(packet, out, false)
            .map_err(|e| AudioError::Opus(format!("decode_float: {e:?}")))?;
        out.truncate(decoded_per_ch * 2);
        Ok(decoded_per_ch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_encode_decode_round_trip() {
        let mut enc = OpusAudioEncoder::new_music(128).unwrap();
        let mut dec = OpusAudioDecoder::new().unwrap();
        let mut pcm = vec![0.0f32; OPUS_FRAME_FLOATS];
        for i in 0..OPUS_FRAME_SAMPLES {
            let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.4;
            pcm[i * 2] = s;
            pcm[i * 2 + 1] = s;
        }
        let encoded = enc.encode_frame(&pcm).unwrap().to_vec();
        assert!(!encoded.is_empty());
        let mut decoded = Vec::new();
        let samples = dec.decode_packet(&encoded, &mut decoded).unwrap();
        assert_eq!(samples, OPUS_FRAME_SAMPLES);
        assert_eq!(decoded.len(), OPUS_FRAME_FLOATS);
    }
}
