//! Main application state and view router for CHULIVES.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chulives_audio::{
    enumerate_audio_apps, enumerate_capture_devices, enumerate_render_devices, AudioAppInfo,
    AudioDeviceInfo,
};
use chulives_capture::{
    enumerate_monitors, enumerate_windows, CaptureSource, MonitorInfo, WindowInfo,
};
use chulives_core::config::AppSettings;
use chulives_core::metrics::StreamLifecycleState;
use chulives_core::protocol::format_room_code;
use chulives_core::secrets::SecretStore;
use chulives_core::winver::{detect_windows_version, WindowsVersion};
use chulives_encode::{detect_available_encoders, AvailableEncoderInfo};
use chulives_transport::{
    RoomSessionHandle, SessionCommand, SessionEvent, SessionSnapshot, SignalingStatus,
};
use chulives_updater::{UpdateState, UpdaterHandle};
use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::icons::Icon;
use crate::theme::{apply_theme, load_embedded_logo_rgba, text_semibold, Palette};
use crate::ui_kit::{mri_button, ButtonVariant};
use crate::views;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveModal {
    None,
    SourcePicker { switching_live: bool },
    AudioMixer,
    Settings,
    PinPrompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageViewMode {
    Mosaic,
    Spotlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandingTab {
    Quick,
    Studio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Video,
    Updates,
}

pub struct ChulivesApp {
    _runtime: tokio::runtime::Runtime,
    pub settings: AppSettings,
    pub secrets: Option<SecretStore>,
    pub session: RoomSessionHandle,
    pub updater: UpdaterHandle,

    // Hardware & OS diagnostics detected once at startup
    pub win_ver: WindowsVersion,
    pub available_encoders: Vec<AvailableEncoderInfo>,

    // Cached Windows sources & audio devices (refreshed on demand, never polled aggressively)
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
    pub render_devices: Vec<AudioDeviceInfo>,
    pub capture_devices: Vec<AudioDeviceInfo>,
    pub audio_apps: Vec<AudioAppInfo>,
    pub source_picker_tab: usize,
    pub window_filter: String,
    pub custom_exclude_input: String,
    pub selected_source: Option<CaptureSource>,

    // UI transient state
    pub logo_texture: Option<TextureHandle>,
    pub local_preview_tex: Option<TextureHandle>,
    pub local_preview_time: Option<Instant>,
    pub remote_textures: HashMap<String, (TextureHandle, Instant)>,

    pub landing_tab: LandingTab,
    pub settings_tab: SettingsTab,
    pub room_code_input: String,
    pub name_missing_warn: bool,
    pub device_forgotten_at: Option<Instant>,

    // Room & Discord sidebar / chat / dock transient state
    pub chat_draft: String,
    pub chat_seen_count: usize,
    pub new_channel_draft: String,
    pub creating_channel: bool,
    pub bans_expanded: bool,
    pub editing_nickname: bool,
    pub draft_nickname: String,
    pub copied_code_at: Option<Instant>,
    pub copied_link_at: Option<Instant>,
    pub dock_quick_settings_open: bool,
    pub hide_local_preview: bool,
    pub focused_tile_id: Option<String>,

    // Pin modal
    pub pin_modal_code: String,
    pub pin_modal_input: String,
    pub pin_modal_remember: bool,
    pub pin_show_password: bool,
    pub pin_modal_error: Option<String>,

    pub active_modal: ActiveModal,
    pub stage_mode: StageViewMode,
    pub banner_notice: Option<(String, Instant)>,
    pub banner_error: Option<String>,
    pub studio_mode: bool,
}

impl ChulivesApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .thread_name("chulives-rt")
            .build()
            .expect("tokio runtime");

        let settings = AppSettings::load_or_default();
        let secrets = SecretStore::open_default().ok();
        let is_live_flag = Arc::new(AtomicBool::new(false));

        let session = RoomSessionHandle::spawn(runtime.handle(), settings.clone());
        let updater = UpdaterHandle::spawn(
            runtime.handle(),
            settings.updater.github_repo.clone(),
            settings.updater.check_on_startup,
            settings.updater.periodic_check_hours,
            Arc::clone(&is_live_flag),
        );

        let win_ver = detect_windows_version();
        let available_encoders = detect_available_encoders();
        let monitors = enumerate_monitors();
        let windows = enumerate_windows();
        let render_devices = enumerate_render_devices();
        let capture_devices = enumerate_capture_devices();
        let audio_apps = enumerate_audio_apps(settings.audio.output_device_id.as_deref());

        let selected_source = monitors.first().map(|m| m.to_source());

        let (lw, lh, lrgba) = load_embedded_logo_rgba();
        let logo_img = ColorImage::from_rgba_unmultiplied([lw as usize, lh as usize], &lrgba);
        let logo_texture = Some(cc.egui_ctx.load_texture(
            "chulives-logo",
            logo_img,
            TextureOptions::LINEAR,
        ));

        let room_code_input = settings.last_room_code.clone();

        Self {
            _runtime: runtime,
            settings,
            secrets,
            session,
            updater,
            win_ver,
            available_encoders,
            monitors,
            windows,
            render_devices,
            capture_devices,
            audio_apps,
            source_picker_tab: 0,
            window_filter: String::new(),
            custom_exclude_input: String::new(),
            selected_source,
            logo_texture,
            local_preview_tex: None,
            local_preview_time: None,
            remote_textures: HashMap::new(),
            landing_tab: LandingTab::Quick,
            settings_tab: SettingsTab::General,
            room_code_input,
            name_missing_warn: false,
            device_forgotten_at: None,
            chat_draft: String::new(),
            chat_seen_count: 0,
            new_channel_draft: String::new(),
            creating_channel: false,
            bans_expanded: false,
            editing_nickname: false,
            draft_nickname: String::new(),
            copied_code_at: None,
            copied_link_at: None,
            dock_quick_settings_open: false,
            hide_local_preview: false,
            focused_tile_id: None,
            pin_modal_code: String::new(),
            pin_modal_input: String::new(),
            pin_modal_remember: true,
            pin_show_password: false,
            pin_modal_error: None,
            active_modal: ActiveModal::None,
            stage_mode: StageViewMode::Mosaic,
            banner_notice: None,
            banner_error: None,
            studio_mode: std::env::args().any(|a| a == "--studio"),
        }
    }

    pub fn save_settings(&self) {
        if let Err(err) = self.settings.save() {
            tracing::warn!(error = %err, "failed to persist config.json");
        }
    }

    pub fn refresh_capture_sources(&mut self) {
        self.monitors = enumerate_monitors();
        self.windows = enumerate_windows();
    }

    pub fn refresh_audio_devices(&mut self) {
        self.render_devices = enumerate_render_devices();
        self.capture_devices = enumerate_capture_devices();
        self.audio_apps = enumerate_audio_apps(self.settings.audio.output_device_id.as_deref());
    }

    pub fn start_create_room(&mut self) {
        let nick = self.settings.nickname.trim().to_string();
        if nick.is_empty() {
            self.name_missing_warn = true;
            return;
        }
        self.name_missing_warn = false;
        self.banner_error = None;
        self.studio_mode = false;
        self.hide_local_preview = false;
        self.save_settings();
        self.session.send(SessionCommand::CreateRoom {
            server_url: self.settings.server_url.clone(),
            nickname: nick,
        });
    }

    pub fn start_join_room(&mut self, raw_code: &str, explicit_pin: Option<String>) {
        let nick = self.settings.nickname.trim().to_string();
        if nick.is_empty() {
            self.name_missing_warn = true;
            return;
        }
        let code = format_room_code(raw_code);
        if code.is_empty() {
            return;
        }
        self.name_missing_warn = false;
        self.banner_error = None;
        self.studio_mode = false;
        self.hide_local_preview = false;
        self.settings.last_room_code = code.clone();
        self.save_settings();

        let pin = explicit_pin.or_else(|| {
            self.secrets
                .as_ref()
                .and_then(|s| s.get_room_pin(&code).ok().flatten())
                .map(|r| r.expose().to_string())
        });

        self.session.send(SessionCommand::JoinRoom {
            server_url: self.settings.server_url.clone(),
            code,
            nickname: nick,
            pin,
        });
    }

    pub fn push_video_settings(&mut self) {
        self.save_settings();
        self.session.send(SessionCommand::UpdateVideoSettings(
            self.settings.video.clone(),
        ));
    }

    pub fn push_audio_settings(&mut self) {
        self.save_settings();
        self.session.send(SessionCommand::UpdateAudioSettings(
            self.settings.audio.clone(),
        ));
    }

    fn process_events_and_textures(&mut self, ctx: &egui::Context, snap: &SessionSnapshot) {
        self.updater.set_live(snap.is_broadcasting);

        if self.settings.chat_open || snap.messages.len() < self.chat_seen_count {
            self.chat_seen_count = snap.messages.len();
        }

        if let Some(at) = self.copied_code_at {
            if at.elapsed() >= Duration::from_secs(2) {
                self.copied_code_at = None;
            }
        }
        if let Some(at) = self.copied_link_at {
            if at.elapsed() >= Duration::from_secs(2) {
                self.copied_link_at = None;
            }
        }
        if let Some(at) = self.device_forgotten_at {
            if at.elapsed() >= Duration::from_secs(2) {
                self.device_forgotten_at = None;
            }
        }

        for ev in self.session.drain_events() {
            match ev {
                SessionEvent::PinRequired { room_code, invalid } => {
                    self.pin_modal_code = room_code.clone();
                    self.pin_modal_input.clear();
                    self.pin_show_password = false;
                    if invalid {
                        if let Some(ref mut sec) = self.secrets {
                            let _ = sec.remove_room_pin(&room_code);
                        }
                        self.pin_modal_error =
                            Some("PIN incorreto. Verifique e tente novamente.".into());
                    } else {
                        self.pin_modal_error = None;
                    }
                    self.active_modal = ActiveModal::PinPrompt;
                }
                SessionEvent::Notice(msg) => {
                    self.banner_notice = Some((msg, Instant::now()));
                }
                SessionEvent::Error(err) => {
                    self.banner_error = Some(err);
                }
            }
        }

        if let Some((_, at)) = &self.banner_notice {
            if at.elapsed() >= Duration::from_secs(12) {
                self.banner_notice = None;
            }
        }

        // Upload latest local preview frame into a single reused GPU texture handle.
        if let Some(pf) = self.session.local_preview() {
            if self.local_preview_time != Some(pf.captured_at) {
                let img = ColorImage::from_rgba_unmultiplied(
                    [pf.width as usize, pf.height as usize],
                    &pf.rgba,
                );
                match &mut self.local_preview_tex {
                    Some(tex) => tex.set(img, TextureOptions::LINEAR),
                    None => {
                        self.local_preview_tex =
                            Some(ctx.load_texture("local-preview", img, TextureOptions::LINEAR));
                    }
                }
                self.local_preview_time = Some(pf.captured_at);
            }
        } else {
            self.local_preview_tex = None;
            self.local_preview_time = None;
            self.hide_local_preview = false;
        }

        // Upload latest decoded remote frames.
        let remotes = self.session.remote_frames();
        self.remote_textures.retain(|k, _| remotes.contains_key(k));
        for (key, frame) in remotes {
            let needs_upload = self
                .remote_textures
                .get(&key)
                .map(|(_, ts)| *ts != frame.updated_at)
                .unwrap_or(true);
            if needs_upload {
                let img = ColorImage::from_rgba_unmultiplied(
                    [frame.width as usize, frame.height as usize],
                    &frame.rgba,
                );
                if let Some((tex, ts)) = self.remote_textures.get_mut(&key) {
                    tex.set(img, TextureOptions::LINEAR);
                    *ts = frame.updated_at;
                } else {
                    let tex =
                        ctx.load_texture(format!("remote-{key}"), img, TextureOptions::LINEAR);
                    self.remote_textures.insert(key, (tex, frame.updated_at));
                }
            }
        }
    }
}

