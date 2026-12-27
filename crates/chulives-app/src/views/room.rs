//! Main room & studio workspace view: Topbar, Sidebar (channels, participants,
//! moderation, chat), Live Stage (local GPU preview + remote WebRTC tiles),
//! Live Telemetry HUD, and Floating Control Dock.

use chulives_core::config::{EncoderPreference, QualityPreset, ResolutionPreset};
use chulives_core::metrics::{format_bitrate, StreamLifecycleState};
use chulives_core::protocol::{MediaMode, ShareKind};
use chulives_core::APP_NAME;
use chulives_transport::{SessionCommand, SessionSnapshot, SignalingStatus};
use chulives_updater::UpdateState;
use egui::{CornerRadius, RichText, Stroke};

use crate::app::{ActiveModal, ChulivesApp, StageViewMode};
use crate::theme::{
    danger_button, draw_vu_meter, primary_button, secondary_button, status_pill, Palette,
};

pub fn show_room_view(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    render_topbar(app, ctx, snap, upd_state);

    if snap.room.is_some() {
        render_sidebar(app, ctx, snap);
    }

    render_bottom_dock(app, ctx, snap);

    render_stage(app, ctx, snap);
}

fn render_topbar(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    egui::TopBottomPanel::top("room-topbar")
        .exact_height(52.0)
        .frame(
            egui::Frame::new()
                .fill(Palette::CARD)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if let Some(ref tex) = app.logo_texture {
                    ui.image((tex.id(), egui::vec2(24.0, 24.0)));
                }
                ui.label(
                    RichText::new(APP_NAME)
                        .strong()
                        .size(15.0)
                        .color(Palette::FG),
                );

                ui.add_space(6.0);
                if let Some(ref room) = snap.room {
                    egui::Frame::new()
                        .fill(Palette::PRIMARY_SOFT)
                        .stroke(Stroke::new(1.0_f32, Palette::PRIMARY))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if let Some(ref name) = room.name {
                                    ui.label(
                                        RichText::new(name).strong().size(12.5).color(Palette::FG),
                                    );
                                    ui.label(RichText::new("·").color(Palette::PRIMARY));
                                }
                                ui.label(
                                    RichText::new(&room.code)
                                        .monospace()
                                        .strong()
                                        .size(12.5)
                                        .color(Palette::PRIMARY),
                                );
                            });
                        });

                    if ui.small_button("Copiar código").clicked() {
                        ui.ctx().copy_text(room.code.clone());
                        app.banner_notice = Some((
                            format!("Código {} copiado.", room.code),
                            std::time::Instant::now(),
                        ));
                    }
                    if ui.small_button("Copiar link").clicked() {
                        let base = app.settings.server_url.trim_end_matches('/');
                        let link = format!("{base}/sala/{}", room.code);
                        ui.ctx().copy_text(link);
                        app.banner_notice =
                            Some(("Link da sala copiado.".into(), std::time::Instant::now()));
                    }

                    let mode_label = match snap.public_config.mode {
                        MediaMode::Mesh => "Mesh P2P",
                        MediaMode::Sfu => "Cloudflare SFU",
                    };
                    ui.label(
                        RichText::new(mode_label)
                            .size(11.0)
                            .color(Palette::MUTED_FG),
                    );
                } else {
                    status_pill(
                        ui,
                        "Estúdio Local (sem sala)",
                        Palette::PRIMARY,
                        Palette::PRIMARY_SOFT,
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_button(ui, "Config", false).clicked() {
                        app.active_modal = ActiveModal::Settings;
                    }

                    // Host lock toggle
                    if let Some(ref room) = snap.room {
                        let is_host = snap
                            .self_id
                            .as_ref()
                            .and_then(|sid| room.participants.iter().find(|p| &p.id == sid))
                            .map(|p| p.host)
                            .unwrap_or(false);
                        if is_host {
                            let lbl = if room.locked { "Trancada" } else { "Trancar" };
                            if secondary_button(ui, lbl, room.locked).clicked() {
                                app.session.send(SessionCommand::ToggleLock);
                            }
                        }

                        // Stage layout toggle
                        let mode_lbl = match app.stage_mode {
                            StageViewMode::Mosaic => "Mosaico",
                            StageViewMode::Spotlight => "Destaque",
                        };
                        if secondary_button(ui, mode_lbl, false).clicked() {
                            app.stage_mode = match app.stage_mode {
                                StageViewMode::Mosaic => StageViewMode::Spotlight,
                                StageViewMode::Spotlight => StageViewMode::Mosaic,
                            };
                        }
                    }

                    // Lifecycle status pill
                    let (st_label, st_color, st_fill) = match snap.metrics.state {
                        StreamLifecycleState::Live => (
                            format!("AO VIVO · {}", snap.metrics.formatted_duration()),
                            Palette::PRIMARY,
                            Palette::PRIMARY_SOFT,
                        ),
                        StreamLifecycleState::Preparing => (
                            "Preparando...".into(),
                            Palette::WARNING,
                            Palette::WARNING_SOFT,
                        ),
                        StreamLifecycleState::Reconnecting => (
                            "Reconectando...".into(),
                            Palette::WARNING,
                            Palette::WARNING_SOFT,
                        ),
                        StreamLifecycleState::Error => (
                            "Erro".into(),
                            Palette::DESTRUCTIVE,
                            Palette::DESTRUCTIVE_SOFT,
                        ),
                        StreamLifecycleState::Idle => match snap.signaling_status {
                            Some(SignalingStatus::Open) => {
                                ("Conectado".into(), Palette::CONNECTED, Palette::ELEVATED)
                            }
                            Some(SignalingStatus::Reconnecting) => (
                                "Reconectando...".into(),
                                Palette::WARNING,
                                Palette::WARNING_SOFT,
                            ),
                            _ => ("Pronto".into(), Palette::MUTED_FG, Palette::ELEVATED),
                        },
                    };
                    status_pill(ui, &st_label, st_color, st_fill);

                    if matches!(upd_state, UpdateState::DeferredWhileLive { .. }) {
                        status_pill(
                            ui,
                            "Update adiado (live ativa)",
                            Palette::WARNING,
                            Palette::WARNING_SOFT,
                        );
                    }
                });
            });
        });
}

