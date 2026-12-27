//! Windows Media Foundation Hardware H.264 MFT encoder supporting NVIDIA NVENC,
//! Intel Quick Sync (QSV), and AMD AMF via zero-copy D3D11 DXGI NV12 surfaces.

use serde::{Deserialize, Serialize};

use crate::EncodeError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncoderBackendKind {
    Nvenc,
    QuickSync,
    Amf,
    HardwareGeneric,
    SoftwareOpenH264,
}

impl EncoderBackendKind {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Nvenc => "NVENC (NVIDIA)",
            Self::QuickSync => "Quick Sync (Intel)",
            Self::Amf => "AMF (AMD)",
            Self::HardwareGeneric => "GPU Hardware",
            Self::SoftwareOpenH264 => "CPU (OpenH264)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AvailableEncoderInfo {
    pub name: String,
    pub backend: EncoderBackendKind,
    pub is_hardware: bool,
}

pub fn classify_mft_name(name: &str) -> EncoderBackendKind {
    let lower = name.to_ascii_lowercase();
    if lower.contains("nvidia") || lower.contains("nvenc") {
        EncoderBackendKind::Nvenc
    } else if lower.contains("intel") || lower.contains("quick sync") || lower.contains("qsv") {
        EncoderBackendKind::QuickSync
    } else if lower.contains("amd") || lower.contains("amf") || lower.contains("radeon") {
        EncoderBackendKind::Amf
    } else {
        EncoderBackendKind::HardwareGeneric
    }
}

#[cfg(windows)]
mod win_mf {
    use super::*;
    use std::sync::{Arc, OnceLock};

    use bytes::Bytes;
    use chulives_capture::{D3D11Context, GpuVideoFrame};
    use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
    use windows::Win32::Media::MediaFoundation::{
        eAVEncCommonRateControlMode_CBR, eAVEncH264VProfile_Base, CODECAPI_AVEncCommonMeanBitRate,
        CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVGOPSize,
        CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFActivate,
        IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaEventGenerator, IMFMediaType, IMFSample,
        IMFTransform, METransformHaveOutput, METransformNeedInput, MFCreateDXGIDeviceManager,
        MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFMediaType_Video, MFStartup, MFTEnumEx, MFT_FRIENDLY_NAME_Attribute, MFVideoFormat_H264,
        MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFSTARTUP_NOSOCKET,
        MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
        MFT_MESSAGE_COMMAND_FLUSH, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
        MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
        MFT_REGISTER_TYPE_INFO, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE,
        MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
        MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
        MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
    use windows_core::{Interface, PWSTR, VARIANT};

    use crate::is_h264_keyframe;

    static MF_STARTED: OnceLock<Result<(), String>> = OnceLock::new();

    fn ensure_mf_started() -> Result<(), EncodeError> {
        let res = MF_STARTED.get_or_init(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(|e| e.to_string())
        });
        match res {
            Ok(()) => Ok(()),
            Err(e) => Err(EncodeError::MediaFoundation(format!("MFStartup: {e}"))),
        }
    }

