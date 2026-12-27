//! Native Windows WASAPI capture (endpoint loopback, process loopback include/exclude,
//! microphone capture) and remote audio playback (`WasapiPlayer`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use ringbuf::traits::{Consumer, Observer, Producer};
use ringbuf::HeapProd;

use crate::AudioError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasapiCaptureKind {
    /// Standard endpoint loopback on the chosen render device (`None` = system default).
    EndpointLoopback { device_id: Option<String> },
    /// Windows 10 20348+ / Windows 11 WASAPI Process Loopback capturing ONLY `pid` + descendants.
    ProcessIncludeTree { pid: u32 },
    /// Windows 10 20348+ / Windows 11 WASAPI Process Loopback capturing ALL audio EXCEPT `pid` + descendants.
    ProcessExcludeTree { pid: u32 },
    /// Microphone / audio input capture on the chosen capture device (`None` = system default).
    Microphone { device_id: Option<String> },
}

pub struct WasapiCaptureStream {
    stop_flag: Arc<AtomicBool>,
    alive_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiCaptureStream {
    pub fn start(kind: WasapiCaptureKind, producer: HeapProd<f32>) -> Result<Self, AudioError> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let alive_flag = Arc::new(AtomicBool::new(true));

        #[cfg(windows)]
        let worker = {
            let stop_c = Arc::clone(&stop_flag);
            let alive_c = Arc::clone(&alive_flag);
            let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(), AudioError>>(1);
            let name = match &kind {
                WasapiCaptureKind::Microphone { .. } => "chulives-wasapi-mic",
                WasapiCaptureKind::ProcessIncludeTree { .. } => "chulives-wasapi-proc-inc",
                WasapiCaptureKind::ProcessExcludeTree { .. } => "chulives-wasapi-proc-exc",
                WasapiCaptureKind::EndpointLoopback { .. } => "chulives-wasapi-loopback",
            };
            let handle = std::thread::Builder::new()
                .name(name.into())
                .spawn(move || {
                    win_wasapi::run_capture_thread(kind, producer, stop_c, alive_c, init_tx);
                })
                .map_err(|e| AudioError::Wasapi(format!("spawn audio thread: {e}")))?;

            match init_rx.recv() {
                Ok(Ok(())) => Some(handle),
                Ok(Err(err)) => {
                    let _ = handle.join();
                    return Err(err);
                }
                Err(_) => {
                    let _ = handle.join();
                    return Err(AudioError::Wasapi(
                        "audio capture thread exited early".into(),
                    ));
                }
            }
        };

        #[cfg(not(windows))]
        let worker: Option<JoinHandle<()>> = {
            let _ = (kind, producer);
            return Err(AudioError::UnsupportedPlatform);
        };

        Ok(Self {
            stop_flag,
            alive_flag,
            worker,
        })
    }

