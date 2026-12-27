//! Windows Graphics Capture (WGC) session driver running on a dedicated capture
//! thread with bounded frame channels, live hot-swap source switching, cursor
//! toggle, resolution-change recovery, and closed/minimized window detection.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender, TrySendError};

use crate::{
    CaptureConfig, CaptureError, CaptureSource, D3D11Context, GpuVideoFrame, PreviewFrame,
};

#[derive(Debug, Clone)]
pub enum CaptureCommand {
    SwitchSource(CaptureSource),
    SetCaptureCursor(bool),
    UpdateOutput {
        max_short_side: Option<u32>,
        target_fps: u32,
    },
    Stop,
}

#[derive(Debug, Clone)]
pub enum CaptureEvent {
    Started {
        source_label: String,
        src_width: u32,
        src_height: u32,
        out_width: u32,
        out_height: u32,
    },
    ResolutionChanged {
        src_width: u32,
        src_height: u32,
        out_width: u32,
        out_height: u32,
    },
    SourceMinimized(bool),
    SourceClosed {
        reason: String,
    },
    Error(String),
}

pub struct CaptureSession {
    d3d: Arc<D3D11Context>,
    cmd_tx: Sender<CaptureCommand>,
    frame_rx: Receiver<GpuVideoFrame>,
    preview_rx: Receiver<PreviewFrame>,
    event_rx: Receiver<CaptureEvent>,
    stop_flag: Arc<AtomicBool>,
    frames_captured: Arc<AtomicU64>,
    frames_dropped: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
}

impl CaptureSession {
    pub fn start(config: CaptureConfig) -> Result<Self, CaptureError> {
        let d3d = Arc::new(D3D11Context::new()?);
        Self::start_with_d3d(config, d3d)
    }

    pub fn start_with_d3d(
        config: CaptureConfig,
        d3d: Arc<D3D11Context>,
    ) -> Result<Self, CaptureError> {
        let win_ver = chulives_core::winver::detect_windows_version();
        if !win_ver.supports_wgc() {
            return Err(CaptureError::UnsupportedWindowsVersion);
        }

        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded(16);
        // Tight bounded frame queues prevent unbounded memory growth under encoder pressure.
        let (frame_tx, frame_rx) = crossbeam_channel::bounded(2);
        let (preview_tx, preview_rx) = crossbeam_channel::bounded(1);
        let (event_tx, event_rx) = crossbeam_channel::bounded(32);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let frames_captured = Arc::new(AtomicU64::new(0));
        let frames_dropped = Arc::new(AtomicU64::new(0));

        #[cfg(windows)]
        let worker = {
            let d3d_clone = Arc::clone(&d3d);
            let stop_clone = Arc::clone(&stop_flag);
            let cap_count = Arc::clone(&frames_captured);
            let drop_count = Arc::clone(&frames_dropped);
            let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(), CaptureError>>(1);

            let handle = std::thread::Builder::new()
                .name("chulives-wgc".into())
                .spawn(move || {
                    imp::run_capture_loop(
                        config, d3d_clone, cmd_rx, frame_tx, preview_tx, event_tx, stop_clone,
                        cap_count, drop_count, init_tx,
                    );
                })
                .map_err(|e| CaptureError::Wgc(format!("spawn capture thread: {e}")))?;

            match init_rx.recv() {
                Ok(Ok(())) => Some(handle),
                Ok(Err(err)) => {
                    let _ = handle.join();
                    return Err(err);
                }
                Err(_) => {
                    let _ = handle.join();
                    return Err(CaptureError::Wgc(
                        "capture thread exited during startup".into(),
                    ));
                }
            }
        };

        #[cfg(not(windows))]
        let worker: Option<JoinHandle<()>> = {
            let _ = (cmd_rx, frame_tx, preview_tx, event_tx, config);
            return Err(CaptureError::UnsupportedPlatform);
        };

        Ok(Self {
            d3d,
            cmd_tx,
            frame_rx,
            preview_rx,
            event_rx,
            stop_flag,
            frames_captured,
            frames_dropped,
            worker,
        })
    }

    pub fn d3d(&self) -> &Arc<D3D11Context> {
        &self.d3d
    }

    pub fn frame_receiver(&self) -> Receiver<GpuVideoFrame> {
        self.frame_rx.clone()
    }

    pub fn preview_receiver(&self) -> Receiver<PreviewFrame> {
        self.preview_rx.clone()
    }

    pub fn event_receiver(&self) -> Receiver<CaptureEvent> {
        self.event_rx.clone()
    }

    pub fn switch_source(&self, source: CaptureSource) {
        let _ = self.cmd_tx.try_send(CaptureCommand::SwitchSource(source));
    }

    pub fn set_capture_cursor(&self, enabled: bool) {
        let _ = self
            .cmd_tx
            .try_send(CaptureCommand::SetCaptureCursor(enabled));
    }

