//! GPU-side scaling and BGRA -> NV12 conversion via D3D11 Video Processor,
//! plus low-overhead pooled preview readback (zero per-frame texture allocations).

#[cfg(not(windows))]
use crate::CaptureError;

#[cfg(windows)]
mod imp {
    use std::sync::Arc;

    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor,
        ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET,
        D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE,
        D3D11_MAP_READ, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
        D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
        D3D11_VPOV_DIMENSION_TEXTURE2D,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC,
    };
    use windows_core::Interface;

    use crate::d3d11::D3D11Context;
    use crate::CaptureError;

    const NV12_POOL_SIZE: usize = 4;

    /// Converts WGC BGRA `ID3D11Texture2D` directly into pooled GPU NV12 textures using
    /// `ID3D11VideoProcessor` (zero CPU copies on the encode path).
    pub struct GpuColorProcessor {
        d3d: Arc<D3D11Context>,
        video_device: ID3D11VideoDevice,
        video_context: ID3D11VideoContext,
        enumerator: Option<ID3D11VideoProcessorEnumerator>,
        processor: Option<ID3D11VideoProcessor>,
        nv12_pool: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
        pool_cursor: usize,
        src_size: (u32, u32),
        dst_size: (u32, u32),
    }

    impl GpuColorProcessor {
        pub fn new(d3d: Arc<D3D11Context>) -> Result<Self, CaptureError> {
            let video_device: ID3D11VideoDevice = d3d
                .device
                .cast()
                .map_err(|e| CaptureError::D3D11(format!("ID3D11VideoDevice unavailable: {e}")))?;
            let video_context: ID3D11VideoContext = d3d
                .context
                .cast()
                .map_err(|e| CaptureError::D3D11(format!("ID3D11VideoContext unavailable: {e}")))?;

            Ok(Self {
                d3d,
                video_device,
                video_context,
                enumerator: None,
                processor: None,
                nv12_pool: Vec::with_capacity(NV12_POOL_SIZE),
                pool_cursor: 0,
                src_size: (0, 0),
                dst_size: (0, 0),
            })
        }

        fn ensure_pipeline(
            &mut self,
            src_w: u32,
            src_h: u32,
            dst_w: u32,
            dst_h: u32,
        ) -> Result<(), CaptureError> {
            if self.src_size == (src_w, src_h)
                && self.dst_size == (dst_w, dst_h)
                && self.processor.is_some()
                && !self.nv12_pool.is_empty()
            {
                return Ok(());
            }

            let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputWidth: src_w,
                InputHeight: src_h,
                OutputWidth: dst_w,
                OutputHeight: dst_h,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                ..Default::default()
            };

            let enumerator = unsafe {
                self.video_device
                    .CreateVideoProcessorEnumerator(&content_desc)
            }
            .map_err(|e| CaptureError::D3D11(format!("CreateVideoProcessorEnumerator: {e}")))?;

            let processor = unsafe { self.video_device.CreateVideoProcessor(&enumerator, 0) }
                .map_err(|e| CaptureError::D3D11(format!("CreateVideoProcessor: {e}")))?;

            let mut pool = Vec::with_capacity(NV12_POOL_SIZE);
            for _ in 0..NV12_POOL_SIZE {
                let tex = create_gpu_texture(&self.d3d, dst_w, dst_h, DXGI_FORMAT_NV12)?;
                let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                };
                let mut out_view: Option<ID3D11VideoProcessorOutputView> = None;
                unsafe {
                    self.video_device.CreateVideoProcessorOutputView(
                        &tex,
                        &enumerator,
                        &out_desc,
                        Some(&mut out_view),
                    )
                }
                .map_err(|e| CaptureError::D3D11(format!("CreateVideoProcessorOutputView: {e}")))?;
                pool.push((tex, out_view.unwrap()));
            }

            self.enumerator = Some(enumerator);
            self.processor = Some(processor);
            self.nv12_pool = pool;
            self.pool_cursor = 0;
            self.src_size = (src_w, src_h);
            self.dst_size = (dst_w, dst_h);
            Ok(())
        }

        /// Scales & converts a WGC BGRA texture into the next pooled NV12 GPU texture.
        pub fn convert_bgra_to_nv12(
            &mut self,
            src_bgra: &ID3D11Texture2D,
            src_w: u32,
            src_h: u32,
            dst_w: u32,
            dst_h: u32,
        ) -> Result<ID3D11Texture2D, CaptureError> {
            self.ensure_pipeline(src_w, src_h, dst_w, dst_h)?;

            let enumerator = self.enumerator.as_ref().unwrap();
            let processor = self.processor.as_ref().unwrap();

            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: 0,
                    },
                },
            };
            let mut in_view = None;
            unsafe {
                self.video_device.CreateVideoProcessorInputView(
                    src_bgra,
                    enumerator,
                    &in_desc,
                    Some(&mut in_view),
                )
            }
            .map_err(|e| CaptureError::D3D11(format!("CreateVideoProcessorInputView: {e}")))?;

            let idx = self.pool_cursor % self.nv12_pool.len();
            self.pool_cursor = self.pool_cursor.wrapping_add(1);
            let (out_tex, out_view) = &self.nv12_pool[idx];

            let src_rect = RECT {
                left: 0,
                top: 0,
                right: src_w as i32,
                bottom: src_h as i32,
            };
            let dst_rect = RECT {
                left: 0,
                top: 0,
                right: dst_w as i32,
                bottom: dst_h as i32,
            };

            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(in_view),
                ..Default::default()
            }];

            unsafe {
                self.video_context.VideoProcessorSetStreamSourceRect(
                    processor,
                    0,
                    true,
                    Some(&src_rect),
                );
                self.video_context.VideoProcessorSetStreamDestRect(
                    processor,
                    0,
                    true,
                    Some(&dst_rect),
                );
                self.video_context.VideoProcessorSetOutputTargetRect(
                    processor,
                    true,
                    Some(&dst_rect),
                );
                let blt_res = self
                    .video_context
                    .VideoProcessorBlt(processor, out_view, 0, &streams);
                std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
                blt_res
            }
            .map_err(|e| CaptureError::D3D11(format!("VideoProcessorBlt BGRA->NV12: {e}")))?;

            Ok(out_tex.clone())
        }
    }

    /// Low-overhead preview readback: downscales on GPU to small BGRA (e.g. <=640x360)
    /// and copies via a SINGLE preallocated staging texture into a reused RGBA buffer.
    pub struct PreviewReadback {
        d3d: Arc<D3D11Context>,
        video_device: ID3D11VideoDevice,
        video_context: ID3D11VideoContext,
        enumerator: Option<ID3D11VideoProcessorEnumerator>,
        processor: Option<ID3D11VideoProcessor>,
        scaled_bgra: Option<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
        staging: Option<ID3D11Texture2D>,
        src_size: (u32, u32),
        dst_size: (u32, u32),
    }

    impl PreviewReadback {
        pub fn new(d3d: Arc<D3D11Context>) -> Result<Self, CaptureError> {
            let video_device: ID3D11VideoDevice = d3d
                .device
                .cast()
                .map_err(|e| CaptureError::D3D11(format!("Preview ID3D11VideoDevice: {e}")))?;
            let video_context: ID3D11VideoContext = d3d
                .context
                .cast()
                .map_err(|e| CaptureError::D3D11(format!("Preview ID3D11VideoContext: {e}")))?;
            Ok(Self {
                d3d,
                video_device,
                video_context,
                enumerator: None,
                processor: None,
                scaled_bgra: None,
                staging: None,
                src_size: (0, 0),
                dst_size: (0, 0),
            })
        }

        pub fn capture_preview_rgba(
            &mut self,
            src_bgra: &ID3D11Texture2D,
            src_w: u32,
            src_h: u32,
            max_width: u32,
        ) -> Result<(u32, u32, Vec<u8>), CaptureError> {
            let scale = (max_width as f64 / src_w.max(1) as f64).min(1.0);
            let dst_w = ((src_w as f64 * scale).round() as u32).max(16) & !1;
            let dst_h = ((src_h as f64 * scale).round() as u32).max(16) & !1;

            if self.src_size != (src_w, src_h)
                || self.dst_size != (dst_w, dst_h)
                || self.staging.is_none()
            {
                let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                    InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                    InputWidth: src_w,
                    InputHeight: src_h,
                    OutputWidth: dst_w,
                    OutputHeight: dst_h,
                    Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
                    ..Default::default()
                };
                let enumerator = unsafe {
                    self.video_device
                        .CreateVideoProcessorEnumerator(&content_desc)
                }
                .map_err(|e| CaptureError::D3D11(format!("preview enumerator: {e}")))?;
                let processor =
                    unsafe { self.video_device.CreateVideoProcessor(&enumerator, 0) }
                        .map_err(|e| CaptureError::D3D11(format!("preview processor: {e}")))?;
                let out_tex =
                    create_gpu_texture(&self.d3d, dst_w, dst_h, DXGI_FORMAT_B8G8R8A8_UNORM)?;
                let out_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                };
                let mut out_view = None;
                unsafe {
                    self.video_device.CreateVideoProcessorOutputView(
                        &out_tex,
                        &enumerator,
                        &out_desc,
                        Some(&mut out_view),
                    )
                }
                .map_err(|e| CaptureError::D3D11(format!("preview out view: {e}")))?;

                let staging_desc = D3D11_TEXTURE2D_DESC {
                    Width: dst_w,
                    Height: dst_h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut staging = None;
                unsafe {
                    self.d3d
                        .device
                        .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                }
                .map_err(|e| CaptureError::D3D11(format!("preview staging: {e}")))?;

                self.enumerator = Some(enumerator);
                self.processor = Some(processor);
                self.scaled_bgra = Some((out_tex, out_view.unwrap()));
                self.staging = staging;
                self.src_size = (src_w, src_h);
                self.dst_size = (dst_w, dst_h);
            }

            let enumerator = self.enumerator.as_ref().unwrap();
            let processor = self.processor.as_ref().unwrap();
            let (out_tex, out_view) = self.scaled_bgra.as_ref().unwrap();
            let staging = self.staging.as_ref().unwrap();

            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: 0,
                    },
                },
            };
            let mut in_view = None;
            unsafe {
                self.video_device.CreateVideoProcessorInputView(
                    src_bgra,
                    enumerator,
                    &in_desc,
                    Some(&mut in_view),
                )
            }
            .map_err(|e| CaptureError::D3D11(format!("preview in view: {e}")))?;

            let src_rect = RECT {
                left: 0,
                top: 0,
                right: src_w as i32,
                bottom: src_h as i32,
            };
            let dst_rect = RECT {
                left: 0,
                top: 0,
                right: dst_w as i32,
                bottom: dst_h as i32,
            };
            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(in_view),
                ..Default::default()
            }];

            let mut rgba = vec![0u8; (dst_w * dst_h * 4) as usize];
            unsafe {
                self.video_context.VideoProcessorSetStreamSourceRect(
                    processor,
                    0,
                    true,
                    Some(&src_rect),
                );
                self.video_context.VideoProcessorSetStreamDestRect(
                    processor,
                    0,
                    true,
                    Some(&dst_rect),
                );
                self.video_context.VideoProcessorSetOutputTargetRect(
                    processor,
                    true,
                    Some(&dst_rect),
                );
                let blt_res = self
                    .video_context
                    .VideoProcessorBlt(processor, out_view, 0, &streams);
                std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
                blt_res.map_err(|e| CaptureError::D3D11(format!("preview blt: {e}")))?;

                self.d3d.context.CopyResource(staging, out_tex);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.d3d
                    .context
                    .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .map_err(|e| CaptureError::D3D11(format!("preview map: {e}")))?;

                let pitch = mapped.RowPitch as usize;
                let row_bytes = (dst_w * 4) as usize;
                let src_base = mapped.pData as *const u8;
                for y in 0..(dst_h as usize) {
                    let src_row = std::slice::from_raw_parts(src_base.add(y * pitch), row_bytes);
                    let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                    // Swizzle BGRA -> RGBA in one linear pass.
                    for (s, d) in src_row
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
                    {
                        d[0] = s[2];
                        d[1] = s[1];
                        d[2] = s[0];
                        d[3] = 255;
                    }
                }
                self.d3d.context.Unmap(staging, 0);
            }

            Ok((dst_w, dst_h, rgba))
        }
    }

    fn create_gpu_texture(
        d3d: &D3D11Context,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> Result<ID3D11Texture2D, CaptureError> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe { d3d.device.CreateTexture2D(&desc, None, Some(&mut tex)) }
            .map_err(|e| CaptureError::D3D11(format!("CreateTexture2D({width}x{height}): {e}")))?;
        tex.ok_or_else(|| CaptureError::D3D11("CreateTexture2D returned null".into()))
    }
}

#[cfg(windows)]
pub use imp::{GpuColorProcessor, PreviewReadback};

#[cfg(not(windows))]
pub struct GpuColorProcessor;

#[cfg(not(windows))]
pub struct PreviewReadback;

#[cfg(not(windows))]
impl GpuColorProcessor {
    pub fn new(_d3d: std::sync::Arc<crate::D3D11Context>) -> Result<Self, CaptureError> {
        Err(CaptureError::UnsupportedPlatform)
    }
}

#[cfg(not(windows))]
impl PreviewReadback {
    pub fn new(_d3d: std::sync::Arc<crate::D3D11Context>) -> Result<Self, CaptureError> {
        Err(CaptureError::UnsupportedPlatform)
    }
}