impl eframe::App for ChulivesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let snap = self.session.snapshot();
        let upd_state = self.updater.state();
        self.process_events_and_textures(ctx, &snap);

        // Adaptive repaint cadence: low CPU at idle, responsive 30 Hz during live preview/VU meters.
        if snap.is_broadcasting
            || !self.remote_textures.is_empty()
            || self.copied_code_at.is_some()
            || self.copied_link_at.is_some()
            || self.device_forgotten_at.is_some()
            || matches!(
                upd_state,
                UpdateState::Downloading { .. } | UpdateState::Checking
            )
            || matches!(
                snap.metrics.state,
                StreamLifecycleState::Preparing | StreamLifecycleState::Reconnecting
            )
            || matches!(
                snap.signaling_status,
                Some(SignalingStatus::Connecting | SignalingStatus::Reconnecting)
            )
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_millis(350));
        }

        // Global keyboard shortcuts matching screen-share (`Esc`, `M`).
        let typing = ctx.wants_keyboard_input();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.active_modal != ActiveModal::None {
                self.active_modal = ActiveModal::None;
            } else if self.dock_quick_settings_open {
                self.dock_quick_settings_open = false;
            } else if self.stage_mode == StageViewMode::Spotlight {
                self.stage_mode = StageViewMode::Mosaic;
                self.focused_tile_id = None;
            }
        }
        if !typing
            && self.active_modal == ActiveModal::None
            && (snap.room.is_some() || self.studio_mode)
            && ctx.input(|i| i.key_pressed(egui::Key::M))
        {
            self.stage_mode = match self.stage_mode {
                StageViewMode::Mosaic => StageViewMode::Spotlight,
                StageViewMode::Spotlight => StageViewMode::Mosaic,
            };
        }

        // Render main screen: Room/Studio view or Landing view.
        if snap.room.is_some() || self.studio_mode {
            views::room::show_room_view(self, ctx, &snap, &upd_state);
        } else {
            views::landing::show_landing_view(self, ctx, &snap, &upd_state);
        }

        // Render active modal dialogs on top.
        match self.active_modal {
            ActiveModal::None => {}
            ActiveModal::SourcePicker { switching_live } => {
                views::source_picker::show_source_picker_modal(self, ctx, switching_live);
            }
            ActiveModal::AudioMixer => {
                views::audio_mixer::show_audio_mixer_modal(self, ctx, &snap);
            }
            ActiveModal::Settings => {
                views::settings::show_settings_modal(self, ctx, &snap, &upd_state);
            }
            ActiveModal::PinPrompt => {
                views::landing::show_pin_modal(self, ctx);
            }
        }

        // Non-intrusive bottom-right update toast when a new signed GitHub Release is available.
        if let UpdateState::Available { ref manifest } = upd_state {
            if self.active_modal != ActiveModal::Settings {
                egui::Area::new(egui::Id::new("update-available-banner"))
                    .order(egui::Order::Foreground)
                    .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(Palette::CARD)
                            .stroke(egui::Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_50))
                            .corner_radius(egui::CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    ui.label(text_semibold(
                                        format!("Atualização v{} disponível", manifest.version),
                                        12.5,
                                        Palette::FG,
                                    ));
                                    if mri_button(
                                        ui,
                                        ButtonVariant::Primary,
                                        Some(Icon::Download),
                                        "Ver detalhes",
                                        None,
                                        28.0,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        self.settings_tab = SettingsTab::Updates;
                                        self.active_modal = ActiveModal::Settings;
                                    }
                                });
                            });
                    });
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        tracing::info!("CHULIVES exiting cleanly; releasing capture, audio, and network resources");
        self.save_settings();
        self.session.send(SessionCommand::Shutdown);
        self.updater.shutdown();
        std::thread::sleep(Duration::from_millis(120));
    }
}
