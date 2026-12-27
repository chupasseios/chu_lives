//! OpenH264 software H.264 encoder (fallback when GPU hardware encoding is disabled
//! or unavailable) and OpenH264 H.264 decoder for incoming remote WebRTC video tiles.

use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use chulives_capture::{D3D11Context, GpuVideoFrame};
use openh264::decoder::Decoder;
use openh264::encoder::{
    BitRate, Complexity, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile,
    RateControlMode, UsageType,
};
use openh264::formats::{YUVBuffer, YUVSource};
use openh264::OpenH264API;

use crate::{is_h264_keyframe, DecodedVideoFrame, EncodeError};

pub struct OpenH264SoftwareEncoder {
    d3d: Arc<D3D11Context>,
    encoder: Encoder,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_bps: u32,
    y_buf: Vec<u8>,
    u_buf: Vec<u8>,
    v_buf: Vec<u8>,
    #[cfg(windows)]
    staging_nv12: Option<windows::Win32::Graphics::Direct3D11::ID3D11Texture2D>,
}

impl OpenH264SoftwareEncoder {
    pub fn new(
        d3d: Arc<D3D11Context>,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_bps: u32,
    ) -> Result<Self, EncodeError> {
        let encoder = create_openh264_encoder(fps, bitrate_bps)?;
        let y_len = (width * height) as usize;
        let uv_len = ((width / 2) * (height / 2)) as usize;

        Ok(Self {
            d3d,
            encoder,
            width,
            height,
            fps: fps.max(1),
            bitrate_bps,
            y_buf: vec![0u8; y_len],
            u_buf: vec![128u8; uv_len],
            v_buf: vec![128u8; uv_len],
            #[cfg(windows)]
            staging_nv12: None,
        })
    }

    pub fn set_bitrate_bps(&mut self, bps: u32) {
        if bps.abs_diff(self.bitrate_bps) < 150_000 {
            return;
        }
        self.bitrate_bps = bps;
        if let Ok(rebuilt) = create_openh264_encoder(self.fps, bps) {
            self.encoder = rebuilt;
        }
    }

    pub fn force_keyframe(&mut self) {
        self.encoder.force_intra_frame();
    }

    pub fn encode_frame(
        &mut self,
        frame: &GpuVideoFrame,
    ) -> Result<Option<(Bytes, bool)>, EncodeError> {
        #[cfg(windows)]
        {
            self.readback_nv12_to_i420(frame)?;
        }
        #[cfg(not(windows))]
        {
            let _ = frame;
        }

        let w = self.width as usize;
        let h = self.height as usize;
        let yuv = I420SliceRef {
            w,
            h,
            y: &self.y_buf,
            u: &self.u_buf,
            v: &self.v_buf,
        };
        let bs = self
            .encoder
            .encode(&yuv)
            .map_err(|e| EncodeError::OpenH264(format!("encode: {e}")))?;
        let vec = bs.to_vec();
        if vec.is_empty() {
            return Ok(None);
        }
        let is_key = is_h264_keyframe(&vec);
        Ok(Some((Bytes::from(vec), is_key)))
    }

    /// Encodes a synthetic RGBA8 test frame directly (used in unit/integration tests).
    pub fn encode_rgba_raw(
        &mut self,
        rgba: &[u8],
        width: usize,
        height: usize,
    ) -> Result<Option<(Bytes, bool)>, EncodeError> {
        let yuv = YUVBuffer::from_rgb_source(RgbaAsRgb {
            rgba,
            width,
            height,
        });
        let bs = self
            .encoder
            .encode(&yuv)
            .map_err(|e| EncodeError::OpenH264(format!("encode_rgba_raw: {e}")))?;
        let vec = bs.to_vec();
        if vec.is_empty() {
            return Ok(None);
        }
        let is_key = is_h264_keyframe(&vec);
        Ok(Some((Bytes::from(vec), is_key)))
    }

    #[cfg(windows)]
    fn readback_nv12_to_i420(&mut self, frame: &GpuVideoFrame) -> Result<(), EncodeError> {
        use windows::Win32::Graphics::Direct3D11::{
            ID3D11Texture2D, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
            D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
        };
        use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};

        let w = frame.width;
        let h = frame.height;
        if self.staging_nv12.is_none() || self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.y_buf.resize((w * h) as usize, 0);
            self.u_buf.resize(((w / 2) * (h / 2)) as usize, 128);
            self.v_buf.resize(((w / 2) * (h / 2)) as usize, 128);

            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging: Option<ID3D11Texture2D> = None;
            unsafe {
                self.d3d
                    .device
                    .CreateTexture2D(&desc, None, Some(&mut staging))
            }
            .map_err(|e| EncodeError::OpenH264(format!("CreateTexture2D NV12 staging: {e}")))?;
            self.staging_nv12 = staging;
        }

        let staging = self.staging_nv12.as_ref().unwrap();
        unsafe {
            self.d3d.context.CopyResource(staging, &frame.nv12_texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.d3d
                .context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| EncodeError::OpenH264(format!("Map NV12 staging: {e}")))?;

            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData as *const u8;
            let wu = w as usize;
            let hu = h as usize;

            // Copy Y plane directly row-by-row.
            for row in 0..hu {
                let src = std::slice::from_raw_parts(base.add(row * pitch), wu);
                self.y_buf[row * wu..(row + 1) * wu].copy_from_slice(src);
            }

            // Deinterleave NV12 UV plane into I420 U and V planes.
            let uv_base = base.add(hu * pitch);
            let uv_w = wu / 2;
            let uv_h = hu / 2;
            for row in 0..uv_h {
                let src = std::slice::from_raw_parts(uv_base.add(row * pitch), wu);
                let u_row = &mut self.u_buf[row * uv_w..(row + 1) * uv_w];
                let v_row = &mut self.v_buf[row * uv_w..(row + 1) * uv_w];
                for x in 0..uv_w {
                    u_row[x] = src[x * 2];
                    v_row[x] = src[x * 2 + 1];
                }
            }

            self.d3d.context.Unmap(staging, 0);
        }
        Ok(())
    }
}