    fn pack_u64(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    fn friendly_name_of(activate: &IMFActivate) -> String {
        unsafe {
            let mut ptr = PWSTR::null();
            let mut len = 0u32;
            if activate
                .GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut ptr, &mut len)
                .is_ok()
            {
                let text = ptr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(ptr.0 as *const _));
                if !text.is_empty() {
                    return text;
                }
            }
        }
        "Hardware H.264 MFT".into()
    }

    fn enumerate_hw_activates(
    ) -> Result<Vec<(IMFActivate, String, EncoderBackendKind)>, EncodeError> {
        ensure_mf_started()?;
        let in_type = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_NV12,
        };
        let out_type = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };

        let mut raw_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        unsafe {
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&in_type),
                Some(&out_type),
                &mut raw_ptr,
                &mut count,
            )
        }
        .map_err(|e| EncodeError::MediaFoundation(format!("MFTEnumEx: {e}")))?;

        let mut list = Vec::new();
        if !raw_ptr.is_null() && count > 0 {
            let slice = unsafe { std::slice::from_raw_parts(raw_ptr, count as usize) };
            for act in slice.iter().flatten() {
                let name = friendly_name_of(act);
                let kind = classify_mft_name(&name);
                list.push((act.clone(), name, kind));
            }
            unsafe {
                // Drop individual COM refs inside the array before freeing the array buffer.
                let mut_slice = std::slice::from_raw_parts_mut(raw_ptr, count as usize);
                for slot in mut_slice {
                    let _ = slot.take();
                }
                CoTaskMemFree(Some(raw_ptr as *const _));
            }
        }
        Ok(list)
    }

    pub fn detect_available_encoders() -> Vec<AvailableEncoderInfo> {
        let mut out = Vec::new();
        if let Ok(hw) = enumerate_hw_activates() {
            for (_, name, backend) in hw {
                out.push(AvailableEncoderInfo {
                    name,
                    backend,
                    is_hardware: true,
                });
            }
        }
        out.push(AvailableEncoderInfo {
            name: "OpenH264 (CPU Software Fallback)".into(),
            backend: EncoderBackendKind::SoftwareOpenH264,
            is_hardware: false,
        });
        out
    }

    pub struct MfHardwareH264Encoder {
        transform: IMFTransform,
        event_gen: Option<IMFMediaEventGenerator>,
        codec_api: Option<ICodecAPI>,
        _dxgi_manager: IMFDXGIDeviceManager,
        _d3d: Arc<D3D11Context>,
        friendly_name: String,
        backend: EncoderBackendKind,
        fps: u32,
        provides_samples: bool,
        output_buf_size: u32,
        is_async: bool,
    }

    // SAFETY: Encoders run exclusively on the single dedicated `chulives-video-enc` thread.
    unsafe impl Send for MfHardwareH264Encoder {}

    impl MfHardwareH264Encoder {
        pub fn new(
            d3d: Arc<D3D11Context>,
            width: u32,
            height: u32,
            fps: u32,
            bitrate_bps: u32,
        ) -> Result<Self, EncodeError> {
            let candidates = enumerate_hw_activates()?;
            if candidates.is_empty() {
                return Err(EncodeError::NoEncoder);
            }

            let mut last_err = EncodeError::NoEncoder;
            for (activate, name, backend) in candidates {
                match Self::try_activate(
                    &activate,
                    name,
                    backend,
                    Arc::clone(&d3d),
                    width,
                    height,
                    fps,
                    bitrate_bps,
                ) {
                    Ok(enc) => return Ok(enc),
                    Err(err) => {
                        tracing::debug!(mft = %err, "hardware MFT candidate rejected, trying next");
                        last_err = err;
                    }
                }
            }
            Err(last_err)
        }

        #[allow(clippy::too_many_arguments)]
        fn try_activate(
            activate: &IMFActivate,
            friendly_name: String,
            backend: EncoderBackendKind,
            d3d: Arc<D3D11Context>,
            width: u32,
            height: u32,
            fps: u32,
            bitrate_bps: u32,
        ) -> Result<Self, EncodeError> {
            unsafe {
                let transform: IMFTransform = activate.ActivateObject().map_err(|e| {
                    EncodeError::MediaFoundation(format!("ActivateObject({friendly_name}): {e}"))
                })?;

                // Unlock asynchronous hardware MFTs (NVENC / QSV / AMF MFTs require this).
                let mut is_async = false;
                if let Ok(attrs) = transform.GetAttributes() {
                    if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                        attrs
                            .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                            .map_err(|e| {
                                EncodeError::MediaFoundation(format!(
                                    "MF_TRANSFORM_ASYNC_UNLOCK: {e}"
                                ))
                            })?;
                        is_async = true;
                    }
                }

                // Bind our shared D3D11 device so NV12 GPU surfaces stay in VRAM (zero CPU copy!).
                let mut reset_token = 0u32;
                let mut manager: Option<IMFDXGIDeviceManager> = None;
                MFCreateDXGIDeviceManager(&mut reset_token, &mut manager).map_err(|e| {
                    EncodeError::MediaFoundation(format!("MFCreateDXGIDeviceManager: {e}"))
                })?;
                let dxgi_manager = manager.ok_or_else(|| {
                    EncodeError::MediaFoundation("null DXGI device manager".into())
                })?;
                let d3d_unknown: windows_core::IUnknown = d3d.device.cast().map_err(|e| {
                    EncodeError::MediaFoundation(format!("cast D3D11 IUnknown: {e}"))
                })?;
                dxgi_manager
                    .ResetDevice(&d3d_unknown, reset_token)
                    .map_err(|e| EncodeError::MediaFoundation(format!("ResetDevice: {e}")))?;

                let mgr_unk: windows_core::IUnknown = dxgi_manager.cast().map_err(|e| {
                    EncodeError::MediaFoundation(format!("cast manager IUnknown: {e}"))
                })?;
                transform
                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr_unk.as_raw() as usize)
                    .map_err(|e| {
                        EncodeError::MediaFoundation(format!("MFT_MESSAGE_SET_D3D_MANAGER: {e}"))
                    })?;

                // Output type MUST be set BEFORE input type on H.264 MFTs.
                let out_type: IMFMediaType = MFCreateMediaType().map_err(|e| {
                    EncodeError::MediaFoundation(format!("MFCreateMediaType out: {e}"))
                })?;
                out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok();
                out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).ok();
                out_type.SetUINT32(&MF_MT_AVG_BITRATE, bitrate_bps).ok();
                out_type
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .ok();
                out_type
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))
                    .ok();
                out_type
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps.max(1), 1))
                    .ok();
                out_type
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                    .ok();
                out_type
                    .SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)
                    .ok();

                transform.SetOutputType(0, &out_type, 0).map_err(|e| {
                    EncodeError::MediaFoundation(format!("SetOutputType({friendly_name}): {e}"))
                })?;

                // Configure NV12 GPU input type.
                let in_type: IMFMediaType = MFCreateMediaType().map_err(|e| {
                    EncodeError::MediaFoundation(format!("MFCreateMediaType in: {e}"))
                })?;
                in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok();
                in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).ok();
                in_type
                    .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                    .ok();
                in_type
                    .SetUINT64(&MF_MT_FRAME_SIZE, pack_u64(width, height))
                    .ok();
                in_type
                    .SetUINT64(&MF_MT_FRAME_RATE, pack_u64(fps.max(1), 1))
                    .ok();
                in_type
                    .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u64(1, 1))
                    .ok();

                transform.SetInputType(0, &in_type, 0).map_err(|e| {
                    EncodeError::MediaFoundation(format!("SetInputType({friendly_name}): {e}"))
                })?;

                // Tune low-latency live streaming properties via ICodecAPI (best-effort per vendor).
                let codec_api = transform.cast::<ICodecAPI>().ok();
                if let Some(ref api) = codec_api {
                    let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                    let _ = api.SetValue(
                        &CODECAPI_AVEncCommonRateControlMode,
                        &VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
                    );
                    let _ = api.SetValue(
                        &CODECAPI_AVEncCommonMeanBitRate,
                        &VARIANT::from(bitrate_bps),
                    );
                    let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps.max(1) * 2));
                }

                let out_info = transform.GetOutputStreamInfo(0).unwrap_or_default();
                let provides_samples =
                    (out_info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
                let output_buf_size = out_info.cbSize.max(512 * 1024);

                let event_gen = if is_async {
                    Some(transform.cast::<IMFMediaEventGenerator>().map_err(|e| {
                        EncodeError::MediaFoundation(format!("IMFMediaEventGenerator: {e}"))
                    })?)
                } else {
                    None
                };

                transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                    .map_err(|e| EncodeError::MediaFoundation(format!("BEGIN_STREAMING: {e}")))?;
                transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                    .map_err(|e| EncodeError::MediaFoundation(format!("START_OF_STREAM: {e}")))?;

                Ok(Self {
                    transform,
                    event_gen,
                    codec_api,
                    _dxgi_manager: dxgi_manager,
                    _d3d: d3d,
                    friendly_name,
                    backend,
                    fps: fps.max(1),
                    provides_samples,
                    output_buf_size,
                    is_async,
                })
            }
        }

        pub fn friendly_name(&self) -> &str {
            &self.friendly_name
        }

        pub fn backend_kind(&self) -> EncoderBackendKind {
            self.backend
        }

        pub fn set_bitrate_bps(&mut self, bps: u32) {
            if let Some(ref api) = self.codec_api {
                unsafe {
                    let _ = api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bps));
                }
            }
        }

        pub fn force_keyframe(&mut self) {
            if let Some(ref api) = self.codec_api {
                unsafe {
                    let _ = api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
                }
            }
        }

        pub fn encode_frame(
            &mut self,
            frame: &GpuVideoFrame,
        ) -> Result<Option<(Bytes, bool)>, EncodeError> {
            let sample = self.wrap_gpu_sample(frame)?;
            if self.is_async {
                self.encode_async(&sample)
            } else {
                self.encode_sync(&sample)
            }
        }

        fn wrap_gpu_sample(&self, frame: &GpuVideoFrame) -> Result<IMFSample, EncodeError> {
            unsafe {
                let sample: IMFSample = MFCreateSample()
                    .map_err(|e| EncodeError::MediaFoundation(format!("MFCreateSample: {e}")))?;
                let tex_unk: windows_core::IUnknown = frame
                    .nv12_texture
                    .cast()
                    .map_err(|e| EncodeError::MediaFoundation(format!("cast texture: {e}")))?;
                let buffer: IMFMediaBuffer =
                    MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &tex_unk, 0, false).map_err(
                        |e| EncodeError::MediaFoundation(format!("MFCreateDXGISurfaceBuffer: {e}")),
                    )?;

                sample
                    .AddBuffer(&buffer)
                    .map_err(|e| EncodeError::MediaFoundation(format!("AddBuffer: {e}")))?;
                sample
                    .SetSampleTime(frame.timestamp_100ns)
                    .map_err(|e| EncodeError::MediaFoundation(format!("SetSampleTime: {e}")))?;
                let dur_100ns = 10_000_000i64 / self.fps as i64;
                sample
                    .SetSampleDuration(dur_100ns)
                    .map_err(|e| EncodeError::MediaFoundation(format!("SetSampleDuration: {e}")))?;
                Ok(sample)
            }
        }

        fn encode_async(
            &mut self,
            sample: &IMFSample,
        ) -> Result<Option<(Bytes, bool)>, EncodeError> {
            let gen = self
                .event_gen
                .clone()
                .ok_or_else(|| EncodeError::MediaFoundation("missing event generator".into()))?;

            let mut fed = false;
            // Drive up to 8 MFT events to feed one input and harvest output without blocking indefinitely.
            for _ in 0..8 {
                let event = unsafe { gen.GetEvent(windows::Win32::Media::MediaFoundation::MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) }
                    .map_err(|e| EncodeError::MediaFoundation(format!("GetEvent: {e}")))?;
                let etype = unsafe { event.GetType() }
                    .map_err(|e| EncodeError::MediaFoundation(format!("Event::GetType: {e}")))?;

                if etype == METransformNeedInput.0 as u32 {
                    if !fed {
                        unsafe { self.transform.ProcessInput(0, sample, 0) }.map_err(|e| {
                            EncodeError::MediaFoundation(format!("ProcessInput(async): {e}"))
                        })?;
                        fed = true;
                    } else {
                        // Encoder wants a second frame before emitting first output (pipeline warmup).
                        return Ok(None);
                    }
                } else if etype == METransformHaveOutput.0 as u32 {
                    if let Some(pkt) = self.drain_output_sample()? {
                        return Ok(Some(pkt));
                    }
                }
            }
            Ok(None)
        }

        fn encode_sync(
            &mut self,
            sample: &IMFSample,
        ) -> Result<Option<(Bytes, bool)>, EncodeError> {
            unsafe { self.transform.ProcessInput(0, sample, 0) }
                .map_err(|e| EncodeError::MediaFoundation(format!("ProcessInput(sync): {e}")))?;
            self.drain_output_sample()
        }

        fn drain_output_sample(&mut self) -> Result<Option<(Bytes, bool)>, EncodeError> {
            unsafe {
                let mut out_sample = if self.provides_samples {
                    None
                } else {
                    let s = MFCreateSample().map_err(|e| {
                        EncodeError::MediaFoundation(format!("MFCreateSample out: {e}"))
                    })?;
                    let b = MFCreateMemoryBuffer(self.output_buf_size).map_err(|e| {
                        EncodeError::MediaFoundation(format!("MFCreateMemoryBuffer: {e}"))
                    })?;
                    s.AddBuffer(&b)
                        .map_err(|e| EncodeError::MediaFoundation(format!("out AddBuffer: {e}")))?;
                    Some(s)
                };

                let mut out_buf = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: std::mem::ManuallyDrop::new(out_sample.take()),
                    dwStatus: 0,
                    pEvents: std::mem::ManuallyDrop::new(None),
                }];
                let mut status = 0u32;
                let hr = self.transform.ProcessOutput(0, &mut out_buf, &mut status);

                let taken_sample = std::mem::ManuallyDrop::take(&mut out_buf[0].pSample);
                let _taken_events = std::mem::ManuallyDrop::take(&mut out_buf[0].pEvents);

                if let Err(err) = hr {
                    if err.code() == MF_E_TRANSFORM_NEED_MORE_INPUT {
                        return Ok(None);
                    }
                    if err.code() == MF_E_TRANSFORM_STREAM_CHANGE {
                        // Re-apply first available output type cleanly.
                        if let Ok(new_type) = self.transform.GetOutputAvailableType(0, 0) {
                            let _ = self.transform.SetOutputType(0, &new_type, 0);
                        }
                        return Ok(None);
                    }
                    return Err(EncodeError::MediaFoundation(format!(
                        "ProcessOutput: {err}"
                    )));
                }

                let Some(sample) = taken_sample else {
                    return Ok(None);
                };
                let contiguous = sample.ConvertToContiguousBuffer().map_err(|e| {
                    EncodeError::MediaFoundation(format!("ConvertToContiguousBuffer: {e}"))
                })?;

                let mut ptr = std::ptr::null_mut();
                let mut cur_len = 0u32;
                contiguous
                    .Lock(&mut ptr, None, Some(&mut cur_len))
                    .map_err(|e| EncodeError::MediaFoundation(format!("Buffer::Lock: {e}")))?;

                let bytes = if !ptr.is_null() && cur_len > 0 {
                    let slice = std::slice::from_raw_parts(ptr, cur_len as usize);
                    Bytes::copy_from_slice(slice)
                } else {
                    Bytes::new()
                };
                let _ = contiguous.Unlock();

                if bytes.is_empty() {
                    Ok(None)
                } else {
                    let keyframe = is_h264_keyframe(&bytes);
                    Ok(Some((bytes, keyframe)))
                }
            }
        }
    }

    impl Drop for MfHardwareH264Encoder {
        fn drop(&mut self) {
            unsafe {
                let _ = self
                    .transform
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
                let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            }
        }
    }
}

#[cfg(windows)]
pub use win_mf::{detect_available_encoders, MfHardwareH264Encoder};

#[cfg(not(windows))]
pub fn detect_available_encoders() -> Vec<AvailableEncoderInfo> {
    vec![AvailableEncoderInfo {
        name: "OpenH264 (CPU Software)".into(),
        backend: EncoderBackendKind::SoftwareOpenH264,
        is_hardware: false,
    }]
}