fn render_sidebar(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    let Some(ref room) = snap.room else { return };
    let self_part = snap
        .self_id
        .as_ref()
        .and_then(|sid| room.participants.iter().find(|p| &p.id == sid));
    let is_host = self_part.map(|p| p.host).unwrap_or(false);
    let is_mod = self_part.map(|p| p.can_moderate()).unwrap_or(false);
    let self_channel = self_part.and_then(|p| p.channel.as_deref());

    egui::SidePanel::left("room-sidebar")
        .resizable(true)
        .default_width(270.0)
        .min_width(230.0)
        .max_width(360.0)
        .frame(
            egui::Frame::new()
                .fill(Palette::CARD)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ctx, |ui| {
            // Sub-channels (if permanent room)
            if let Some(ref channels) = room.channels {
                ui.label(
                    RichText::new("SUB-SALAS")
                        .size(10.5)
                        .strong()
                        .color(Palette::MUTED_FG),
                );
                ui.add_space(4.0);
                if secondary_button(ui, "Sala principal", self_channel.is_none()).clicked() {
                    app.session.send(SessionCommand::JoinChannel(None));
                }
                for ch in channels {
                    let in_ch = self_channel == Some(ch.id.as_str());
                    ui.horizontal(|ui| {
                        if secondary_button(ui, &ch.name, in_ch).clicked() {
                            app.session
                                .send(SessionCommand::JoinChannel(Some(ch.id.clone())));
                        }
                        if is_mod
                            && ui
                                .small_button("×")
                                .on_hover_text("Apagar sub-sala")
                                .clicked()
                        {
                            app.session
                                .send(SessionCommand::DeleteChannel(ch.id.clone()));
                        }
                    });
                }
                if is_mod {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [ui.available_width() - 56.0, 26.0],
                            egui::TextEdit::singleline(&mut app.new_channel_draft)
                                .hint_text("Nova sub-sala"),
                        );
                        if ui.small_button("+").clicked()
                            && !app.new_channel_draft.trim().is_empty()
                        {
                            let name = app.new_channel_draft.trim().to_string();
                            app.new_channel_draft.clear();
                            app.session.send(SessionCommand::CreateChannel(name));
                        }
                    });
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
            }

            // Participants
            ui.label(
                RichText::new(format!("PARTICIPANTES ({})", room.participants.len()))
                    .size(10.5)
                    .strong()
                    .color(Palette::MUTED_FG),
            );
            ui.add_space(6.0);

            egui::ScrollArea::vertical()
                .id_salt("participants-scroll")
                .max_height(220.0)
                .show(ui, |ui| {
                    for p in &room.participants {
                        let is_self = snap.self_id.as_deref() == Some(p.id.as_str());
                        egui::Frame::new()
                            .fill(Palette::ELEVATED)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_self {
                                    Palette::PRIMARY
                                } else {
                                    Palette::BORDER
                                },
                            ))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let role_tag = if p.host {
                                        "★ "
                                    } else if p.admin.unwrap_or(false) {
                                        "🛡 "
                                    } else {
                                        ""
                                    };
                                    ui.label(
                                        RichText::new(format!("{role_tag}{}", p.nickname))
                                            .strong()
                                            .size(12.5)
                                            .color(Palette::FG),
                                    );
                                    if is_self {
                                        ui.label(
                                            RichText::new("(você)")
                                                .size(11.0)
                                                .color(Palette::MUTED_FG),
                                        );
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !is_self && p.is_sharing() {
                                                let watch_key = format!("{}:screen", p.id);
                                                let watching =
                                                    snap.watched_keys.contains(&watch_key);
                                                let lbl =
                                                    if watching { "Parar" } else { "Assistir" };
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(lbl)
                                                                .size(11.0)
                                                                .color(if watching {
                                                                    Palette::FG
                                                                } else {
                                                                    Palette::PRIMARY_FG
                                                                })
                                                                .strong(),
                                                        )
                                                        .fill(if watching {
                                                            Palette::MUTED_SURFACE
                                                        } else {
                                                            Palette::PRIMARY
                                                        }),
                                                    )
                                                    .clicked()
                                                {
                                                    app.session.send(SessionCommand::ToggleWatch {
                                                        peer_id: p.id.clone(),
                                                        kind: ShareKind::Screen,
                                                    });
                                                }
                                            }
                                            if !is_self && is_mod && !p.host {
                                                if ui
                                                    .small_button("Expulsar")
                                                    .on_hover_text("Expulsar e banir da sala")
                                                    .clicked()
                                                {
                                                    app.session.send(SessionCommand::KickPeer(
                                                        p.id.clone(),
                                                    ));
                                                }
                                                if is_host {
                                                    let next_adm = !p.admin.unwrap_or(false);
                                                    let lbl =
                                                        if next_adm { "+Mod" } else { "-Mod" };
                                                    if ui.small_button(lbl).clicked() {
                                                        app.session.send(
                                                            SessionCommand::SetAdmin {
                                                                id: p.id.clone(),
                                                                admin: next_adm,
                                                            },
                                                        );
                                                    }
                                                }
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(4.0);
                    }
                });

            if is_mod && !snap.bans.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("BANIDOS ({})", snap.bans.len()))
                        .size(10.0)
                        .strong()
                        .color(Palette::DESTRUCTIVE),
                );
                for ban in &snap.bans {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&ban.nickname).size(11.5));
                        if ui.small_button("Desbanir").clicked() {
                            app.session.send(SessionCommand::UnbanPeer(ban.id.clone()));
                        }
                    });
                }
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Chat section
            ui.label(
                RichText::new("BATE-PAPO")
                    .size(10.5)
                    .strong()
                    .color(Palette::MUTED_FG),
            );
            ui.add_space(4.0);

            let chat_h = (ui.available_height() - 48.0).max(80.0);
            egui::ScrollArea::vertical()
                .id_salt("chat-scroll")
                .max_height(chat_h)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if snap.messages.is_empty() {
                        ui.label(
                            RichText::new("Nenhuma mensagem ainda.")
                                .size(11.5)
                                .color(Palette::MUTED_FG),
                        );
                    }
                    for m in &snap.messages {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new(format!("{}:", m.nickname))
                                    .strong()
                                    .size(12.0)
                                    .color(Palette::PRIMARY),
                            );
                            ui.label(RichText::new(&m.text).size(12.0).color(Palette::FG));
                        });
                    }
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let resp = ui.add_sized(
                    [ui.available_width() - 62.0, 30.0],
                    egui::TextEdit::singleline(&mut app.chat_draft)
                        .hint_text("Escrever no chat..."),
                );
                let send_hit = (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    || ui.button("Enviar").clicked();
                if send_hit && !app.chat_draft.trim().is_empty() {
                    let msg = app.chat_draft.trim().to_string();
                    app.chat_draft.clear();
                    app.session.send(SessionCommand::SendChat(msg));
                }
            });
        });
}

