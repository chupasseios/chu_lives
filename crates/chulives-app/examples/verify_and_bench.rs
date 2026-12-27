//! Live Windows hardware verification & benchmark harness for CHULIVES.
//! Exercises real WGC + D3D11 GPU capture, Media Foundation Hardware H.264 (NVENC/QSV/AMF),
//! WASAPI Process Loopback (Modes A, B, and C), real RAM/CPU/latency telemetry, and
//! optional E2E signaling + WebRTC against a live `screen-share` server.

use std::time::{Duration, Instant};

use chulives_audio::{
    enumerate_audio_apps, enumerate_capture_devices, enumerate_render_devices, AudioEngine,
};
use chulives_capture::{
    enable_per_monitor_dpi_awareness, enumerate_monitors, enumerate_windows, CaptureConfig,
    CaptureSession,
};
use chulives_core::config::{
    AppSettings, AudioCaptureMode, AudioSettings, EncoderPreference, QualityPreset,
    ResolutionPreset, VideoSettings,
};
use chulives_core::metrics::format_bitrate;
use chulives_core::winver::detect_windows_version;
use chulives_encode::{detect_available_encoders, VideoEncoderConfig, VideoEncoderPipeline};
use chulives_transport::{RoomSessionHandle, SessionCommand};

#[cfg(windows)]
fn process_memory_mb() -> f64 {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut pmc = PROCESS_MEMORY_COUNTERS::default();
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    if ok.is_ok() {
        pmc.WorkingSetSize as f64 / (1024.0 * 1024.0)
    } else {
        0.0
    }
}

#[cfg(windows)]
fn process_cpu_time_ms() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut create = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut create,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .is_ok()
    {
        let k = ((kernel.dwHighDateTime as u64) << 32) | kernel.dwLowDateTime as u64;
        let u = ((user.dwHighDateTime as u64) << 32) | user.dwLowDateTime as u64;
        (k + u) as f64 / 10_000.0
    } else {
        0.0
    }
}

fn query_nvidia_gpu_util() -> String {
    let out = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=utilization.gpu,utilization.encoder,memory.used",
            "--format=csv,noheader,nounits",
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => "N/A".into(),
    }
}