fn create_openh264_encoder(fps: u32, bitrate_bps: u32) -> Result<Encoder, EncodeError> {
    let cfg = EncoderConfig::new()
        .bitrate(BitRate::from_bps(bitrate_bps.clamp(300_000, 15_000_000)))
        .max_frame_rate(FrameRate::from_hz(fps.clamp(5, 60) as f32))
        .rate_control_mode(RateControlMode::Bitrate)
        .usage_type(UsageType::ScreenContentRealTime)
        .profile(Profile::Baseline)
        .complexity(Complexity::Low)
        .intra_frame_period(IntraFramePeriod::from_num_frames(fps.clamp(5, 60) * 2))
        .skip_frames(true);

    Encoder::with_api_config(OpenH264API::from_source(), cfg)
        .map_err(|e| EncodeError::OpenH264(format!("Encoder::with_api_config: {e}")))
}

struct I420SliceRef<'a> {
    w: usize,
    h: usize,
    y: &'a [u8],
    u: &'a [u8],
    v: &'a [u8],
}

impl YUVSource for I420SliceRef<'_> {
    fn dimensions(&self) -> (usize, usize) {
        (self.w, self.h)
    }

    fn strides(&self) -> (usize, usize, usize) {
        (self.w, self.w / 2, self.w / 2)
    }

    fn y(&self) -> &[u8] {
        self.y
    }

    fn u(&self) -> &[u8] {
        self.u
    }

    fn v(&self) -> &[u8] {
        self.v
    }
}

struct RgbaAsRgb<'a> {
    rgba: &'a [u8],
    width: usize,
    height: usize,
}

impl openh264::formats::RGBSource for RgbaAsRgb<'_> {
    fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn pixel_f32(&self, x: usize, y: usize) -> (f32, f32, f32) {
        let i = (y * self.width + x) * 4;
        (
            self.rgba[i] as f32,
            self.rgba[i + 1] as f32,
            self.rgba[i + 2] as f32,
        )
    }
}

/// Decodes incoming H.264 Annex-B frames from remote WebRTC participants into RGBA8 frames.
pub struct H264VideoDecoder {
    decoder: Decoder,
}

impl H264VideoDecoder {
    pub fn new() -> Result<Self, EncodeError> {
        let decoder =
            Decoder::new().map_err(|e| EncodeError::OpenH264(format!("Decoder::new: {e}")))?;
        Ok(Self { decoder })
    }

    pub fn decode_annex_b(
        &mut self,
        nal_data: &[u8],
    ) -> Result<Option<DecodedVideoFrame>, EncodeError> {
        let Some(yuv) = self
            .decoder
            .decode(nal_data)
            .map_err(|e| EncodeError::OpenH264(format!("decode: {e}")))?
        else {
            return Ok(None);
        };
        let (w, h) = yuv.dimensions();
        let mut rgba = vec![0u8; w * h * 4];
        yuv.write_rgba8(&mut rgba);
        Ok(Some(DecodedVideoFrame {
            width: w as u32,
            height: h as u32,
            rgba: Arc::new(rgba),
            received_at: Instant::now(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openh264_encode_decode_round_trip() {
        let cfg = EncoderConfig::new()
            .bitrate(BitRate::from_bps(1_500_000))
            .max_frame_rate(FrameRate::from_hz(30.0))
            .usage_type(UsageType::ScreenContentRealTime);
        let mut enc = Encoder::with_api_config(OpenH264API::from_source(), cfg).unwrap();
        let mut dec = H264VideoDecoder::new().unwrap();

        let w = 320;
        let h = 180;
        let mut rgba = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                rgba[i] = 0xFF;
                rgba[i + 1] = 0x51;
                rgba[i + 2] = 0x00;
                rgba[i + 3] = 0xFF;
            }
        }
        let yuv = YUVBuffer::from_rgb_source(RgbaAsRgb {
            rgba: &rgba,
            width: w,
            height: h,
        });
        let bs = enc.encode(&yuv).unwrap().to_vec();
        assert!(!bs.is_empty());
        assert!(is_h264_keyframe(&bs));

        let decoded = dec.decode_annex_b(&bs).unwrap().expect("decoded frame");
        assert_eq!(decoded.width, w as u32);
        assert_eq!(decoded.height, h as u32);
        assert_eq!(decoded.rgba.len(), w * h * 4);
    }
}
