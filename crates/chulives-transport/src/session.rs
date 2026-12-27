//! Unified async session orchestrator decoupling UI from capture, audio,
//! video encoding, signaling, and WebRTC networking.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chulives_audio::{AudioEngine, EncodedAudioPacket};
use chulives_capture::{CaptureConfig, CaptureEvent, CaptureSession, CaptureSource, PreviewFrame};
use chulives_core::config::{AppSettings, AudioSettings, VideoSettings};
use chulives_core::metrics::{RateMeter, StreamLifecycleState, StreamMetricsSnapshot};
use chulives_core::protocol::{
    same_channel, BanEntry, ChatMessage, ClientMessage, ErrorCode, MediaMode, Participant,
    PublicConfig, Publication, RoomState, ServerMessage, ShareKind, SignalPayload,
};
use chulives_encode::{EncodedVideoPacket, VideoEncoderConfig, VideoEncoderPipeline};
use parking_lot::RwLock;
use tokio::sync::mpsc;

use crate::sfu_client::SfuHttpClient;
use crate::signaling::{fetch_public_config, SignalingConnection, SignalingEvent, SignalingStatus};
use crate::thumbnail::{encode_thumbnail_data_url, THUMBNAIL_INTERVAL_SECS};
use crate::webrtc_engine::{WebRtcEngine, WebRtcEvent};

#[derive(Debug, Clone)]
pub struct RemoteTileFrame {
    pub peer_id: String,
    pub stream_id: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub updated_at: Instant,
}

#[derive(Debug, Clone)]
pub enum SessionCommand {
    CreateRoom {
        server_url: String,
        nickname: String,
    },
    JoinRoom {
        server_url: String,
        code: String,
        nickname: String,
        pin: Option<String>,
    },
    LeaveRoom,
    StartBroadcast {
        source: CaptureSource,
        video: VideoSettings,
        audio: AudioSettings,
    },
    StopBroadcast,
    SwitchCaptureSource(CaptureSource),
    UpdateVideoSettings(VideoSettings),
    UpdateAudioSettings(AudioSettings),
    SetDeafened(bool),
    ToggleWatch {
        peer_id: String,
        kind: ShareKind,
    },
    SendChat(String),
    ToggleLock,
    KickPeer(String),
    SetAdmin {
        id: String,
        admin: bool,
    },
    UnbanPeer(String),
    JoinChannel(Option<String>),
    CreateChannel(String),
    DeleteChannel(String),
    Rename(String),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum SessionEvent {
    PinRequired { room_code: String, invalid: bool },
    Notice(String),
    Error(String),
}

#[derive(Debug, Clone, Default)]
pub struct SessionSnapshot {
    pub signaling_status: Option<SignalingStatus>,
    pub public_config: PublicConfig,
    pub self_id: Option<String>,
    pub room: Option<RoomState>,
    pub bans: Vec<BanEntry>,
    pub messages: Vec<ChatMessage>,
    pub peer_states: HashMap<String, String>,
    pub watched_keys: HashSet<String>,
    pub is_broadcasting: bool,
    pub active_source_label: Option<String>,
    pub source_minimized: bool,
    pub audio_warning: Option<String>,
    pub metrics: StreamMetricsSnapshot,
    pub last_error: Option<String>,
}

/// Thread-safe handle held by the GUI (or headless tests) to command and observe the live session.
pub struct RoomSessionHandle {
    cmd_tx: mpsc::Sender<SessionCommand>,
    event_rx: crossbeam_channel::Receiver<SessionEvent>,
    snapshot: Arc<RwLock<SessionSnapshot>>,
    local_preview: Arc<RwLock<Option<PreviewFrame>>>,
    remote_frames: Arc<RwLock<HashMap<String, RemoteTileFrame>>>,
    is_live: Arc<AtomicBool>,
}

impl RoomSessionHandle {
    pub fn spawn(runtime: &tokio::runtime::Handle, initial_settings: AppSettings) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(64);
        let (event_tx, event_rx) = crossbeam_channel::bounded(64);
        let snapshot = Arc::new(RwLock::new(SessionSnapshot::default()));
        let local_preview = Arc::new(RwLock::new(None));
        let remote_frames = Arc::new(RwLock::new(HashMap::new()));
        let is_live = Arc::new(AtomicBool::new(false));

        let snap_c = Arc::clone(&snapshot);
        let prev_c = Arc::clone(&local_preview);
        let rem_c = Arc::clone(&remote_frames);
        let live_c = Arc::clone(&is_live);

        runtime.spawn(async move {
            run_orchestrator(
                initial_settings,
                cmd_rx,
                event_tx,
                snap_c,
                prev_c,
                rem_c,
                live_c,
            )
            .await;
        });

        Self {
            cmd_tx,
            event_rx,
            snapshot,
            local_preview,
            remote_frames,
            is_live,
        }
    }

    pub fn send(&self, cmd: SessionCommand) {
        let _ = self.cmd_tx.try_send(cmd);
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        self.snapshot.read().clone()
    }

    pub fn local_preview(&self) -> Option<PreviewFrame> {
        self.local_preview.read().clone()
    }