fn render_bottom_dock(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    egui::TopBottomPanel::bottom("control-dock")
        .frame(
            egui::Frame::new()
                .fill(Palette::CARD)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .inner_margin(egui::Margin::symmetric(16, 10)),
        )
        .show(ctx, |ui| {
            // Telemetry strip above controls when broadcasting
            if snap.is_broadcasting {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let m = &snap.metrics;
                    ui.label(
                        RichText::new(format!(
                            "{}×{} · {:.0} FPS",
                            m.video_width, m.video_height, m.encoded_fps
                        ))
                        .strong()
                        .size(12.0)
                        .color(Palette::FG),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Bitrate: {} (alvo {})",
                            m.formatted_bitrate(),
                            format_bitrate(m.target_bitrate_bps)
                        ))
                        .size(12.0)
                        .color(Palette::PRIMARY),
                    );
                    ui.label(
                        RichText::new(format!("Perdidos: {}", m.total_dropped_frames()))
                            .size(12.0)
                            .color(if m.total_dropped_frames() > 20 {
                                Palette::WARNING
                            } else {
                                Palette::MUTED_FG
                            }),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Encoder: {} ({:.1} ms)",
                            m.encoder_name, m.encode_latency_ms
                        ))
                        .size(12.0)
                        .color(Palette::MUTED_FG),
                    );
                    ui.label(
                        RichText::new(&m.audio_mode_detail)
                            .size(11.5)
                            .color(Palette::CONNECTED),
                    );
                });
                ui.add_space(6.0);
            }

            // Main control dock actions + live compact VU meters
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                if snap.is_broadcasting {
                    if danger_button(ui, "Parar transmissão").clicked() {
                        app.session.send(SessionCommand::StopBroadcast);
                    }
                    if secondary_button(ui, "Trocar fonte", false).clicked() {
                        app.refresh_capture_sources();
                        app.active_modal = ActiveModal::SourcePicker {
                            switching_live: true,
                        };
                    }
                } else if primary_button(ui, "Compartilhar tela / janela").clicked() {
                    app.refresh_capture_sources();
                    app.refresh_audio_devices();
                    app.active_modal = ActiveModal::SourcePicker {
                        switching_live: false,
                    };
                }

                // Desktop/App audio mute toggle
                let desk_lbl = if app.settings.audio.desktop_muted {
                    "Som da Live: Mudo"
                } else {
                    "Som da Live: ON"
                };
                if secondary_button(ui, desk_lbl, !app.settings.audio.desktop_muted).clicked() {
                    app.settings.audio.desktop_muted = !app.settings.audio.desktop_muted;
                    app.push_audio_settings();
                }

                // Mic toggle
                let mic_lbl = if !app.settings.audio.mic_enabled {
                    "Microfone: OFF"
                } else if app.settings.audio.mic_muted {
                    "Mic: Mudo"
                } else {
                    "Mic: ON"
                };
                if secondary_button(
                    ui,
                    mic_lbl,
                    app.settings.audio.mic_enabled && !app.settings.audio.mic_muted,
                )
                .clicked()
                {
                    if !app.settings.audio.mic_enabled {
                        app.settings.audio.mic_enabled = true;
                        app.settings.audio.mic_muted = false;
                    } else {
                        app.settings.audio.mic_muted = !app.settings.audio.mic_muted;
                    }
                    app.push_audio_settings();
                }

                // Deafen toggle
                if secondary_button(
                    ui,
                    if app.settings.audio.deafened {
                        "Fone: Silenciado"
                    } else {
                        "Fone: ON"
                    },
                    app.settings.audio.deafened,
                )
                .clicked()
                {
                    app.settings.audio.deafened = !app.settings.audio.deafened;
                    app.push_audio_settings();
                }

                if secondary_button(
                    ui,
                    "Mixer & Exclusões",
                    app.active_modal == ActiveModal::AudioMixer,
                )
                .clicked()
                {
                    app.refresh_audio_devices();
                    app.active_modal = ActiveModal::AudioMixer;
                }

                // Inline compact quality / resolution / cursor quick selectors
                egui::ComboBox::from_id_salt("dock-res")
                    .width(84.0)
                    .selected_text(app.settings.video.resolution.label())
                    .show_ui(ui, |ui| {
                        for r in ResolutionPreset::ALL {
                            if ui
                                .selectable_value(&mut app.settings.video.resolution, r, r.label())
                                .changed()
                            {
                                app.push_video_settings();
                            }
                        }
                    });

                egui::ComboBox::from_id_salt("dock-qual")
                    .width(126.0)
                    .selected_text(app.settings.video.quality.label())
                    .show_ui(ui, |ui| {
                        for q in QualityPreset::ALL {
                            if ui
                                .selectable_value(&mut app.settings.video.quality, q, q.label())
                                .changed()
                            {
                                app.settings.video.fps_override = None;
                                app.push_video_settings();
                            }
                        }
                    });

                if ui
                    .checkbox(&mut app.settings.video.capture_cursor, "Cursor")
                    .changed()
                {
                    app.push_video_settings();
                }

                egui::ComboBox::from_id_salt("dock-enc")
                    .width(96.0)
                    .selected_text(match app.settings.video.encoder_preference {
                        EncoderPreference::Auto => "Enc: Auto",
                        EncoderPreference::HardwareOnly => "Enc: GPU",
                        EncoderPreference::Software => "Enc: CPU",
                    })
                    .show_ui(ui, |ui| {
                        for pref in [
                            EncoderPreference::Auto,
                            EncoderPreference::HardwareOnly,
                            EncoderPreference::Software,
                        ] {
                            if ui
                                .selectable_value(
                                    &mut app.settings.video.encoder_preference,
                                    pref,
                                    pref.label(),
                                )
                                .changed()
                            {
                                app.push_video_settings();
                            }
                        }
                    });

                // Live compact VU meters right inside the dock
                if snap.is_broadcasting {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("SYS").size(9.5).color(Palette::MUTED_FG));
                            draw_vu_meter(
                                ui,
                                snap.metrics.desktop_peak,
                                app.settings.audio.desktop_muted,
                                68.0,
                                8.0,
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("MIC").size(9.5).color(Palette::MUTED_FG));
                            draw_vu_meter(
                                ui,
                                snap.metrics.mic_peak,
                                app.settings.audio.mic_muted || !app.settings.audio.mic_enabled,
                                68.0,
                                8.0,
                            );
                        });
                    });
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let leave_lbl = if snap.room.is_some() {
                        "Sair da sala"
                    } else {
                        "Voltar"
                    };
                    if danger_button(ui, leave_lbl).clicked() {
                        app.session.send(SessionCommand::LeaveRoom);
                        app.studio_mode = false;
                        app.active_modal = ActiveModal::None;
                    }
                });
            });
        });
}