fn run_video_bench(
    label: &str,
    max_short_side: u32,
    fps: u32,
    bitrate_bps: u32,
    duration_secs: u64,
) {
    let monitors = enumerate_monitors();
    let Some(mon) = monitors.first() else {
        println!("[{label}] No monitor found!");
        return;
    };
    let source = mon.to_source();
    let cfg = CaptureConfig {
        source: source.clone(),
        max_short_side: Some(max_short_side),
        target_fps: fps,
        capture_cursor: true,
        preview_max_width: 640,
        preview_fps: 15,
    };

    let mut capture = CaptureSession::start(cfg).expect("CaptureSession::start");
    let (out_w, out_h) = match max_short_side {
        720 => (1280, 720),
        1080 => (1920, 1080),
        _ => (1280, 720),
    };
    let enc_cfg = VideoEncoderConfig {
        width: out_w,
        height: out_h,
        fps,
        bitrate_bps,
        preference: EncoderPreference::Auto,
    };
    let mut encoder = VideoEncoderPipeline::start(
        std::sync::Arc::clone(capture.d3d()),
        enc_cfg,
        capture.frame_receiver(),
    )
    .expect("VideoEncoderPipeline::start");

    let pkt_rx = encoder.packet_receiver();
    let prev_rx = capture.preview_receiver();

    let cpu_start = process_cpu_time_ms();
    let wall_start = Instant::now();
    let mut total_bytes = 0u64;
    let mut total_pkts = 0u64;
    let mut keyframes = 0u64;
    let mut previews = 0u64;
    let mut latencies = Vec::<f32>::new();
    let mut peak_ram = process_memory_mb();
    let mut gpu_sample = String::new();

    while wall_start.elapsed() < Duration::from_secs(duration_secs) {
        while let Ok(pkt) = pkt_rx.try_recv() {
            total_bytes += pkt.data.len() as u64;
            total_pkts += 1;
            if pkt.is_keyframe {
                keyframes += 1;
            }
            latencies.push(pkt.encode_latency_ms);
        }
        while prev_rx.try_recv().is_ok() {
            previews += 1;
        }
        let ram = process_memory_mb();
        if ram > peak_ram {
            peak_ram = ram;
        }
        if gpu_sample.is_empty() && wall_start.elapsed() >= Duration::from_secs(duration_secs / 2) {
            gpu_sample = query_nvidia_gpu_util();
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let elapsed = wall_start.elapsed().as_secs_f64();
    let cpu_delta_ms = process_cpu_time_ms() - cpu_start;
    let logical_cpus = std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(1.0);
    let cpu_pct = (cpu_delta_ms / (elapsed * 1000.0 * logical_cpus)) * 100.0;

    let info = encoder.runtime_info();
    let cap_frames = capture.frames_captured();
    let cap_drop = capture.frames_dropped();
    let enc_drop = encoder.frames_dropped();

    latencies.sort_by(|a, b| a.total_cmp(b));
    let avg_lat = if latencies.is_empty() {
        0.0
    } else {
        latencies.iter().sum::<f32>() / latencies.len() as f32
    };
    let p95_lat = if latencies.is_empty() {
        0.0
    } else {
        latencies[(latencies.len() as f64 * 0.95) as usize % latencies.len()]
    };
    let eff_bps = ((total_bytes as f64 * 8.0) / elapsed) as u64;

    println!(
        "BENCH [{label}] encoder='{}' hw={} size={}x{} | captured={} ({:.1} fps, drop={}) | encoded={} ({:.1} fps, drop={}, keys={}) | previews={} | bitrate={} | lat_avg={:.2}ms lat_p95={:.2}ms | RAM={:.1}MB | CPU={:.2}% | GPU(util%,enc%,vramMB)=[{}]",
        info.active_name,
        info.is_hardware,
        info.width,
        info.height,
        cap_frames,
        cap_frames as f64 / elapsed,
        cap_drop,
        total_pkts,
        total_pkts as f64 / elapsed,
        enc_drop,
        keyframes,
        previews,
        format_bitrate(eff_bps),
        avg_lat,
        p95_lat,
        peak_ram,
        cpu_pct,
        gpu_sample
    );

    encoder.stop();
    capture.stop();
    std::thread::sleep(Duration::from_millis(250));
    println!("  -> Post-stop RAM: {:.1} MB", process_memory_mb());
}

fn run_audio_modes_check() {
    println!("\n=== AUDIO MODES VERIFICATION ===");
    let renders = enumerate_render_devices();
    let captures = enumerate_capture_devices();
    let apps = enumerate_audio_apps(None);
    println!(
        "Render devices: {} | Capture devices: {} | Detected audio apps: {}",
        renders.len(),
        captures.len(),
        apps.len()
    );
    for a in apps.iter().take(6) {
        println!(
            "  App: {} ({}) roots={:?} session={}",
            a.display_name, a.exe_key, a.root_pids, a.has_audio_session
        );
    }

    let windows = enumerate_windows();
    let target_win = windows.iter().find(|w| !w.is_minimized);

    // 1) Mode A: Single-app capture
    let mut mode_a = AudioSettings {
        mode: AudioCaptureMode::SingleApp,
        follow_captured_window: true,
        mic_enabled: false,
        ..Default::default()
    };
    let (wpid, wexe) = target_win
        .map(|w| (Some(w.pid), Some(w.exe_name.clone())))
        .unwrap_or((Some(std::process::id()), Some("explorer.exe".into())));
    let mut eng = AudioEngine::start(mode_a.clone(), wpid, wexe).expect("AudioEngine Mode A");
    std::thread::sleep(Duration::from_millis(900));
    let mut pkts_a = 0;
    while eng.packet_receiver().try_recv().is_ok() {
        pkts_a += 1;
    }
    println!(
        "Mode A status: '{}' | Opus packets emitted in ~0.9s: {}",
        eng.status().strategy.summary(),
        pkts_a
    );

    // 2) Mode B (1 excluded app -> native EXCLUDE_TARGET_PROCESS_TREE if running, else endpoint loopback)
    mode_a.mode = AudioCaptureMode::SystemWithExclusions;
    mode_a.excluded_apps = vec![apps
        .first()
        .map(|a| a.exe_key.clone())
        .unwrap_or_else(|| "discord.exe".into())];
    eng.update_settings(mode_a.clone());
    std::thread::sleep(Duration::from_millis(900));
    let mut pkts_b1 = 0;
    while eng.packet_receiver().try_recv().is_ok() {
        pkts_b1 += 1;
    }
    println!(
        "Mode B (1 excl) status: '{}' | Opus packets: {}",
        eng.status().strategy.summary(),
        pkts_b1
    );

    // 3) Mode B (2+ excluded apps -> dynamic multi-include mix) + Mode C mic enabled
    if apps.len() >= 2 {
        mode_a.excluded_apps = vec![apps[0].exe_key.clone(), apps[1].exe_key.clone()];
    } else {
        mode_a.excluded_apps = vec!["discord.exe".into(), "spotify.exe".into()];
    }
    mode_a.mic_enabled = !captures.is_empty();
    eng.update_settings(mode_a);
    std::thread::sleep(Duration::from_millis(900));
    let mut pkts_b2 = 0;
    while eng.packet_receiver().try_recv().is_ok() {
        pkts_b2 += 1;
    }
    let st = eng.status();
    println!(
        "Mode B (multi) + Mode C status: '{}' | mic_active={} | warning={:?} | Opus packets: {}",
        st.strategy.summary(),
        st.mic_active,
        st.warning,
        pkts_b2
    );

    eng.stop();
    println!("AudioEngine stopped cleanly.");
}

fn run_e2e_server_check(server_url: &str) {
    println!("\n=== E2E SIGNALING + WEBRTC CHECK ({server_url}) ===");
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    let monitors = enumerate_monitors();
    let source = monitors[0].to_source();

    let host = RoomSessionHandle::spawn(rt.handle(), AppSettings::default());
    host.send(SessionCommand::CreateRoom {
        server_url: server_url.to_string(),
        nickname: "CHULIVES-Host".into(),
    });

    // Wait for room creation
    let mut room_code = String::new();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(100));
        let snap = host.snapshot();
        if let Some(ref r) = snap.room {
            room_code = r.code.clone();
            println!(
                "Host created room: {} (mode={:?}, selfId={:?})",
                room_code, snap.public_config.mode, snap.self_id
            );
            break;
        }
    }
    assert!(
        !room_code.is_empty(),
        "Host failed to create room on screen-share server"
    );

    // Start live broadcast from Host (WGC + Hardware NVENC + WASAPI Audio)
    host.send(SessionCommand::StartBroadcast {
        source,
        video: VideoSettings {
            resolution: ResolutionPreset::P720,
            quality: QualityPreset::Auto,
            ..Default::default()
        },
        audio: AudioSettings {
            mode: AudioCaptureMode::SystemWithExclusions,
            excluded_apps: vec!["discord.exe".into()],
            ..Default::default()
        },
    });

    // Spawn second CHULIVES viewer joining the exact same room
    let viewer = RoomSessionHandle::spawn(rt.handle(), AppSettings::default());
    viewer.send(SessionCommand::JoinRoom {
        server_url: server_url.to_string(),
        code: room_code.clone(),
        nickname: "CHULIVES-Viewer".into(),
        pin: None,
    });

    let mut host_id = String::new();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(100));
        let vsnap = viewer.snapshot();
        if let Some(ref r) = vsnap.room {
            if r.participants.len() >= 2 {
                host_id = r
                    .participants
                    .iter()
                    .find(|p| p.nickname == "CHULIVES-Host")
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                println!(
                    "Viewer joined room {} with {} participants",
                    r.code,
                    r.participants.len()
                );
                break;
            }
        }
    }
    assert!(!host_id.is_empty(), "Viewer did not see Host in room");

    // Viewer clicks "Assistir" (on-demand watch signal!) & sends a chat message
    viewer.send(SessionCommand::ToggleWatch {
        peer_id: host_id,
        kind: chulives_core::protocol::ShareKind::Screen,
    });
    viewer.send(SessionCommand::SendChat("Teste E2E CHULIVES!".into()));

    // Wait up to 6 seconds for WebRTC ICE+DTLS+SRTP video frame to arrive & decode on Viewer!
    let mut got_remote_frame = false;
    let mut got_chat = false;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(100));
        let frames = viewer.remote_frames();
        if !frames.is_empty() {
            let f = frames.values().next().unwrap();
            println!(
                "E2E SUCCESS: Viewer decoded real WebRTC H.264 video frame {}x{} from Host!",
                f.width, f.height
            );
            got_remote_frame = true;
            break;
        }
        if host
            .snapshot()
            .messages
            .iter()
            .any(|m| m.text == "Teste E2E CHULIVES!")
        {
            got_chat = true;
        }
    }
    let hsnap = host.snapshot();
    if hsnap
        .messages
        .iter()
        .any(|m| m.text == "Teste E2E CHULIVES!")
    {
        got_chat = true;
    }
    println!(
        "Host metrics during E2E: state={:?}, encoder='{}', encoded={}, bitrate={}, peer_states={:?}, chat_ok={}",
        hsnap.metrics.state,
        hsnap.metrics.encoder_name,
        hsnap.metrics.frames_encoded,
        hsnap.metrics.formatted_bitrate(),
        hsnap.peer_states,
        got_chat
    );

    host.send(SessionCommand::StopBroadcast);
    std::thread::sleep(Duration::from_millis(200));
    host.send(SessionCommand::LeaveRoom);
    viewer.send(SessionCommand::LeaveRoom);
    std::thread::sleep(Duration::from_millis(200));
    host.send(SessionCommand::Shutdown);
    viewer.send(SessionCommand::Shutdown);
    std::thread::sleep(Duration::from_millis(200));

    assert!(got_chat, "Chat round-trip failed");
    assert!(
        got_remote_frame,
        "Viewer did not receive decoded WebRTC H.264 video frame from Host!"
    );
}