    pub fn remote_frames(&self) -> HashMap<String, RemoteTileFrame> {
        self.remote_frames.read().clone()
    }

    pub fn drain_events(&self) -> Vec<SessionEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn is_live(&self) -> bool {
        self.is_live.load(Ordering::Relaxed)
    }
}

struct ActiveBroadcast {
    capture: CaptureSession,
    encoder: VideoEncoderPipeline,
    audio: AudioEngine,
    started_at: Instant,
    video_settings: VideoSettings,
    audio_settings: AudioSettings,
    video_pump_stop: Arc<AtomicBool>,
    audio_pump_stop: Arc<AtomicBool>,
}

impl ActiveBroadcast {
    fn teardown(mut self) {
        self.video_pump_stop.store(true, Ordering::SeqCst);
        self.audio_pump_stop.store(true, Ordering::SeqCst);
        self.capture.stop();
        self.encoder.stop();
        self.audio.stop();
    }
}

struct RoomContext {
    server_url: String,
    nickname: String,
    pin: Option<String>,
    pending_create: bool,
    pending_join_code: Option<String>,
    self_id: Option<String>,
    token: Option<String>,
    room: Option<RoomState>,
    public_config: PublicConfig,
    signaling: SignalingConnection,
    webrtc: Option<WebRtcEngine>,
    connected_at: Option<Instant>,
    deafened: Arc<AtomicBool>,
}