fn render_stage(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(Palette::BG).inner_margin(egui::Margin::same(16)))
        .show(ctx, |ui| {
            // Notices & warnings banner
            if let Some(err) = app.banner_error.clone() {
                egui::Frame::new()
                    .fill(Palette::DESTRUCTIVE_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::DESTRUCTIVE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&err).color(Palette::FG).size(12.5));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Fechar").clicked() {
                                    app.banner_error = None;
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
            }

            if let Some((ref notice, _)) = app.banner_notice {
                egui::Frame::new()
                    .fill(Palette::WARNING_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::WARNING))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(notice).color(Palette::FG).size(12.5));
                    });
                ui.add_space(8.0);
            }

            if snap.source_minimized {
                egui::Frame::new()
                    .fill(Palette::WARNING_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::WARNING))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "A janela capturada está minimizada: o Windows Graphics Capture congela o último quadro até você restaurá-la.",
                            )
                            .color(Palette::WARNING)
                            .size(12.0),
                        );
                    });
                ui.add_space(8.0);
            }

            if let Some(ref awarn) = snap.audio_warning {
                egui::Frame::new()
                    .fill(Palette::ELEVATED)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER_STRONG))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(RichText::new(awarn).color(Palette::WARNING).size(11.5));
                    });
                ui.add_space(8.0);
            }

            // Collect all visible stage tiles (local broadcast preview + watched remote streams)
            let mut tiles: Vec<(String, String, egui::TextureId, [usize; 2], bool)> = Vec::new();
            if let Some(ref tex) = app.local_preview_tex {
                let label = snap
                    .active_source_label
                    .clone()
                    .unwrap_or_else(|| "Sua transmissão".into());
                tiles.push((
                    "local".into(),
                    format!("Você · {label}"),
                    tex.id(),
                    tex.size(),
                    true,
                ));
            }
            for (key, (tex, _)) in &app.remote_textures {
                let peer_id = key.split("::").next().unwrap_or(key);
                let nick = snap
                    .room
                    .as_ref()
                    .and_then(|r| r.participants.iter().find(|p| p.id == peer_id))
                    .map(|p| p.nickname.as_str())
                    .unwrap_or("Participante");
                tiles.push((key.clone(), nick.to_string(), tex.id(), tex.size(), false));
            }

            if tiles.is_empty() {
                // Empty stage matching screen-share's EmptyStage.tsx
                let avail = ui.available_size();
                ui.allocate_ui_with_layout(
                    avail,
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        egui::Frame::new()
                            .fill(Palette::CARD)
                            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                            .corner_radius(CornerRadius::same(16))
                            .inner_margin(egui::Margin::same(32))
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("Nenhuma transmissão no palco")
                                            .strong()
                                            .size(20.0)
                                            .color(Palette::FG),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(
                                            "Clique em \"Compartilhar tela / janela\" para iniciar com captura nativa WGC + áudio isolado ou exclusão do Discord.",
                                        )
                                        .size(13.0)
                                        .color(Palette::MUTED_FG),
                                    );
                                    ui.add_space(16.0);
                                    if primary_button(ui, "Escolher monitor ou janela").clicked() {
                                        app.refresh_capture_sources();
                                        app.refresh_audio_devices();
                                        app.active_modal = ActiveModal::SourcePicker {
                                            switching_live: false,
                                        };
                                    }
                                });
                            });
                    },
                );
                return;
            }

            let avail = ui.available_size();
            let count = tiles.len();
            let cols = if app.stage_mode == StageViewMode::Spotlight || count == 1 {
                1
            } else if count <= 4 {
                2
            } else {
                3
            };
            let rows = count.div_ceil(cols).max(1);
            let tile_w = ((avail.x - (cols as f32 - 1.0) * 12.0) / cols as f32).max(200.0);
            let tile_h = ((avail.y - (rows as f32 - 1.0) * 12.0) / rows as f32).max(160.0);

            egui::Grid::new("stage-grid")
                .num_columns(cols)
                .spacing(egui::vec2(12.0, 12.0))
                .show(ui, |ui| {
                    for (idx, (_, title, tex_id, [tw, th], is_self)) in tiles.iter().enumerate() {
                        render_video_tile(ui, title, *tex_id, *tw, *th, *is_self, tile_w, tile_h);
                        if (idx + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_video_tile(
    ui: &mut egui::Ui,
    title: &str,
    tex_id: egui::TextureId,
    tw: usize,
    th: usize,
    is_self: bool,
    box_w: f32,
    box_h: f32,
) {
    egui::Frame::new()
        .fill(Palette::CARD)
        .stroke(Stroke::new(
            1.0_f32,
            if is_self {
                Palette::PRIMARY
            } else {
                Palette::BORDER
            },
        ))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2(box_w - 14.0, box_h - 14.0));
            ui.vertical(|ui| {
                let inner_w = (box_w - 18.0).max(120.0);
                let inner_h = (box_h - 46.0).max(90.0);
                let aspect = (tw.max(1) as f32) / (th.max(1) as f32);
                let (draw_w, draw_h) = if inner_w / inner_h > aspect {
                    (inner_h * aspect, inner_h)
                } else {
                    (inner_w, inner_w / aspect)
                };

                ui.allocate_ui_with_layout(
                    egui::vec2(inner_w, inner_h),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.image((tex_id, egui::vec2(draw_w, draw_h)));
                    },
                );

                ui.horizontal(|ui| {
                    if is_self {
                        ui.label(
                            RichText::new("PRÉVIA AO VIVO")
                                .size(10.0)
                                .strong()
                                .color(Palette::PRIMARY),
                        );
                    }
                    ui.label(RichText::new(title).size(12.0).color(Palette::FG));
                });
            });
        });
}