fn main() {
    enable_per_monitor_dpi_awareness();
    let win_ver = detect_windows_version();
    println!("=== CHULIVES HARDWARE VERIFICATION & BENCHMARK ===");
    println!("OS: {}", win_ver.display_name());
    println!(
        "Features: WGC={} CursorToggle={} ProcessLoopback={} Borderless={}",
        win_ver.supports_wgc(),
        win_ver.supports_cursor_toggle(),
        win_ver.supports_process_loopback(),
        win_ver.supports_borderless_capture()
    );
    println!(
        "Idle baseline RAM (headless process): {:.1} MB",
        process_memory_mb()
    );

    let encoders = detect_available_encoders();
    println!("Detected H.264 encoders:");
    for e in &encoders {
        println!(
            "  - {} (hw={}, kind={:?})",
            e.name, e.is_hardware, e.backend
        );
    }

    let monitors = enumerate_monitors();
    println!("Monitors ({}):", monitors.len());
    for m in &monitors {
        println!(
            "  - {} {}x{} DPI {}% primary={}",
            m.name, m.width, m.height, m.dpi_percent, m.is_primary
        );
    }
    println!("Open capturable windows: {}", enumerate_windows().len());

    println!("\n=== VIDEO CAPTURE + HARDWARE ENCODE BENCHMARKS (5s each) ===");
    run_video_bench("720p30", 720, 30, 2_700_000, 5);
    run_video_bench("1080p30", 1080, 30, 6_000_000, 5);
    run_video_bench("1080p60", 1080, 60, 10_000_000, 5);

    run_audio_modes_check();

    if let Some(url) = std::env::args().nth(1) {
        run_e2e_server_check(&url);
    }
}