async fn run_orchestrator(
    initial_settings: AppSettings,
    mut cmd_rx: mpsc::Receiver<SessionCommand>,
    ui_event_tx: crossbeam_channel::Sender<SessionEvent>,
    snapshot: Arc<RwLock<SessionSnapshot>>,
    local_preview: Arc<RwLock<Option<PreviewFrame>>>,
    remote_frames: Arc<RwLock<HashMap<String, RemoteTileFrame>>>,
    is_live: Arc<AtomicBool>,
) {
    let (sig_tx, mut sig_rx) = mpsc::channel::<SignalingEvent>(256);
    let (rtc_tx, mut rtc_rx) = mpsc::channel::<WebRtcEvent>(256);
    let (vid_tx, mut vid_rx) = mpsc::channel::<EncodedVideoPacket>(4);
    let (aud_tx, mut aud_rx) = mpsc::channel::<EncodedAudioPacket>(16);

    let mut room_ctx: Option<RoomContext> = None;
    let mut broadcast: Option<ActiveBroadcast> = None;
    let mut rate_meter = RateMeter::new();
    let mut last_bytes_sent = 0u64;
    let mut last_thumb = Instant::now() - Duration::from_secs(30);
    let mut current_deafened = initial_settings.audio.deafened;

    let mut metrics_tick = tokio::time::interval(Duration::from_millis(250));

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break };
                match cmd {
                    SessionCommand::Shutdown => {
                        if let Some(b) = broadcast.take() {
                            b.teardown();
                        }
                        if let Some(mut ctx) = room_ctx.take() {
                            ctx.signaling.try_send(ClientMessage::Leave);
                            ctx.signaling.close();
                            if let Some(mut rtc) = ctx.webrtc.take() {
                                rtc.close_all().await;
                            }
                        }
                        is_live.store(false, Ordering::SeqCst);
                        break;
                    }

                    SessionCommand::CreateRoom { server_url, nickname } => {
                        teardown_room(&mut room_ctx, &mut broadcast, &snapshot, &local_preview, &remote_frames, &is_live).await;
                        snapshot.write().metrics.state = StreamLifecycleState::Preparing;
                        snapshot.write().last_error = None;

                        let pub_cfg = fetch_public_config(&server_url).await.unwrap_or_default();
                        snapshot.write().public_config = pub_cfg.clone();

                        match SignalingConnection::spawn(server_url.clone(), sig_tx.clone()) {
                            Ok(signaling) => {
                                room_ctx = Some(RoomContext {
                                    server_url,
                                    nickname,
                                    pin: None,
                                    pending_create: true,
                                    pending_join_code: None,
                                    self_id: None,
                                    token: None,
                                    room: None,
                                    public_config: pub_cfg,
                                    signaling,
                                    webrtc: None,
                                    connected_at: None,
                                    deafened: Arc::new(AtomicBool::new(current_deafened)),
                                });
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                snapshot.write().metrics.state = StreamLifecycleState::Error;
                                snapshot.write().last_error = Some(msg.clone());
                                let _ = ui_event_tx.try_send(SessionEvent::Error(msg));
                            }
                        }
                    }

                    SessionCommand::JoinRoom { server_url, code, nickname, pin } => {
                        teardown_room(&mut room_ctx, &mut broadcast, &snapshot, &local_preview, &remote_frames, &is_live).await;
                        snapshot.write().metrics.state = StreamLifecycleState::Preparing;
                        snapshot.write().last_error = None;

                        let pub_cfg = fetch_public_config(&server_url).await.unwrap_or_default();
                        snapshot.write().public_config = pub_cfg.clone();

                        match SignalingConnection::spawn(server_url.clone(), sig_tx.clone()) {
                            Ok(signaling) => {
                                room_ctx = Some(RoomContext {
                                    server_url,
                                    nickname,
                                    pin,
                                    pending_create: false,
                                    pending_join_code: Some(code),
                                    self_id: None,
                                    token: None,
                                    room: None,
                                    public_config: pub_cfg,
                                    signaling,
                                    webrtc: None,
                                    connected_at: None,
                                    deafened: Arc::new(AtomicBool::new(current_deafened)),
                                });
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                snapshot.write().metrics.state = StreamLifecycleState::Error;
                                snapshot.write().last_error = Some(msg.clone());
                                let _ = ui_event_tx.try_send(SessionEvent::Error(msg));
                            }
                        }
                    }

                    SessionCommand::LeaveRoom => {
                        teardown_room(&mut room_ctx, &mut broadcast, &snapshot, &local_preview, &remote_frames, &is_live).await;
                        rate_meter.reset();
                        last_bytes_sent = 0;
                    }

                    SessionCommand::StartBroadcast { source, video, audio } => {
                        if let Some(old) = broadcast.take() {
                            old.teardown();
                        }
                        snapshot.write().metrics.state = StreamLifecycleState::Preparing;
                        snapshot.write().last_error = None;

                        let cap_cfg = CaptureConfig {
                            source: source.clone(),
                            max_short_side: video.resolution.max_short_side(),
                            target_fps: video.effective_fps(),
                            capture_cursor: video.capture_cursor,
                            preview_max_width: 640,
                            preview_fps: 20,
                        };

                        match CaptureSession::start(cap_cfg) {
                            Ok(capture) => {
                                let (sw, sh) = source.dimensions();
                                let (out_w, out_h) = video.resolution.clamp_dimensions(sw.max(1280), sh.max(720));
                                let enc_cfg = VideoEncoderConfig {
                                    width: out_w,
                                    height: out_h,
                                    fps: video.effective_fps(),
                                    bitrate_bps: video.effective_bitrate_bps(out_w, out_h),
                                    preference: video.encoder_preference,
                                };
                                match VideoEncoderPipeline::start(
                                    Arc::clone(capture.d3d()),
                                    enc_cfg,
                                    capture.frame_receiver(),
                                ) {
                                    Ok(encoder) => {
                                        let win_pid = source.window_pid();
                                        let win_exe = source.window_exe().map(str::to_string);
                                        match AudioEngine::start(audio.clone(), win_pid, win_exe) {
                                            Ok(audio_engine) => {
                                                // Bridge blocking crossbeam receivers into bounded async mpsc channels.
                                                let vid_stop = Arc::new(AtomicBool::new(false));
                                                {
                                                    let rx = encoder.packet_receiver();
                                                    let tx = vid_tx.clone();
                                                    let stop = Arc::clone(&vid_stop);
                                                    std::thread::Builder::new()
                                                        .name("chulives-vid-bridge".into())
                                                        .spawn(move || {
                                                            while !stop.load(Ordering::Relaxed) {
                                                                match rx.recv_timeout(Duration::from_millis(50)) {
                                                                    Ok(pkt) => { let _ = tx.try_send(pkt); }
                                                                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                                                                    Err(_) => break,
                                                                }
                                                            }
                                                        })
                                                        .ok();
                                                }
                                                let aud_stop = Arc::new(AtomicBool::new(false));
                                                {
                                                    let rx = audio_engine.packet_receiver();
                                                    let tx = aud_tx.clone();
                                                    let stop = Arc::clone(&aud_stop);
                                                    std::thread::Builder::new()
                                                        .name("chulives-aud-bridge".into())
                                                        .spawn(move || {
                                                            while !stop.load(Ordering::Relaxed) {
                                                                match rx.recv_timeout(Duration::from_millis(50)) {
                                                                    Ok(pkt) => { let _ = tx.try_send(pkt); }
                                                                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                                                                    Err(_) => break,
                                                                }
                                                            }
                                                        })
                                                        .ok();
                                                }

                                                let has_audio = audio.mode != chulives_core::config::AudioCaptureMode::Off || audio.mic_enabled;
                                                let source_label = source.display_label();

                                                broadcast = Some(ActiveBroadcast {
                                                    capture,
                                                    encoder,
                                                    audio: audio_engine,
                                                    started_at: Instant::now(),
                                                    video_settings: video,
                                                    audio_settings: audio,
                                                    video_pump_stop: vid_stop,
                                                    audio_pump_stop: aud_stop,
                                                });

                                                // Publish on WebRTC + signaling if in a room.
                                                if let Some(ref mut ctx) = room_ctx {
                                                    if let Some(ref mut rtc) = ctx.webrtc {
                                                        match rtc.set_sharing(true, has_audio).await {
                                                            Ok(sfu_pub) => {
                                                                let pub_entry = Publication {
                                                                    kind: ShareKind::Screen,
                                                                    stream_id: Some(rtc.screen_stream_id().to_string()),
                                                                    sfu: sfu_pub,
                                                                };
                                                                ctx.signaling.try_send(ClientMessage::Publish {
                                                                    publications: vec![pub_entry],
                                                                });
                                                            }
                                                            Err(err) => {
                                                                let _ = ui_event_tx.try_send(SessionEvent::Error(format!(
                                                                    "Falha ao publicar WebRTC: {err}"
                                                                )));
                                                            }
                                                        }
                                                    }
                                                }

                                                is_live.store(true, Ordering::SeqCst);
                                                let mut snap = snapshot.write();
                                                snap.is_broadcasting = true;
                                                snap.active_source_label = Some(source_label);
                                                snap.source_minimized = false;
                                                snap.metrics.state = StreamLifecycleState::Live;
                                            }
                                            Err(err) => {
                                                let msg = format!("Erro ao iniciar áudio: {err}");
                                                snapshot.write().metrics.state = StreamLifecycleState::Error;
                                                snapshot.write().last_error = Some(msg.clone());
                                                let _ = ui_event_tx.try_send(SessionEvent::Error(msg));
                                            }
                                        }
                                    }
                                    Err(err) => {
                                        let msg = format!("Erro ao iniciar codificador H.264: {err}");
                                        snapshot.write().metrics.state = StreamLifecycleState::Error;
                                        snapshot.write().last_error = Some(msg.clone());
                                        let _ = ui_event_tx.try_send(SessionEvent::Error(msg));
                                    }
                                }
                            }
                            Err(err) => {
                                let msg = format!("Erro ao iniciar captura: {err}");
                                snapshot.write().metrics.state = StreamLifecycleState::Error;
                                snapshot.write().last_error = Some(msg.clone());
                                let _ = ui_event_tx.try_send(SessionEvent::Error(msg));
                            }
                        }
                    }

                    SessionCommand::StopBroadcast => {
                        if let Some(b) = broadcast.take() {
                            b.teardown();
                        }
                        if let Some(ref mut ctx) = room_ctx {
                            if let Some(ref mut rtc) = ctx.webrtc {
                                let _ = rtc.set_sharing(false, false).await;
                            }
                            ctx.signaling.try_send(ClientMessage::Publish { publications: vec![] });
                        }
                        *local_preview.write() = None;
                        is_live.store(false, Ordering::SeqCst);
                        let mut snap = snapshot.write();
                        snap.is_broadcasting = false;
                        snap.active_source_label = None;
                        snap.source_minimized = false;
                        snap.metrics.state = StreamLifecycleState::Idle;
                        snap.metrics.effective_bitrate_bps = 0;
                        snap.metrics.encoded_fps = 0.0;
                    }

                    SessionCommand::SwitchCaptureSource(new_source) => {
                        if let Some(ref b) = broadcast {
                            let label = new_source.display_label();
                            let win_pid = new_source.window_pid();
                            let win_exe = new_source.window_exe().map(str::to_string);
                            b.capture.switch_source(new_source);
                            b.audio.set_captured_window(win_pid, win_exe);
                            b.encoder.force_keyframe();
                            let mut snap = snapshot.write();
                            snap.active_source_label = Some(label);
                            snap.source_minimized = false;
                        }
                    }

                    SessionCommand::UpdateVideoSettings(video) => {
                        if let Some(ref mut b) = broadcast {
                            b.capture.set_capture_cursor(video.capture_cursor);
                            b.capture.update_output(
                                video.resolution.max_short_side(),
                                video.effective_fps(),
                            );
                            let info = b.encoder.runtime_info();
                            let target_bps = video.effective_bitrate_bps(
                                info.width.max(1280),
                                info.height.max(720),
                            );
                            b.encoder.set_bitrate_bps(target_bps);
                            b.encoder.set_preference(video.encoder_preference);
                            b.video_settings = video;
                        }
                    }

                    SessionCommand::UpdateAudioSettings(audio) => {
                        current_deafened = audio.deafened;
                        if let Some(ref ctx) = room_ctx {
                            ctx.deafened.store(audio.deafened, Ordering::Relaxed);
                            ctx.signaling.try_send(ClientMessage::AudioState {
                                muted: Some(audio.mic_muted || !audio.mic_enabled),
                                deafened: Some(audio.deafened),
                            });
                        }
                        if let Some(ref mut b) = broadcast {
                            b.audio.update_settings(audio.clone());
                            b.audio_settings = audio;
                        }
                    }

                    SessionCommand::SetDeafened(deaf) => {
                        current_deafened = deaf;
                        if let Some(ref ctx) = room_ctx {
                            ctx.deafened.store(deaf, Ordering::Relaxed);
                            ctx.signaling.try_send(ClientMessage::AudioState {
                                muted: None,
                                deafened: Some(deaf),
                            });
                        }
                    }

                    SessionCommand::ToggleWatch { peer_id, kind } => {
                        let key = format!("{peer_id}:{}", kind.as_str());
                        let new_set = {
                            let mut snap = snapshot.write();
                            if !snap.watched_keys.remove(&key) {
                                snap.watched_keys.insert(key);
                            }
                            snap.watched_keys.clone()
                        };
                        if let Some(ref mut ctx) = room_ctx {
                            let same_ch = peers_in_same_channel(ctx);
                            if let Some(ref mut rtc) = ctx.webrtc {
                                rtc.set_watched(new_set, &same_ch).await;
                            }
                        }
                    }

                    SessionCommand::SendChat(text) => {
                        if let Some(ref ctx) = room_ctx {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                ctx.signaling.try_send(ClientMessage::Chat {
                                    text: trimmed.to_string(),
                                });
                            }
                        }
                    }

                    SessionCommand::ToggleLock => {
                        if let Some(ref ctx) = room_ctx {
                            if let Some(ref room) = ctx.room {
                                ctx.signaling.try_send(ClientMessage::Lock {
                                    locked: !room.locked,
                                });
                            }
                        }
                    }

                    SessionCommand::KickPeer(id) => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::Kick { id });
                        }
                    }

                    SessionCommand::SetAdmin { id, admin } => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::Promote { id, admin });
                        }
                    }

                    SessionCommand::UnbanPeer(id) => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::Unban { id });
                        }
                    }

                    SessionCommand::JoinChannel(id) => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::ChannelJoin { id });
                        }
                    }

                    SessionCommand::CreateChannel(name) => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::ChannelCreate { name });
                        }
                    }

                    SessionCommand::DeleteChannel(id) => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::ChannelDelete { id });
                        }
                    }

                    SessionCommand::Rename(nickname) => {
                        if let Some(ref mut ctx) = room_ctx {
                            ctx.nickname = nickname.clone();
                            ctx.signaling.try_send(ClientMessage::Rename {
                                nickname,
                                avatar: None,
                            });
                        }
                    }
                }
            }

            // Pump encoded video packets to WebRTC.
            Some(vpkt) = vid_rx.recv() => {
                if let Some(ref ctx) = room_ctx {
                    if let Some(ref rtc) = ctx.webrtc {
                        rtc.write_video(vpkt).await;
                    }
                }
            }

            // Pump encoded Opus audio packets to WebRTC.
            Some(apkt) = aud_rx.recv() => {
                if let Some(ref ctx) = room_ctx {
                    if let Some(ref rtc) = ctx.webrtc {
                        rtc.write_audio(apkt).await;
                    }
                }
            }

            // Signaling events from WebSocket.
            Some(sig_ev) = sig_rx.recv() => {
                handle_signaling_event(
                    sig_ev,
                    &mut room_ctx,
                    &mut broadcast,
                    &rtc_tx,
                    &ui_event_tx,
                    &snapshot,
                    &local_preview,
                    &remote_frames,
                    &is_live,
                ).await;
            }

            // WebRTC engine events (outgoing signaling, PLI keyframe requests, remote video tiles).
            Some(rtc_ev) = rtc_rx.recv() => {
                match rtc_ev {
                    WebRtcEvent::SendSignal { to, data } => {
                        if let Some(ref ctx) = room_ctx {
                            ctx.signaling.try_send(ClientMessage::Signal { to, data });
                        }
                    }
                    WebRtcEvent::KeyframeRequested => {
                        if let Some(ref b) = broadcast {
                            b.encoder.force_keyframe();
                        }
                    }
                    WebRtcEvent::PeerStateChanged { peer_id, state } => {
                        snapshot.write().peer_states.insert(peer_id, state);
                    }
                    WebRtcEvent::RemoteVideo(upd) => {
                        let key = format!("{}::{}", upd.peer_id, upd.stream_id);
                        remote_frames.write().insert(key, RemoteTileFrame {
                            peer_id: upd.peer_id,
                            stream_id: upd.stream_id,
                            width: upd.frame.width,
                            height: upd.frame.height,
                            rgba: upd.frame.rgba,
                            updated_at: upd.frame.received_at,
                        });
                    }
                    WebRtcEvent::SfuPublished { kind, publication } => {
                        if let Some(ref ctx) = room_ctx {
                            let stream_id = ctx.webrtc.as_ref().map(|r| r.screen_stream_id().to_string());
                            ctx.signaling.try_send(ClientMessage::Publish {
                                publications: vec![Publication {
                                    kind,
                                    stream_id,
                                    sfu: Some(publication),
                                }],
                            });
                        }
                    }
                    WebRtcEvent::Error(err) => {
                        snapshot.write().last_error = Some(err.clone());
                        let _ = ui_event_tx.try_send(SessionEvent::Error(err));
                    }
                }
            }

            // Periodic 250 ms telemetry, preview drain, capture events, and thumbnails.
            _ = metrics_tick.tick() => {
                let mut source_closed = false;
                if let Some(ref b) = broadcast {
                    // Drain latest preview frame.
                    let mut latest_prev = None;
                    while let Ok(pf) = b.capture.preview_receiver().try_recv() {
                        latest_prev = Some(pf);
                    }
                    if let Some(pf) = latest_prev {
                        // Send on-demand JPEG thumbnail every 15s to peers in room (matching screen-share).
                        if last_thumb.elapsed() >= Duration::from_secs(THUMBNAIL_INTERVAL_SECS) {
                            if let Some(ref ctx) = room_ctx {
                                let same = peers_in_same_channel(ctx);
                                if !same.is_empty() {
                                    if let Some(img) = encode_thumbnail_data_url(&pf.rgba, pf.width, pf.height) {
                                        for peer in same {
                                            ctx.signaling.try_send(ClientMessage::Signal {
                                                to: peer.id,
                                                data: SignalPayload::Thumbnail {
                                                    share: ShareKind::Screen,
                                                    image: img.clone(),
                                                },
                                            });
                                        }
                                        last_thumb = Instant::now();
                                    }
                                }
                            }
                        }
                        *local_preview.write() = Some(pf);
                    }

                    // Drain capture lifecycle events.
                    while let Ok(cev) = b.capture.event_receiver().try_recv() {
                        match cev {
                            CaptureEvent::SourceMinimized(min) => {
                                snapshot.write().source_minimized = min;
                            }
                            CaptureEvent::SourceClosed { reason } => {
                                let _ = ui_event_tx.try_send(SessionEvent::Notice(reason));
                                source_closed = true;
                            }
                            CaptureEvent::Error(e) => {
                                let _ = ui_event_tx.try_send(SessionEvent::Error(e));
                            }
                            _ => {}
                        }
                    }

                    // Update metrics snapshot.
                    let enc_info = b.encoder.runtime_info();
                    let audio_status = b.audio.status();
                    let meters = b.audio.meters();
                    let cur_bytes = room_ctx
                        .as_ref()
                        .and_then(|c| c.webrtc.as_ref())
                        .map(|r| r.bytes_sent())
                        .unwrap_or(0);
                    let delta_bytes = cur_bytes.saturating_sub(last_bytes_sent);
                    last_bytes_sent = cur_bytes;
                    let enc_frames = b.encoder.frames_encoded();
                    rate_meter.record(delta_bytes, 0);

                    let mut snap = snapshot.write();
                    snap.audio_warning = audio_status.warning;
                    snap.metrics.connected_secs = b.started_at.elapsed().as_secs();
                    snap.metrics.video_width = enc_info.width;
                    snap.metrics.video_height = enc_info.height;
                    snap.metrics.target_bitrate_bps = enc_info.target_bitrate_bps as u64;
                    snap.metrics.effective_bitrate_bps = rate_meter.bps();
                    snap.metrics.frames_captured = b.capture.frames_captured();
                    snap.metrics.frames_encoded = enc_frames;
                    snap.metrics.frames_dropped_capture = b.capture.frames_dropped();
                    snap.metrics.frames_dropped_encode = b.encoder.frames_dropped();
                    snap.metrics.frames_dropped_network = room_ctx
                        .as_ref()
                        .and_then(|c| c.webrtc.as_ref())
                        .map(|r| r.packets_dropped())
                        .unwrap_or(0);
                    snap.metrics.encode_latency_ms = b.encoder.last_latency_ms();
                    snap.metrics.encoder_name = enc_info.active_name;
                    snap.metrics.is_hardware_encoder = enc_info.is_hardware;
                    snap.metrics.audio_mode_detail = audio_status.strategy.summary();
                    snap.metrics.desktop_peak = meters.desktop_peak();
                    snap.metrics.mic_peak = meters.mic_peak();
                    snap.metrics.master_peak = meters.master_peak();
                    snap.metrics.clipped_samples = meters.clipped_samples();
                    let elapsed_secs = b.started_at.elapsed().as_secs_f32().max(0.5);
                    snap.metrics.encoded_fps = (enc_frames as f32 / elapsed_secs).min(60.0);
                    snap.metrics.capture_fps = (b.capture.frames_captured() as f32 / elapsed_secs).min(60.0);
                }

                if source_closed {
                    if let Some(b) = broadcast.take() {
                        b.teardown();
                    }
                    if let Some(ref mut ctx) = room_ctx {
                        if let Some(ref mut rtc) = ctx.webrtc {
                            let _ = rtc.set_sharing(false, false).await;
                        }
                        ctx.signaling.try_send(ClientMessage::Publish { publications: vec![] });
                    }
                    *local_preview.write() = None;
                    is_live.store(false, Ordering::SeqCst);
                    let mut snap = snapshot.write();
                    snap.is_broadcasting = false;
                    snap.active_source_label = None;
                    snap.metrics.state = StreamLifecycleState::Idle;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_signaling_event(
    event: SignalingEvent,
    room_ctx: &mut Option<RoomContext>,
    broadcast: &mut Option<ActiveBroadcast>,
    rtc_tx: &mpsc::Sender<WebRtcEvent>,
    ui_event_tx: &crossbeam_channel::Sender<SessionEvent>,
    snapshot: &Arc<RwLock<SessionSnapshot>>,
    local_preview: &Arc<RwLock<Option<PreviewFrame>>>,
    remote_frames: &Arc<RwLock<HashMap<String, RemoteTileFrame>>>,
    is_live: &Arc<AtomicBool>,
) {
    match event {
        SignalingEvent::Status(status) => {
            snapshot.write().signaling_status = Some(status);
            match status {
                SignalingStatus::Open => {
                    if let Some(ctx) = room_ctx.as_mut() {
                        if let (Some(room), Some(tok)) = (ctx.room.as_ref(), ctx.token.as_ref()) {
                            // Automatic session resume on reconnect!
                            ctx.signaling.try_send(ClientMessage::Join {
                                code: room.code.clone(),
                                nickname: ctx.nickname.clone(),
                                pin: ctx.pin.clone(),
                                resume: Some(tok.clone()),
                                avatar: None,
                            });
                        } else if ctx.pending_create {
                            ctx.signaling.try_send(ClientMessage::Create {
                                nickname: ctx.nickname.clone(),
                                avatar: None,
                            });
                        } else if let Some(ref code) = ctx.pending_join_code {
                            ctx.signaling.try_send(ClientMessage::Join {
                                code: code.clone(),
                                nickname: ctx.nickname.clone(),
                                pin: ctx.pin.clone(),
                                resume: None,
                                avatar: None,
                            });
                        }
                    }
                }
                SignalingStatus::Reconnecting => {
                    snapshot.write().metrics.state = StreamLifecycleState::Reconnecting;
                }
                SignalingStatus::Replaced => {
                    let msg = "Sessão substituída por outra conexão.".to_string();
                    let _ = ui_event_tx.try_send(SessionEvent::Error(msg.clone()));
                    teardown_room(
                        room_ctx,
                        broadcast,
                        snapshot,
                        local_preview,
                        remote_frames,
                        is_live,
                    )
                    .await;
                    snapshot.write().last_error = Some(msg);
                }
                SignalingStatus::Closed => {
                    if room_ctx.is_none() {
                        snapshot.write().metrics.state = StreamLifecycleState::Idle;
                    }
                }
                SignalingStatus::Connecting => {}
            }
        }
        SignalingEvent::Error(err) => {
            snapshot.write().metrics.state = StreamLifecycleState::Error;
            snapshot.write().last_error = Some(err.clone());
            let _ = ui_event_tx.try_send(SessionEvent::Error(err));
        }
        SignalingEvent::Message(msg) => {
            let Some(ctx) = room_ctx.as_mut() else {
                return;
            };
            match msg {
                ServerMessage::Joined {
                    self_id,
                    token,
                    room,
                } => {
                    ctx.self_id = Some(self_id.clone());
                    ctx.token = Some(token.clone());
                    ctx.pending_create = false;
                    ctx.pending_join_code = Some(room.code.clone());
                    ctx.room = Some(room.clone());
                    ctx.connected_at = Some(Instant::now());

                    // Instantiate WebRTC engine for the negotiated mode (Mesh or SFU).
                    if ctx.webrtc.is_none() {
                        let sfu_http = if ctx.public_config.mode == MediaMode::Sfu {
                            SfuHttpClient::new(&ctx.server_url, token).ok()
                        } else {
                            None
                        };
                        match WebRtcEngine::new(
                            ctx.public_config.mode,
                            self_id.clone(),
                            ctx.public_config.ice_servers.clone(),
                            sfu_http,
                            rtc_tx.clone(),
                            Arc::clone(&ctx.deafened),
                        ) {
                            Ok(mut rtc) => {
                                let same = peers_in_same_channel(ctx);
                                rtc.sync_peers(&same).await;
                                // Re-publish active broadcast if we reconnected during a live!
                                if let Some(ref b) = broadcast {
                                    let has_audio = b.audio_settings.mode
                                        != chulives_core::config::AudioCaptureMode::Off
                                        || b.audio_settings.mic_enabled;
                                    if let Ok(sfu_pub) = rtc.set_sharing(true, has_audio).await {
                                        ctx.signaling.try_send(ClientMessage::Publish {
                                            publications: vec![Publication {
                                                kind: ShareKind::Screen,
                                                stream_id: Some(rtc.screen_stream_id().to_string()),
                                                sfu: sfu_pub,
                                            }],
                                        });
                                    }
                                }
                                ctx.webrtc = Some(rtc);
                            }
                            Err(err) => {
                                let _ = ui_event_tx.try_send(SessionEvent::Error(format!(
                                    "Erro ao inicializar WebRTC: {err}"
                                )));
                            }
                        }
                    }

                    let mut snap = snapshot.write();
                    snap.self_id = Some(self_id);
                    snap.room = Some(room);
                    snap.last_error = None;
                    snap.metrics.state = if broadcast.is_some() {
                        StreamLifecycleState::Live
                    } else {
                        StreamLifecycleState::Idle
                    };
                }
                ServerMessage::PeerJoin { peer } => {
                    if let Some(ref mut room) = ctx.room {
                        room.participants.retain(|p| p.id != peer.id);
                        room.participants.push(peer);
                        snapshot.write().room = Some(room.clone());
                    }
                    let same = peers_in_same_channel(ctx);
                    if let Some(ref mut rtc) = ctx.webrtc {
                        rtc.sync_peers(&same).await;
                    }
                }
                ServerMessage::PeerLeave { id } => {
                    if let Some(ref mut room) = ctx.room {
                        room.participants.retain(|p| p.id != id);
                        snapshot.write().room = Some(room.clone());
                    }
                    snapshot.write().peer_states.remove(&id);
                    remote_frames.write().retain(|_, frame| frame.peer_id != id);
                    let same = peers_in_same_channel(ctx);
                    if let Some(ref mut rtc) = ctx.webrtc {
                        rtc.sync_peers(&same).await;
                    }
                }
                ServerMessage::PeerUpdate { peer } => {
                    if let Some(ref mut room) = ctx.room {
                        if let Some(slot) = room.participants.iter_mut().find(|p| p.id == peer.id) {
                            *slot = peer;
                        } else {
                            room.participants.push(peer);
                        }
                        snapshot.write().room = Some(room.clone());
                    }
                    let same = peers_in_same_channel(ctx);
                    if let Some(ref mut rtc) = ctx.webrtc {
                        rtc.sync_peers(&same).await;
                    }
                }
                ServerMessage::PeerAudio {
                    id,
                    muted,
                    deafened,
                } => {
                    if let Some(ref mut room) = ctx.room {
                        if let Some(slot) = room.participants.iter_mut().find(|p| p.id == id) {
                            slot.muted = Some(muted);
                            slot.deafened = Some(deafened);
                        }
                        snapshot.write().room = Some(room.clone());
                    }
                }
                ServerMessage::RoomUpdate { locked, name } => {
                    if let Some(ref mut room) = ctx.room {
                        room.locked = locked;
                        if name.is_some() {
                            room.name = name;
                        }
                        snapshot.write().room = Some(room.clone());
                    }
                }
                ServerMessage::Bans { entries } => {
                    snapshot.write().bans = entries;
                }
                ServerMessage::Chat { message } => {
                    let mut snap = snapshot.write();
                    snap.messages.push(message);
                    if snap.messages.len() > 100 {
                        let excess = snap.messages.len() - 100;
                        snap.messages.drain(0..excess);
                    }
                }
                ServerMessage::ChatHistory { messages } => {
                    snapshot.write().messages = messages;
                }
                ServerMessage::Channels { channels } => {
                    if let Some(ref mut room) = ctx.room {
                        room.channels = Some(channels);
                        snapshot.write().room = Some(room.clone());
                    }
                }
                ServerMessage::Signal { from, data } => {
                    if let Some(ref mut rtc) = ctx.webrtc {
                        rtc.handle_signal(&from, data).await;
                    }
                }
                ServerMessage::Error { code, message } => {
                    if code == ErrorCode::PinRequired || code == ErrorCode::InvalidPin {
                        let room_code = ctx.pending_join_code.clone().unwrap_or_default();
                        let _ = ui_event_tx.try_send(SessionEvent::PinRequired {
                            room_code,
                            invalid: code == ErrorCode::InvalidPin,
                        });
                    } else if code.terminates_room() {
                        let _ = ui_event_tx.try_send(SessionEvent::Error(message.clone()));
                        teardown_room(
                            room_ctx,
                            broadcast,
                            snapshot,
                            local_preview,
                            remote_frames,
                            is_live,
                        )
                        .await;
                        snapshot.write().last_error = Some(message);
                    } else {
                        snapshot.write().last_error = Some(message.clone());
                        let _ = ui_event_tx.try_send(SessionEvent::Error(message));
                    }
                }
                ServerMessage::Pong => {}
            }
        }
    }
}

fn peers_in_same_channel(ctx: &RoomContext) -> Vec<Participant> {
    let Some(ref room) = ctx.room else {
        return Vec::new();
    };
    let Some(ref self_id) = ctx.self_id else {
        return Vec::new();
    };
    let self_ch = room
        .participants
        .iter()
        .find(|p| &p.id == self_id)
        .and_then(|p| p.channel.as_deref());

    room.participants
        .iter()
        .filter(|p| &p.id != self_id && same_channel(p.channel.as_deref(), self_ch))
        .cloned()
        .collect()
}

async fn teardown_room(
    room_ctx: &mut Option<RoomContext>,
    broadcast: &mut Option<ActiveBroadcast>,
    snapshot: &Arc<RwLock<SessionSnapshot>>,
    local_preview: &Arc<RwLock<Option<PreviewFrame>>>,
    remote_frames: &Arc<RwLock<HashMap<String, RemoteTileFrame>>>,
    is_live: &Arc<AtomicBool>,
) {
    if let Some(b) = broadcast.take() {
        b.teardown();
    }
    if let Some(mut ctx) = room_ctx.take() {
        ctx.signaling.try_send(ClientMessage::Leave);
        ctx.signaling.close();
        if let Some(mut rtc) = ctx.webrtc.take() {
            rtc.close_all().await;
        }
    }
    *local_preview.write() = None;
    remote_frames.write().clear();
    is_live.store(false, Ordering::SeqCst);

    let mut snap = snapshot.write();
    snap.room = None;
    snap.self_id = None;
    snap.bans.clear();
    snap.messages.clear();
    snap.peer_states.clear();
    snap.watched_keys.clear();
    snap.is_broadcasting = false;
    snap.active_source_label = None;
    snap.source_minimized = false;
    snap.signaling_status = Some(SignalingStatus::Closed);
    snap.metrics.state = StreamLifecycleState::Idle;
    snap.metrics.effective_bitrate_bps = 0;
    snap.metrics.connected_secs = 0;
}