    pub fn update_output(&self, max_short_side: Option<u32>, target_fps: u32) {
        let _ = self.cmd_tx.try_send(CaptureCommand::UpdateOutput {
            max_short_side,
            target_fps,
        });
    }

    pub fn frames_captured(&self) -> u64 {
        self.frames_captured.load(Ordering::Relaxed)
    }

    pub fn frames_dropped(&self) -> u64 {
        self.frames_dropped.load(Ordering::Relaxed)
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.try_send(CaptureCommand::Stop);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::time::{Duration, Instant};

    use windows::Foundation::TypedEventHandler;
    use windows::Graphics::Capture::{
        Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
    };
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Graphics::SizeInt32;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_TEXTURE2D_DESC};
    use windows::Win32::Graphics::Gdi::HMONITOR;
    use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};
    use windows_core::{factory, IInspectable, Interface};

    use crate::gpu_processor::{GpuColorProcessor, PreviewReadback};

    struct ActiveWgc {
        _item: GraphicsCaptureItem,
        pool: Direct3D11CaptureFramePool,
        session: GraphicsCaptureSession,
        item_size: SizeInt32,
        closed_flag: Arc<AtomicBool>,
        frame_notify_rx: Receiver<()>,
    }

    impl ActiveWgc {
        fn close(self) {
            let _ = self.session.Close();
            let _ = self.pool.Close();
        }
    }

    fn create_capture_item(source: &CaptureSource) -> Result<GraphicsCaptureItem, CaptureError> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(|e| CaptureError::Wgc(format!("IGraphicsCaptureItemInterop: {e}")))?;

        match source {
            CaptureSource::Monitor { hmonitor, name, .. } => {
                let item: GraphicsCaptureItem = unsafe {
                    interop.CreateForMonitor(HMONITOR(*hmonitor as *mut core::ffi::c_void))
                }
                .map_err(|e| {
                    CaptureError::SourceUnavailable(format!("CreateForMonitor({name}): {e}"))
                })?;
                Ok(item)
            }
            CaptureSource::Window { hwnd, title, .. } => {
                let raw = HWND(*hwnd as *mut core::ffi::c_void);
                if !unsafe { IsWindow(raw) }.as_bool() {
                    return Err(CaptureError::SourceUnavailable(format!(
                        "Janela fechada: {title}"
                    )));
                }
                let item: GraphicsCaptureItem =
                    unsafe { interop.CreateForWindow(raw) }.map_err(|e| {
                        CaptureError::SourceUnavailable(format!("CreateForWindow({title}): {e}"))
                    })?;
                Ok(item)
            }
        }
    }

    fn start_wgc(
        source: &CaptureSource,
        d3d: &D3D11Context,
        capture_cursor: bool,
    ) -> Result<ActiveWgc, CaptureError> {
        let item = create_capture_item(source)?;
        let item_size = item
            .Size()
            .map_err(|e| CaptureError::Wgc(format!("GraphicsCaptureItem::Size: {e}")))?;
        let pool_size = SizeInt32 {
            Width: item_size.Width.max(16),
            Height: item_size.Height.max(16),
        };

        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &d3d.winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            pool_size,
        )
        .map_err(|e| CaptureError::Wgc(format!("CreateFreeThreaded: {e}")))?;

        let (notify_tx, frame_notify_rx) = crossbeam_channel::bounded::<()>(2);
        let _ = pool.FrameArrived(
            &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
                let _ = notify_tx.try_send(());
                Ok(())
            }),
        );

        let closed_flag = Arc::new(AtomicBool::new(false));
        let closed_clone = Arc::clone(&closed_flag);
        let _ = item.Closed(
            &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
                closed_clone.store(true, Ordering::SeqCst);
                Ok(())
            }),
        );

        let session = pool
            .CreateCaptureSession(&item)
            .map_err(|e| CaptureError::Wgc(format!("CreateCaptureSession: {e}")))?;

        let win_ver = chulives_core::winver::detect_windows_version();
        if win_ver.supports_cursor_toggle() {
            let _ = session.SetIsCursorCaptureEnabled(capture_cursor);
        }
        if win_ver.supports_borderless_capture() {
            // Optional on Win11+; silently ignored if policy requires border.
            let _ = session.SetIsBorderRequired(false);
        }

        session
            .StartCapture()
            .map_err(|e| CaptureError::Wgc(format!("StartCapture: {e}")))?;

        Ok(ActiveWgc {
            _item: item,
            pool,
            session,
            item_size: pool_size,
            closed_flag,
            frame_notify_rx,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_capture_loop(
        mut config: CaptureConfig,
        d3d: Arc<D3D11Context>,
        cmd_rx: Receiver<CaptureCommand>,
        frame_tx: Sender<GpuVideoFrame>,
        preview_tx: Sender<PreviewFrame>,
        event_tx: Sender<CaptureEvent>,
        stop_flag: Arc<AtomicBool>,
        frames_captured: Arc<AtomicU64>,
        frames_dropped: Arc<AtomicU64>,
        init_tx: Sender<Result<(), CaptureError>>,
    ) {
        let ro_init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();

        let mut color_proc = match GpuColorProcessor::new(Arc::clone(&d3d)) {
            Ok(p) => p,
            Err(err) => {
                let _ = init_tx.send(Err(err));
                if ro_init {
                    unsafe { RoUninitialize() };
                }
                return;
            }
        };
        let mut preview_proc = PreviewReadback::new(Arc::clone(&d3d)).ok();

        let mut active = match start_wgc(&config.source, &d3d, config.capture_cursor) {
            Ok(wgc) => wgc,
            Err(err) => {
                let _ = init_tx.send(Err(err));
                if ro_init {
                    unsafe { RoUninitialize() };
                }
                return;
            }
        };

        let (mut out_w, mut out_h) = config.compute_output_size(
            active.item_size.Width as u32,
            active.item_size.Height as u32,
        );
        let _ = event_tx.try_send(CaptureEvent::Started {
            source_label: config.source.display_label(),
            src_width: active.item_size.Width as u32,
            src_height: active.item_size.Height as u32,
            out_width: out_w,
            out_height: out_h,
        });
        let _ = init_tx.send(Ok(()));

        let session_start = Instant::now();
        let mut next_emit_at = Instant::now();
        let mut last_preview = Instant::now() - Duration::from_secs(1);
        let mut last_status_check = Instant::now();
        let mut was_minimized = false;
        let mut sequence = 0u64;

        while !stop_flag.load(Ordering::Relaxed) {
            // Drain control commands first for responsive hot-swaps and clean stop.
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    CaptureCommand::Stop => {
                        stop_flag.store(true, Ordering::SeqCst);
                        break;
                    }
                    CaptureCommand::SetCaptureCursor(enabled) => {
                        config.capture_cursor = enabled;
                        if chulives_core::winver::detect_windows_version().supports_cursor_toggle()
                        {
                            let _ = active.session.SetIsCursorCaptureEnabled(enabled);
                        }
                    }
                    CaptureCommand::UpdateOutput {
                        max_short_side,
                        target_fps,
                    } => {
                        config.max_short_side = max_short_side;
                        config.target_fps = target_fps.clamp(5, 60);
                        let (nw, nh) = config.compute_output_size(
                            active.item_size.Width as u32,
                            active.item_size.Height as u32,
                        );
                        if (nw, nh) != (out_w, out_h) {
                            out_w = nw;
                            out_h = nh;
                            let _ = event_tx.try_send(CaptureEvent::ResolutionChanged {
                                src_width: active.item_size.Width as u32,
                                src_height: active.item_size.Height as u32,
                                out_width: out_w,
                                out_height: out_h,
                            });
                        }
                    }
                    CaptureCommand::SwitchSource(new_source) => {
                        tracing::info!(source = %new_source.display_label(), "hot-swapping capture source");
                        match start_wgc(&new_source, &d3d, config.capture_cursor) {
                            Ok(next_wgc) => {
                                active.close();
                                active = next_wgc;
                                config.source = new_source;
                                was_minimized = false;
                                let (nw, nh) = config.compute_output_size(
                                    active.item_size.Width as u32,
                                    active.item_size.Height as u32,
                                );
                                out_w = nw;
                                out_h = nh;
                                let _ = event_tx.try_send(CaptureEvent::Started {
                                    source_label: config.source.display_label(),
                                    src_width: active.item_size.Width as u32,
                                    src_height: active.item_size.Height as u32,
                                    out_width: out_w,
                                    out_height: out_h,
                                });
                            }
                            Err(err) => {
                                let _ = event_tx.try_send(CaptureEvent::Error(err.to_string()));
                            }
                        }
                    }
                }
            }

            if stop_flag.load(Ordering::Relaxed) {
                break;
            }

            if active.closed_flag.load(Ordering::SeqCst) {
                let _ = event_tx.try_send(CaptureEvent::SourceClosed {
                    reason: "A janela ou monitor capturado foi fechado.".into(),
                });
                break;
            }

            // Periodically check minimized / closed HWND state (every 250ms, zero spin).
            if last_status_check.elapsed() >= Duration::from_millis(250) {
                last_status_check = Instant::now();
                if let CaptureSource::Window { hwnd, .. } = config.source {
                    let raw = HWND(hwnd as *mut core::ffi::c_void);
                    if !unsafe { IsWindow(raw) }.as_bool() {
                        let _ = event_tx.try_send(CaptureEvent::SourceClosed {
                            reason: "A janela capturada foi fechada.".into(),
                        });
                        break;
                    }
                    let minimized = unsafe { IsIconic(raw) }.as_bool();
                    if minimized != was_minimized {
                        was_minimized = minimized;
                        let _ = event_tx.try_send(CaptureEvent::SourceMinimized(minimized));
                    }
                }
            }

            // Wait efficiently for either a new WGC frame or a control tick (max 10ms).
            let _ = active
                .frame_notify_rx
                .recv_timeout(Duration::from_millis(10));

            // Drain to the most recent frame in the pool so we never accumulate stale latency.
            let mut latest_frame = None;
            while let Ok(frame) = active.pool.TryGetNextFrame() {
                latest_frame = Some(frame);
            }
            let Some(frame) = latest_frame else {
                continue;
            };

            let content_size = match frame.ContentSize() {
                Ok(s) => s,
                Err(_) => continue,
            };

            if content_size.Width <= 0 || content_size.Height <= 0 {
                continue;
            }

            // Handle dynamic resize / DPI / resolution changes.
            if content_size.Width != active.item_size.Width
                || content_size.Height != active.item_size.Height
            {
                let safe_size = SizeInt32 {
                    Width: content_size.Width.max(16),
                    Height: content_size.Height.max(16),
                };
                if active
                    .pool
                    .Recreate(
                        &d3d.winrt_device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        safe_size,
                    )
                    .is_ok()
                {
                    active.item_size = safe_size;
                    let (nw, nh) =
                        config.compute_output_size(safe_size.Width as u32, safe_size.Height as u32);
                    out_w = nw;
                    out_h = nh;
                    let _ = event_tx.try_send(CaptureEvent::ResolutionChanged {
                        src_width: safe_size.Width as u32,
                        src_height: safe_size.Height as u32,
                        out_width: out_w,
                        out_height: out_h,
                    });
                }
                continue;
            }

            // VSync-friendly frame rate pacing (2 ms phase tolerance prevents beating against 60 Hz DWM).
            let min_interval = Duration::from_secs_f64(1.0 / config.target_fps.max(1) as f64);
            let now = Instant::now();
            if now + Duration::from_millis(2) < next_emit_at {
                continue;
            }
            next_emit_at = (next_emit_at + min_interval).max(now);

            let surface = match frame.Surface() {
                Ok(s) => s,
                Err(_) => continue,
            };
            let access: IDirect3DDxgiInterfaceAccess = match surface.cast() {
                Ok(a) => a,
                Err(_) => continue,
            };
            let bgra_tex: ID3D11Texture2D = match unsafe { access.GetInterface() } {
                Ok(t) => t,
                Err(_) => continue,
            };

            let mut tex_desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { bgra_tex.GetDesc(&mut tex_desc) };
            let src_w = (content_size.Width as u32).min(tex_desc.Width);
            let src_h = (content_size.Height as u32).min(tex_desc.Height);

            // GPU-only scale + BGRA -> NV12 conversion (zero CPU copy!).
            let nv12_tex =
                match color_proc.convert_bgra_to_nv12(&bgra_tex, src_w, src_h, out_w, out_h) {
                    Ok(t) => t,
                    Err(err) => {
                        tracing::warn!(error = %err, "GPU BGRA->NV12 conversion failed");
                        continue;
                    }
                };

            // Throttled low-resolution UI preview readback.
            let preview_interval =
                Duration::from_secs_f64(1.0 / config.preview_fps.clamp(1, 30) as f64);
            if now.duration_since(last_preview) >= preview_interval {
                last_preview = now;
                if let Some(ref mut previewer) = preview_proc {
                    if let Ok((pw, ph, rgba)) = previewer.capture_preview_rgba(
                        &bgra_tex,
                        src_w,
                        src_h,
                        config.preview_max_width.clamp(160, 960),
                    ) {
                        let _ = preview_tx.try_send(PreviewFrame {
                            width: pw,
                            height: ph,
                            rgba: Arc::new(rgba),
                            captured_at: now,
                        });
                    }
                }
            }

            sequence += 1;
            frames_captured.fetch_add(1, Ordering::Relaxed);
            let timestamp_100ns = (now.duration_since(session_start).as_nanos() / 100) as i64;

            let gpu_frame = GpuVideoFrame {
                d3d: Arc::clone(&d3d),
                nv12_texture: nv12_tex,
                bgra_texture: None,
                width: out_w,
                height: out_h,
                timestamp_100ns,
                captured_at: now,
                sequence,
            };

            if let Err(TrySendError::Full(_)) = frame_tx.try_send(gpu_frame) {
                frames_dropped.fetch_add(1, Ordering::Relaxed);
            }
        }

        active.close();
        if ro_init {
            unsafe { RoUninitialize() };
        }
        tracing::info!("WGC capture thread exited cleanly");
    }
}