    pub fn is_alive(&self) -> bool {
        self.alive_flag.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WasapiCaptureStream {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Low-latency WASAPI render player for decoded remote WebRTC streams.
pub struct WasapiPlayer {
    producer: parking_lot::Mutex<HeapProd<f32>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl WasapiPlayer {
    pub fn start(device_id: Option<String>) -> Result<Self, AudioError> {
        // Bounded 250 ms playback ring buffer (48kHz * 2ch * 0.25s = 24,000 floats).
        let rb = ringbuf::HeapRb::<f32>::new(24_000);
        let (prod, cons) = ringbuf::traits::Split::split(rb);
        let stop_flag = Arc::new(AtomicBool::new(false));

        #[cfg(windows)]
        let worker = {
            let stop_c = Arc::clone(&stop_flag);
            let handle = std::thread::Builder::new()
                .name("chulives-wasapi-play".into())
                .spawn(move || {
                    win_wasapi::run_playback_thread(device_id, cons, stop_c);
                })
                .map_err(|e| AudioError::Wasapi(format!("spawn playback thread: {e}")))?;
            Some(handle)
        };

        #[cfg(not(windows))]
        let worker = {
            let _ = (device_id, cons);
            None
        };

        Ok(Self {
            producer: parking_lot::Mutex::new(prod),
            stop_flag,
            worker,
        })
    }

    /// Pushes 48 kHz stereo f32 PCM into the bounded render ring buffer (non-blocking).
    pub fn push_stereo_48k(&self, samples: &[f32]) {
        if let Some(mut prod) = self.producer.try_lock() {
            let _ = prod.push_slice(samples);
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WasapiPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod win_wasapi {
    use super::*;
    use std::ffi::c_void;

    use crossbeam_channel::Sender;
    use ringbuf::HeapCons;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, ActivateAudioInterfaceAsync,
        IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
        IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
        IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
        AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IAgileObject,
        IAgileObject_Impl, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
    use windows::Win32::System::Variant::VT_BLOB;
    use windows_core::{implement, IUnknown, Interface, GUID, PCWSTR, PROPVARIANT};

    use crate::resampler::{SampleFormat, StreamResampler};
    use crate::MIXER_SAMPLE_RATE;

    const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;

    #[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
    struct ActivationHandler {
        event: HANDLE,
    }

    // SAFETY: Win32 manual-reset HANDLE is thread-safe for SetEvent.
    unsafe impl Send for ActivationHandler {}
    unsafe impl Sync for ActivationHandler {}

    impl IAgileObject_Impl for ActivationHandler_Impl {}

    impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
        fn ActivateCompleted(
            &self,
            _activateoperation: Option<&IActivateAudioInterfaceAsyncOperation>,
        ) -> windows_core::Result<()> {
            unsafe {
                let _ = SetEvent(self.event);
            }
            Ok(())
        }
    }

    fn activate_process_loopback(pid: u32, include: bool) -> Result<IAudioClient, AudioError> {
        if !chulives_core::winver::detect_windows_version().supports_process_loopback() {
            return Err(AudioError::ProcessLoopbackUnsupported);
        }

        let mode = if include {
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
        } else {
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
        };

        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: mode,
                },
            },
        };

        #[repr(C)]
        struct RawBlobPropVariant {
            vt: u16,
            w_reserved1: u16,
            w_reserved2: u16,
            w_reserved3: u16,
            cb_size: u32,
            #[cfg(target_pointer_width = "64")]
            _pad: u32,
            p_blob_data: *mut u8,
        }
        const _: () = assert!(
            std::mem::size_of::<RawBlobPropVariant>() == std::mem::size_of::<PROPVARIANT>()
        );

        let raw_prop = RawBlobPropVariant {
            vt: VT_BLOB.0,
            w_reserved1: 0,
            w_reserved2: 0,
            w_reserved3: 0,
            cb_size: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            #[cfg(target_pointer_width = "64")]
            _pad: 0,
            p_blob_data: &mut params as *mut _ as *mut u8,
        };

        unsafe {
            let event = CreateEventW(None, true, false, None)
                .map_err(|e| AudioError::Wasapi(format!("CreateEventW: {e}")))?;
            let handler: IActivateAudioInterfaceCompletionHandler =
                ActivationHandler { event }.into();

            let op = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&raw_prop as *const RawBlobPropVariant as *const PROPVARIANT),
                &handler,
            )
            .map_err(|e| {
                let _ = CloseHandle(event);
                AudioError::Wasapi(format!("ActivateAudioInterfaceAsync(pid={pid}): {e}"))
            })?;

            // Wait up to 3 seconds for COM activation callback.
            let wait = WaitForSingleObject(event, 3_000);
            let _ = CloseHandle(event);
            if wait != WAIT_OBJECT_0 {
                return Err(AudioError::Wasapi(format!(
                    "ActivateAudioInterfaceAsync timed out for pid={pid}"
                )));
            }

            let mut hr = windows_core::HRESULT(0);
            let mut unk: Option<IUnknown> = None;
            op.GetActivateResult(&mut hr, &mut unk)
                .map_err(|e| AudioError::Wasapi(format!("GetActivateResult: {e}")))?;
            hr.ok().map_err(|e| {
                AudioError::Wasapi(format!("Process loopback activation HR(pid={pid}): {e}"))
            })?;

            let client: IAudioClient = unk
                .ok_or_else(|| AudioError::Wasapi("null activated audio interface".into()))?
                .cast()
                .map_err(|e| AudioError::Wasapi(format!("cast IAudioClient: {e}")))?;
            Ok(client)
        }
    }

    fn open_device_client(
        is_capture: bool,
        device_id: Option<&str>,
    ) -> Result<IAudioClient, AudioError> {
        let flow = if is_capture { eCapture } else { eRender };
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| AudioError::Wasapi(format!("MMDeviceEnumerator: {e}")))?;

            let device: IMMDevice = if let Some(id) = device_id {
                let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                enumerator
                    .GetDevice(PCWSTR(wide.as_ptr()))
                    .or_else(|_| enumerator.GetDefaultAudioEndpoint(flow, eConsole))
            } else {
                enumerator.GetDefaultAudioEndpoint(flow, eConsole)
            }
            .map_err(|e| AudioError::DeviceLost(format!("audio endpoint unavailable: {e}")))?;

            device
                .Activate(CLSCTX_ALL, None)
                .map_err(|e| AudioError::Wasapi(format!("IMMDevice::Activate: {e}")))
        }
    }

    fn float32_stereo_48k_format() -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT_TAG,
            nChannels: 2,
            nSamplesPerSec: MIXER_SAMPLE_RATE,
            nAvgBytesPerSec: MIXER_SAMPLE_RATE * 2 * 4,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        }
    }

    fn inspect_wave_format(fmt_ptr: *const WAVEFORMATEX) -> (u32, usize, SampleFormat) {
        let fmt = unsafe { *fmt_ptr };
        let rate = fmt.nSamplesPerSec;
        let ch = fmt.nChannels as usize;
        let sample_fmt = if fmt.wFormatTag == WAVE_FORMAT_IEEE_FLOAT_TAG {
            SampleFormat::Float32
        } else if fmt.wFormatTag == WAVE_FORMAT_PCM as u16 {
            if fmt.wBitsPerSample == 16 {
                SampleFormat::Int16
            } else {
                SampleFormat::Int32
            }
        } else if fmt.wFormatTag as u32 == WAVE_FORMAT_EXTENSIBLE {
            let ext = unsafe { *(fmt_ptr as *const WAVEFORMATEXTENSIBLE) };
            let sub: GUID = unsafe { std::ptr::read_unaligned(std::ptr::addr_of!(ext.SubFormat)) };
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                SampleFormat::Float32
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM && fmt.wBitsPerSample == 16 {
                SampleFormat::Int16
            } else {
                SampleFormat::Int32
            }
        } else {
            SampleFormat::Float32
        };
        (rate, ch, sample_fmt)
    }

    pub fn run_capture_thread(
        kind: WasapiCaptureKind,
        mut producer: HeapProd<f32>,
        stop_flag: Arc<AtomicBool>,
        alive_flag: Arc<AtomicBool>,
        init_tx: Sender<Result<(), AudioError>>,
    ) {
        let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };

        let setup = (|| -> Result<(IAudioClient, IAudioCaptureClient, HANDLE, StreamResampler), AudioError> {
            let (client, is_process_loopback, is_loopback) = match &kind {
                WasapiCaptureKind::ProcessIncludeTree { pid } => {
                    (activate_process_loopback(*pid, true)?, true, true)
                }
                WasapiCaptureKind::ProcessExcludeTree { pid } => {
                    (activate_process_loopback(*pid, false)?, true, true)
                }
                WasapiCaptureKind::EndpointLoopback { device_id } => {
                    (open_device_client(false, device_id.as_deref())?, false, true)
                }
                WasapiCaptureKind::Microphone { device_id } => {
                    (open_device_client(true, device_id.as_deref())?, false, false)
                }
            };

            let event = unsafe { CreateEventW(None, false, false, None) }
                .map_err(|e| AudioError::Wasapi(format!("CreateEventW: {e}")))?;

            let mut flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
            if is_loopback {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }

            let resampler = if is_process_loopback {
                // Process loopback virtual device does not implement GetMixFormat; specify 48kHz f32 stereo directly.
                let wf = float32_stereo_48k_format();
                unsafe {
                    client.Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        flags,
                        400_000, // 40 ms buffer duration (100ns units)
                        0,
                        &wf,
                        None,
                    )
                }
                .map_err(|e| {
                    let _ = unsafe { CloseHandle(event) };
                    AudioError::Wasapi(format!("IAudioClient::Initialize(process loopback): {e}"))
                })?;
                StreamResampler::new(MIXER_SAMPLE_RATE, 2, SampleFormat::Float32)
            } else {
                let mix_ptr = unsafe { client.GetMixFormat() }.map_err(|e| {
                    let _ = unsafe { CloseHandle(event) };
                    AudioError::Wasapi(format!("GetMixFormat: {e}"))
                })?;
                let (rate, ch, sfmt) = inspect_wave_format(mix_ptr);
                let init_res = unsafe {
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 400_000, 0, mix_ptr, None)
                };
                unsafe { CoTaskMemFree(Some(mix_ptr as *const c_void)) };
                init_res.map_err(|e| {
                    let _ = unsafe { CloseHandle(event) };
                    AudioError::Wasapi(format!("IAudioClient::Initialize: {e}"))
                })?;
                StreamResampler::new(rate, ch, sfmt)
            };

            unsafe { client.SetEventHandle(event) }.map_err(|e| {
                let _ = unsafe { CloseHandle(event) };
                AudioError::Wasapi(format!("SetEventHandle: {e}"))
            })?;

            let capture: IAudioCaptureClient = unsafe { client.GetService() }.map_err(|e| {
                let _ = unsafe { CloseHandle(event) };
                AudioError::Wasapi(format!("GetService<IAudioCaptureClient>: {e}"))
            })?;

            unsafe { client.Start() }.map_err(|e| {
                let _ = unsafe { CloseHandle(event) };
                AudioError::Wasapi(format!("IAudioClient::Start: {e}"))
            })?;

            Ok((client, capture, event, resampler))
        })();

        let (client, capture, event, mut resampler) = match setup {
            Ok(v) => {
                let _ = init_tx.send(Ok(()));
                v
            }
            Err(err) => {
                alive_flag.store(false, Ordering::SeqCst);
                let _ = init_tx.send(Err(err));
                if com_hr.is_ok() {
                    unsafe { CoUninitialize() };
                }
                return;
            }
        };

        // Preallocated reusable scratch buffers: ZERO heap allocations inside the capture loop!
        let mut resampled = Vec::<f32>::with_capacity(8192);
        let silence_block = [0.0f32; 1920];
        let bytes_per_frame = resampler.channels() * 4;

        while !stop_flag.load(Ordering::Relaxed) {
            unsafe {
                let _ = WaitForSingleObject(event, 40);
            }
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }

            loop {
                let next_frames = match unsafe { capture.GetNextPacketSize() } {
                    Ok(n) => n,
                    Err(e) => {
                        let code = e.code();
                        if code == AUDCLNT_E_DEVICE_INVALIDATED
                            || code == AUDCLNT_E_SERVICE_NOT_RUNNING
                        {
                            tracing::warn!(kind = ?kind, "WASAPI audio endpoint lost/invalidated");
                            alive_flag.store(false, Ordering::SeqCst);
                            stop_flag.store(true, Ordering::SeqCst);
                        }
                        break;
                    }
                };
                if next_frames == 0 {
                    break;
                }

                let mut data_ptr = std::ptr::null_mut();
                let mut frames_avail = 0u32;
                let mut flags = 0u32;
                let hr = unsafe {
                    capture.GetBuffer(&mut data_ptr, &mut frames_avail, &mut flags, None, None)
                };
                if let Err(e) = hr {
                    let code = e.code();
                    if code == AUDCLNT_E_DEVICE_INVALIDATED || code == AUDCLNT_E_SERVICE_NOT_RUNNING
                    {
                        alive_flag.store(false, Ordering::SeqCst);
                        stop_flag.store(true, Ordering::SeqCst);
                    }
                    break;
                }

                let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
                if is_silent || data_ptr.is_null() {
                    let out_frames = ((frames_avail as u64 * MIXER_SAMPLE_RATE as u64)
                        / resampler.src_rate().max(1) as u64)
                        as usize;
                    let mut remaining = out_frames * 2;
                    while remaining > 0 {
                        let chunk = remaining.min(silence_block.len());
                        let _ = producer.push_slice(&silence_block[..chunk]);
                        remaining -= chunk;
                    }
                } else {
                    let byte_len = frames_avail as usize * bytes_per_frame;
                    let raw = unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                    resampler.process_bytes(raw, frames_avail as usize, &mut resampled);
                    if !resampled.is_empty() {
                        // Bounded non-blocking push: if mixer lagged, excess samples drop cleanly.
                        let _ = producer.push_slice(&resampled);
                    }
                }

                let _ = unsafe { capture.ReleaseBuffer(frames_avail) };
            }
        }

        unsafe {
            let _ = client.Stop();
            let _ = CloseHandle(event);
            if com_hr.is_ok() {
                CoUninitialize();
            }
        }
        alive_flag.store(false, Ordering::SeqCst);
    }

    pub fn run_playback_thread(
        device_id: Option<String>,
        mut consumer: HeapCons<f32>,
        stop_flag: Arc<AtomicBool>,
    ) {
        let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let Ok(client) = open_device_client(false, device_id.as_deref()) else {
            if com_hr.is_ok() {
                unsafe { CoUninitialize() };
            }
            return;
        };

        let wf = float32_stereo_48k_format();
        let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else {
            if com_hr.is_ok() {
                unsafe { CoUninitialize() };
            }
            return;
        };

        let init = unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                400_000,
                0,
                &wf,
                None,
            )
        };
        if init.is_err() {
            unsafe {
                let _ = CloseHandle(event);
                if com_hr.is_ok() {
                    CoUninitialize();
                }
            }
            return;
        }

        let _ = unsafe { client.SetEventHandle(event) };
        let Ok(buffer_frames) = (unsafe { client.GetBufferSize() }) else {
            unsafe {
                let _ = CloseHandle(event);
                if com_hr.is_ok() {
                    CoUninitialize();
                }
            }
            return;
        };
        let Ok(render): Result<IAudioRenderClient, _> = (unsafe { client.GetService() }) else {
            unsafe {
                let _ = CloseHandle(event);
                if com_hr.is_ok() {
                    CoUninitialize();
                }
            }
            return;
        };

        if unsafe { client.Start() }.is_err() {
            unsafe {
                let _ = CloseHandle(event);
                if com_hr.is_ok() {
                    CoUninitialize();
                }
            }
            return;
        }

        while !stop_flag.load(Ordering::Relaxed) {
            unsafe {
                let _ = WaitForSingleObject(event, 30);
            }
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let Ok(padding) = (unsafe { client.GetCurrentPadding() }) else {
                break;
            };
            let avail = buffer_frames.saturating_sub(padding);
            if avail == 0 {
                continue;
            }
            let Ok(ptr) = (unsafe { render.GetBuffer(avail) }) else {
                break;
            };
            let out =
                unsafe { std::slice::from_raw_parts_mut(ptr as *mut f32, avail as usize * 2) };
            let read = consumer.pop_slice(out);
            if read < out.len() {
                out[read..].fill(0.0);
            }
            // Prevent stale latency buildup if packets burst.
            if consumer.occupied_len() > 14_400 {
                let _ = consumer.skip(consumer.occupied_len() - 4_800);
            }
            let _ = unsafe { render.ReleaseBuffer(avail, 0) };
        }

        unsafe {
            let _ = client.Stop();
            let _ = CloseHandle(event);
            if com_hr.is_ok() {
                CoUninitialize();
            }
        }
    }
}
