//! Room & Studio workspace faithfully matching `screen-share`'s 3-column Discord layout:
//! - `RoomTopbar`: brand, room code badge, Mosaico/Destaque tabs, lock, participants, status, chat toggle
//! - `RoomSidebar`: invite code card, sub-channels & Discord participant rows, bottom-pinned `DiscordVoicePanel`
//! - `ChatPanel`: collapsible right column with grouped messages and instant composer
//! - `Stage`: `EmptyStage`, `AvailableCards`/`AvailableStrip`, `StreamTile` overlays, and floating pill `ControlDock`

use std::time::Instant;

use chulives_core::config::{AudioCaptureMode, EncoderPreference, QualityPreset, ResolutionPreset};
use chulives_core::metrics::StreamLifecycleState;
use chulives_core::protocol::{
    same_channel, MediaMode, Participant, RoomState, ShareKind, MAX_CHANNEL_NAME, MAX_CHAT_LENGTH,
    MAX_NICKNAME,
};
use chulives_core::APP_NAME;
use chulives_transport::{SessionCommand, SessionSnapshot, SignalingStatus};
use chulives_updater::UpdateState;
use egui::{
    epaint::Shadow, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui,
};

use crate::app::{ActiveModal, ChulivesApp, StageViewMode};
use crate::icons::{draw_icon, paint_icon, Icon};
use crate::theme::{
    family_bold, family_semibold, text_bold, text_extrabold, text_mono, text_regular,
    text_semibold, Palette, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XL,
};
use crate::ui_kit::{
    badge_pill, dock_circle_button, draw_avatar, draw_vu_meter, icon_button, mri_button,
    mri_text_input, paint_avatar, segmented_tabs, tile_overlay_button, ButtonVariant,
};

pub fn show_room_view(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    render_topbar(app, ctx, snap, upd_state);
    render_left_sidebar(app, ctx, snap);
    if snap.room.is_some() && app.settings.chat_open {
        render_right_chat_panel(app, ctx, snap);
    }
    render_center_stage(app, ctx, snap);
}

// ============================================================================
// 1. TOPBAR (RoomTopbar.tsx)
// ============================================================================

fn render_topbar(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    let visible_tile_count = count_visible_tiles(app);

    egui::TopBottomPanel::top("room-topbar")
        .exact_height(54.0)
        .frame(
            egui::Frame::new()
                .fill(Palette::TOPBAR)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;

                if let Some(ref tex) = app.logo_texture {
                    ui.image((tex.id(), vec2(22.0, 22.0)));
                }
                ui.label(text_extrabold(APP_NAME, 14.5, Palette::FG));

                // Room code pill (`border-primary/30 bg-primary/10`)
                if let Some(ref room) = snap.room {
                    egui::Frame::new()
                        .fill(Palette::PRIMARY_TINT_10)
                        .stroke(Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_30))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(egui::Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.spacing_mut().interact_size.y = 14.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                draw_icon(ui, 12.0, Icon::Link2, Palette::PRIMARY);
                                if let Some(ref name) = room.name {
                                    ui.label(text_semibold(name, 12.0, Palette::FG));
                                    ui.label(text_regular("·", 12.0, Palette::PRIMARY_BORDER_50));
                                }
                                ui.label(text_mono(&room.code, 12.0, Palette::PRIMARY));
                            });
                        });

                    let mode_label = match snap.public_config.mode {
                        MediaMode::Mesh => "Mesh P2P",
                        MediaMode::Sfu => "Cloudflare SFU",
                    };
                    badge_pill(
                        ui,
                        None,
                        None,
                        mode_label,
                        Palette::MUTED_FG,
                        Palette::CARD,
                        Palette::BORDER,
                    );
                } else {
                    badge_pill(
                        ui,
                        Some(Icon::MonitorPlay),
                        None,
                        "Estúdio Local",
                        Palette::PRIMARY,
                        Palette::PRIMARY_TINT_10,
                        Palette::PRIMARY_BORDER_30,
                    );
                }

                // Right-aligned controls (matching RoomTopbar.tsx order)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    if icon_button(
                        ui,
                        Icon::Settings,
                        32.0,
                        ButtonVariant::Ghost,
                        "Configurações e atualizações",
                    )
                    .clicked()
                    {
                        app.active_modal = ActiveModal::Settings;
                    }

                    // Chat panel toggle when in a room
                    if snap.room.is_some() {
                        let unread = snap.messages.len().saturating_sub(app.chat_seen_count);
                        let label = if !app.settings.chat_open && unread > 0 {
                            format!("Chat ({unread})")
                        } else {
                            "Chat".into()
                        };
                        let variant = if app.settings.chat_open {
                            ButtonVariant::Secondary
                        } else if unread > 0 {
                            ButtonVariant::PrimarySoft
                        } else {
                            ButtonVariant::Ghost
                        };
                        if mri_button(
                            ui,
                            variant,
                            Some(Icon::MessageSquare),
                            &label,
                            None,
                            32.0,
                            false,
                        )
                        .on_hover_text(if app.settings.chat_open {
                            "Recolher bate-papo"
                        } else {
                            "Abrir bate-papo"
                        })
                        .clicked()
                        {
                            app.settings.chat_open = !app.settings.chat_open;
                            if app.settings.chat_open {
                                app.chat_seen_count = snap.messages.len();
                            }
                            app.save_settings();
                        }
                    }

                    // Connection / Live lifecycle status
                    let (dot_col, st_txt) = match snap.metrics.state {
                        StreamLifecycleState::Live => (
                            Palette::PRIMARY,
                            format!("AO VIVO · {}", snap.metrics.formatted_duration()),
                        ),
                        StreamLifecycleState::Preparing => (Palette::AMBER, "Preparando".into()),
                        StreamLifecycleState::Reconnecting => {
                            (Palette::AMBER, "Reconectando".into())
                        }
                        StreamLifecycleState::Error => (Palette::DESTRUCTIVE, "Erro".into()),
                        StreamLifecycleState::Idle => match snap.signaling_status {
                            Some(SignalingStatus::Open) => (Palette::EMERALD, "Conectado".into()),
                            Some(SignalingStatus::Connecting) => {
                                (Palette::AMBER, "Conectando".into())
                            }
                            Some(SignalingStatus::Reconnecting) => {
                                (Palette::AMBER, "Reconectando".into())
                            }
                            _ => (Palette::MUTED_FG, "Local".into()),
                        },
                    };
                    // In right_to_left layout: label first (rightmost), dot second (left of label) -> renders as `● Status`
                    ui.label(text_semibold(
                        st_txt,
                        12.0,
                        if snap.metrics.state == StreamLifecycleState::Live {
                            Palette::PRIMARY
                        } else {
                            Palette::MUTED_FG
                        },
                    ));
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, dot_col);

                    // Participant count pill + Host lock + Mosaico/Destaque segmented tabs
                    if let Some(ref room) = snap.room {
                        badge_pill(
                            ui,
                            Some(Icon::Users),
                            None,
                            &room.participants.len().to_string(),
                            Palette::MUTED_FG,
                            Palette::CARD,
                            Palette::BORDER,
                        );

                        let is_host = snap
                            .self_id
                            .as_ref()
                            .and_then(|sid| room.participants.iter().find(|p| &p.id == sid))
                            .map(|p| p.host)
                            .unwrap_or(false);

                        ui.add_enabled_ui(is_host, |ui| {
                            let resp = mri_button(
                                ui,
                                if room.locked {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Outline
                                },
                                Some(if room.locked {
                                    Icon::Lock
                                } else {
                                    Icon::Unlock
                                }),
                                if room.locked { "Trancada" } else { "Trancar" },
                                None,
                                32.0,
                                false,
                            )
                            .on_hover_text(if is_host {
                                "Trancar a sala para novas entradas"
                            } else {
                                "Somente o host pode trancar a sala"
                            });
                            if resp.clicked() {
                                app.session.send(SessionCommand::ToggleLock);
                            }
                        });
                    }

                    // Mosaico / Destaque segmented tabs (`MriSegmentedTabs`)
                    ui.add_enabled_ui(visible_tile_count > 1, |ui| {
                        if segmented_tabs(
                            ui,
                            &mut app.stage_mode,
                            &[
                                (StageViewMode::Mosaic, Some(Icon::Grid2x2), "Mosaico"),
                                (StageViewMode::Spotlight, Some(Icon::Square), "Destaque"),
                            ],
                            false,
                            26.0,
                        ) && app.stage_mode == StageViewMode::Mosaic
                        {
                            app.focused_tile_id = None;
                        }
                    });

                    if matches!(upd_state, UpdateState::DeferredWhileLive { .. }) {
                        badge_pill(
                            ui,
                            Some(Icon::Download),
                            None,
                            "Update adiado",
                            Palette::AMBER,
                            Palette::AMBER_SOFT,
                            Palette::AMBER_BORDER,
                        );
                    }
                });
            });
        });
}

// ============================================================================
// 2. LEFT SIDEBAR + DISCORD VOICE PANEL (RoomSidebar.tsx + DiscordVoicePanel.tsx)
// ============================================================================

fn render_left_sidebar(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    egui::SidePanel::left("room-sidebar")
        .resizable(true)
        .default_width(264.0)
        .min_width(240.0)
        .max_width(330.0)
        .frame(
            egui::Frame::new()
                .fill(Palette::SIDEBAR)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .inner_margin(egui::Margin::ZERO),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Bottom-pinned DiscordVoicePanel (exact reserved height so it sticks flush to bottom)
            let voice_panel_h = if snap.is_broadcasting { 182.0 } else { 150.0 };
            let top_section_h = (ui.available_height() - voice_panel_h).max(160.0);

            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), top_section_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.set_min_height(top_section_h);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    // Top Invite Card (`p-2.5` -> `rounded-xl border border-border/70 bg-card/70 p-2.5`)
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            if let Some(ref room) = snap.room {
                                render_invite_card(app, ui, room);
                            } else {
                                render_studio_card(app, ui);
                            }
                        });

                    // Horizontal divider
                    let sep = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
                    ui.painter()
                        .rect_filled(sep, CornerRadius::ZERO, Palette::BORDER);

                    if let Some(ref room) = snap.room {
                        render_participants_section(app, ui, snap, room);
                    } else {
                        render_studio_sources_summary(app, ui, snap);
                    }
                },
            );

            // Pinned bottom Discord Voice & Stream control panel
            render_discord_voice_panel(app, ui, snap);
        });
}

fn render_invite_card(app: &mut ChulivesApp, ui: &mut Ui, room: &RoomState) {
    egui::Frame::new()
        .fill(Palette::CARD_ELEVATED)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(ref name) = room.name {
                ui.label(text_bold(name, 13.5, Palette::FG));
            } else {
                ui.label(text_semibold("CÓDIGO DA SALA", 10.0, Palette::MUTED_FG));
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(text_mono(&room.code, 16.0, Palette::FG));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let copied = app.copied_code_at.is_some();
                    if icon_button(
                        ui,
                        if copied { Icon::Check } else { Icon::Copy },
                        28.0,
                        if copied {
                            ButtonVariant::EmeraldSoft
                        } else {
                            ButtonVariant::Ghost
                        },
                        "Copiar código da sala",
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(room.code.clone());
                        app.copied_code_at = Some(Instant::now());
                    }
                });
            });

            ui.add_space(8.0);
            let link_copied = app.copied_link_at.is_some();
            if mri_button(
                ui,
                if link_copied {
                    ButtonVariant::EmeraldSoft
                } else {
                    ButtonVariant::Secondary
                },
                Some(if link_copied {
                    Icon::Check
                } else {
                    Icon::Link2
                }),
                if link_copied {
                    "Link copiado!"
                } else {
                    "Copiar link do convite"
                },
                None,
                32.0,
                true,
            )
            .clicked()
            {
                let base = app.settings.server_url.trim_end_matches('/');
                ui.ctx().copy_text(format!("{base}/sala/{}", room.code));
                app.copied_link_at = Some(Instant::now());
            }
        });
}

fn render_studio_card(app: &mut ChulivesApp, ui: &mut Ui) {
    egui::Frame::new()
        .fill(Palette::CARD_ELEVATED)
        .stroke(Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_30))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(text_semibold("MODO ESTÚDIO LOCAL", 10.0, Palette::PRIMARY));
            ui.add_space(3.0);
            ui.label(text_regular(
                "Teste captura WGC, encoder GPU e exclusões do Discord sem abrir sala.",
                11.5,
                Palette::MUTED_FG,
            ));
            ui.add_space(8.0);
            if mri_button(
                ui,
                ButtonVariant::Primary,
                Some(Icon::Plus),
                "Criar sala online agora",
                None,
                32.0,
                true,
            )
            .clicked()
            {
                if app.settings.nickname.trim().is_empty() {
                    app.settings.nickname = "Host".into();
                }
                app.start_create_room();
            }
        });
}

fn render_studio_sources_summary(app: &mut ChulivesApp, ui: &mut Ui, snap: &SessionSnapshot) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.label(text_bold("ROTEAMENTO DE ÁUDIO", 10.0, Palette::MUTED_FG));
            ui.add_space(6.0);
            ui.label(text_semibold(
                app.settings.audio.mode.label(),
                12.0,
                Palette::FG,
            ));
            if app.settings.audio.mode == AudioCaptureMode::SystemWithExclusions
                && !app.settings.audio.excluded_apps.is_empty()
            {
                ui.add_space(4.0);
                ui.label(text_regular(
                    format!("Excluídos: {}", app.settings.audio.excluded_apps.join(", ")),
                    11.5,
                    Palette::PRIMARY,
                ));
            }
            if snap.is_broadcasting {
                ui.add_space(8.0);
                ui.label(text_regular(
                    &snap.metrics.audio_mode_detail,
                    11.0,
                    Palette::EMERALD,
                ));
            }

            ui.add_space(12.0);
            ui.label(text_bold("VÍDEO CONFIGURADO", 10.0, Palette::MUTED_FG));
            ui.add_space(4.0);
            ui.label(text_regular(
                format!(
                    "{} · {} · {}",
                    app.settings.video.resolution.label(),
                    app.settings.video.quality.label(),
                    if app.settings.video.capture_cursor {
                        "com cursor"
                    } else {
                        "sem cursor"
                    }
                ),
                11.5,
                Palette::ZINC_300,
            ));
        });
}

fn render_participants_section(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    snap: &SessionSnapshot,
    room: &RoomState,
) {
    let self_part = snap
        .self_id
        .as_ref()
        .and_then(|sid| room.participants.iter().find(|p| &p.id == sid));
    let is_host = self_part.map(|p| p.host).unwrap_or(false);
    let is_mod = self_part.map(|p| p.can_moderate()).unwrap_or(false);
    let self_channel = self_part.and_then(|p| p.channel.as_deref());

    // Header: PARTICIPANTES [N]
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(text_bold("PARTICIPANTES", 10.0, Palette::MUTED_FG));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::new()
                        .fill(Palette::MUTED_BG)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(7, 1))
                        .show(ui, |ui| {
                            ui.label(text_bold(
                                room.participants.len().to_string(),
                                10.0,
                                Palette::MUTED_FG,
                            ));
                        });
                });
            });
        });

    let footer_h = if room.channels.is_some() && is_mod {
        42.0
    } else {
        0.0
    } + if is_mod && !snap.bans.is_empty() {
        36.0
    } else {
        0.0
    };
    let list_h = (ui.available_height() - footer_h).max(60.0);

    egui::ScrollArea::vertical()
        .id_salt("participants-scroll")
        .max_height(list_h)
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    if let Some(ref channels) = room.channels {
                        // Discord-style voice channel groups
                        let existing: std::collections::HashSet<&str> =
                            channels.iter().map(|c| c.id.as_str()).collect();
                        let main_members: Vec<&Participant> = room
                            .participants
                            .iter()
                            .filter(|p| {
                                p.channel
                                    .as_deref()
                                    .map(|c| !existing.contains(c))
                                    .unwrap_or(true)
                            })
                            .collect();
                        render_channel_group(
                            app,
                            ui,
                            snap,
                            "Sala principal",
                            Icon::Home,
                            self_channel.is_none(),
                            &main_members,
                            None,
                            is_host,
                            is_mod,
                        );
                        for ch in channels {
                            let members: Vec<&Participant> = room
                                .participants
                                .iter()
                                .filter(|p| p.channel.as_deref() == Some(ch.id.as_str()))
                                .collect();
                            render_channel_group(
                                app,
                                ui,
                                snap,
                                &ch.name,
                                Icon::Volume2,
                                self_channel == Some(ch.id.as_str()),
                                &members,
                                Some(ch.id.as_str()),
                                is_host,
                                is_mod,
                            );
                        }
                    } else {
                        for p in &room.participants {
                            render_participant_row(app, ui, snap, p, is_host, is_mod, false);
                        }
                    }
                });
        });

    // Banned list accordion (moderators only)
    if is_mod && !snap.bans.is_empty() {
        let sep = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
        ui.painter()
            .rect_filled(sep, CornerRadius::ZERO, Palette::BORDER);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                if mri_button(
                    ui,
                    ButtonVariant::Ghost,
                    Some(Icon::UserMinus),
                    &format!("Expulsos ({})", snap.bans.len()),
                    None,
                    26.0,
                    true,
                )
                .clicked()
                {
                    app.bans_expanded = !app.bans_expanded;
                }
                if app.bans_expanded {
                    for ban in &snap.bans {
                        ui.horizontal(|ui| {
                            ui.label(text_regular(&ban.nickname, 11.5, Palette::ZINC_300));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if mri_button(
                                        ui,
                                        ButtonVariant::Ghost,
                                        None,
                                        "Liberar",
                                        None,
                                        22.0,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        app.session.send(SessionCommand::UnbanPeer(ban.id.clone()));
                                    }
                                },
                            );
                        });
                    }
                }
            });
    }

    // "+ Criar sala" inline bar for permanent room moderators (matching RoomSidebar.tsx)
    if room.channels.is_some() && is_mod {
        let sep = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
        ui.painter()
            .rect_filled(sep, CornerRadius::ZERO, Palette::BORDER);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                if !app.creating_channel {
                    if mri_button(
                        ui,
                        ButtonVariant::Outline,
                        Some(Icon::Plus),
                        "Criar sub-sala",
                        None,
                        28.0,
                        true,
                    )
                    .clicked()
                    {
                        app.creating_channel = true;
                    }
                } else {
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 62.0).max(100.0);
                        let resp = mri_text_input(
                            ui,
                            &mut app.new_channel_draft,
                            "Nome da sub-sala",
                            w,
                            28.0,
                            Some(MAX_CHANNEL_NAME),
                            false,
                            false,
                            false,
                        );
                        let submit =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (submit
                            || icon_button(
                                ui,
                                Icon::Check,
                                28.0,
                                ButtonVariant::PrimarySoft,
                                "Criar",
                            )
                            .clicked())
                            && !app.new_channel_draft.trim().is_empty()
                        {
                            let name = app.new_channel_draft.trim().to_string();
                            app.new_channel_draft.clear();
                            app.creating_channel = false;
                            app.session.send(SessionCommand::CreateChannel(name));
                        }
                        if icon_button(ui, Icon::X, 28.0, ButtonVariant::Ghost, "Cancelar")
                            .clicked()
                        {
                            app.creating_channel = false;
                            app.new_channel_draft.clear();
                        }
                    });
                }
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_channel_group(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    snap: &SessionSnapshot,
    name: &str,
    icon: Icon,
    current: bool,
    members: &[&Participant],
    channel_id: Option<&str>,
    is_host: bool,
    is_mod: bool,
) {
    ui.horizontal(|ui| {
        let btn_w = if is_mod && channel_id.is_some() {
            (ui.available_width() - 28.0).max(120.0)
        } else {
            ui.available_width()
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(btn_w, 28.0), Sense::click());
        let resp = resp.on_hover_cursor(if current {
            egui::CursorIcon::Default
        } else {
            egui::CursorIcon::PointingHand
        });

        let bg = if current {
            Palette::PRIMARY_TINT_10
        } else if resp.hovered() {
            Palette::ROW_HOVER
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(RADIUS_SM), bg);
        }
        let fg = if current {
            Palette::PRIMARY
        } else if resp.hovered() {
            Palette::FG
        } else {
            Palette::MUTED_FG
        };
        paint_icon(
            ui.painter(),
            pos2(rect.left() + 14.0, rect.center().y),
            13.0,
            icon,
            fg,
        );
        ui.painter().text(
            pos2(rect.left() + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::new(12.0, family_semibold()),
            fg,
        );
        if !members.is_empty() {
            ui.painter().text(
                pos2(rect.right() - 8.0, rect.center().y),
                Align2::RIGHT_CENTER,
                members.len().to_string(),
                FontId::new(10.5, family_semibold()),
                Palette::MUTED_FG,
            );
        }
        if resp.clicked() && !current {
            app.session
                .send(SessionCommand::JoinChannel(channel_id.map(str::to_string)));
        }

        if let Some(cid) = channel_id {
            if is_mod
                && icon_button(
                    ui,
                    Icon::Trash2,
                    24.0,
                    ButtonVariant::Ghost,
                    "Apagar sub-sala",
                )
                .clicked()
            {
                app.session
                    .send(SessionCommand::DeleteChannel(cid.to_string()));
            }
        }
    });

    if !members.is_empty() {
        ui.indent(("chan-members", name), |ui| {
            for p in members {
                render_participant_row(app, ui, snap, p, is_host, is_mod, !current);
            }
        });
    }
    ui.add_space(4.0);
}

/// Single clean 34px Discord-style participant row matching `RoomSidebar.tsx`'s `ParticipantRow`.
fn render_participant_row(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    snap: &SessionSnapshot,
    p: &Participant,
    self_is_host: bool,
    self_moderates: bool,
    other_channel: bool,
) {
    let is_self = snap.self_id.as_deref() == Some(p.id.as_str());
    let speaking = is_self
        && app.settings.audio.mic_enabled
        && !app.settings.audio.mic_muted
        && snap.metrics.mic_peak > 0.06;
    let is_muted = if is_self {
        !app.settings.audio.mic_enabled || app.settings.audio.mic_muted
    } else {
        p.muted.unwrap_or(true)
    };
    let is_deafened = if is_self {
        app.settings.audio.deafened
    } else {
        p.deafened.unwrap_or(false)
    };
    let has_screen = p.is_sharing() || (is_self && snap.is_broadcasting);

    let row_rect = ui.available_rect_before_wrap();
    let row_rect = Rect::from_min_size(row_rect.min, vec2(row_rect.width(), 34.0));
    let hovered = ui.rect_contains_pointer(row_rect);

    if hovered {
        ui.painter()
            .rect_filled(row_rect, CornerRadius::same(RADIUS_SM), Palette::ROW_HOVER);
    }

    ui.allocate_ui_with_layout(
        vec2(row_rect.width(), 34.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.x = 6.0;

            draw_avatar(ui, &p.nickname, 24.0, speaking, None);

            // Nickname (truncate neatly to preserve badge + icons)
            let nick_color = if speaking {
                Palette::EMERALD
            } else if other_channel {
                Palette::MUTED_FG_DIM
            } else if hovered {
                Palette::FG
            } else {
                Palette::ZINC_300
            };
            let display_nick = truncate_chars(&p.nickname, 14);
            ui.label(text_semibold(display_nick, 12.5, nick_color));

            if p.host {
                let (r, resp) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                paint_icon(ui.painter(), r.center(), 12.0, Icon::Crown, Palette::AMBER);
                resp.on_hover_text("Host da sala");
            } else if p.admin.unwrap_or(false) {
                let (r, resp) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                paint_icon(ui.painter(), r.center(), 12.0, Icon::Shield, Palette::SKY);
                resp.on_hover_text("Moderador");
            }

            // Clickable red `AO VIVO` pill (matching RoomSidebar.tsx!)
            if has_screen {
                let watch_key = format!("{}:screen", p.id);
                let watching = snap.watched_keys.contains(&watch_key);
                let pill_bg = if watching {
                    Palette::PRIMARY
                } else {
                    Palette::DESTRUCTIVE_SOLID
                };
                let pill_fg = if watching {
                    Palette::PRIMARY_FG
                } else {
                    Color32::WHITE
                };
                let (rect, resp) = ui.allocate_exact_size(vec2(54.0, 18.0), Sense::click());
                let resp = if !is_self {
                    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if watching {
                            "Parar de assistir"
                        } else {
                            "Assistir transmissão"
                        })
                } else {
                    resp.on_hover_text("Você está transmitindo")
                };
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(4), pill_bg);
                paint_icon(
                    ui.painter(),
                    pos2(rect.left() + 9.0, rect.center().y),
                    9.5,
                    Icon::Radio,
                    pill_fg,
                );
                ui.painter().text(
                    pos2(rect.left() + 17.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "AO VIVO",
                    FontId::new(8.5, family_bold()),
                    pill_fg,
                );
                if !is_self && resp.clicked() {
                    app.session.send(SessionCommand::ToggleWatch {
                        peer_id: p.id.clone(),
                        kind: ShareKind::Screen,
                    });
                }
            }

            // Right-aligned mute / deafen + hover moderation actions
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 3.0;

                let can_kick = self_moderates
                    && !is_self
                    && !p.owner.unwrap_or(false)
                    && (self_is_host || !p.can_moderate());
                let can_mod = self_is_host && !is_self;

                if hovered
                    && can_kick
                    && icon_button(
                        ui,
                        Icon::UserMinus,
                        22.0,
                        ButtonVariant::Ghost,
                        "Expulsar e banir da sala",
                    )
                    .clicked()
                {
                    app.session.send(SessionCommand::KickPeer(p.id.clone()));
                }
                if hovered && can_mod {
                    let next_adm = !p.admin.unwrap_or(false);
                    if icon_button(
                        ui,
                        Icon::Shield,
                        22.0,
                        if next_adm {
                            ButtonVariant::Ghost
                        } else {
                            ButtonVariant::PrimarySoft
                        },
                        if next_adm {
                            "Promover a moderador"
                        } else {
                            "Remover moderação"
                        },
                    )
                    .clicked()
                    {
                        app.session.send(SessionCommand::SetAdmin {
                            id: p.id.clone(),
                            admin: next_adm,
                        });
                    }
                }

                if is_deafened {
                    let (r, resp) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    paint_icon(
                        ui.painter(),
                        r.center(),
                        13.0,
                        Icon::HeadphonesOff,
                        Palette::DESTRUCTIVE,
                    );
                    resp.on_hover_text("Áudio silenciado");
                }
                if is_muted {
                    let (r, resp) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                    paint_icon(
                        ui.painter(),
                        r.center(),
                        13.0,
                        Icon::MicOff,
                        if hovered {
                            Palette::DESTRUCTIVE
                        } else {
                            Palette::ZINC_400
                        },
                    );
                    resp.on_hover_text("Microfone desativado");
                }
            });
        },
    );
}

/// Bottom-left Discord Voice & Stream panel matching `screen-share/web/src/components/DiscordVoicePanel.tsx`.
fn render_discord_voice_panel(app: &mut ChulivesApp, ui: &mut Ui, snap: &SessionSnapshot) {
    let sep = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
    ui.painter()
        .rect_filled(sep, CornerRadius::ZERO, Palette::BORDER);

    egui::Frame::new()
        .fill(Palette::CARD)
        .inner_margin(egui::Margin::ZERO)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_width(ui.available_width());

            // 1. Status strip (`Voz conectada` / `Transmitindo` + PhoneOff disconnect)
            egui::Frame::new()
                .fill(Palette::VOICE_STRIP)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (icon_col, icon_bg, title_txt) = if snap.is_broadcasting {
                            (
                                Palette::PRIMARY,
                                Palette::PRIMARY_TINT_15,
                                "Transmitindo ao vivo",
                            )
                        } else if snap.room.is_some() {
                            (Palette::EMERALD, Palette::EMERALD_SOFT, "Voz conectada")
                        } else {
                            (Palette::PRIMARY, Palette::PRIMARY_TINT_15, "Estúdio local")
                        };

                        let (ir, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        ui.painter()
                            .rect_filled(ir, CornerRadius::same(RADIUS_MD), icon_bg);
                        paint_icon(ui.painter(), ir.center(), 14.0, Icon::Wifi, icon_col);

                        let sub_txt = if snap.is_broadcasting {
                            format!(
                                "{}×{} · {:.0}fps · {}",
                                snap.metrics.video_width,
                                snap.metrics.video_height,
                                snap.metrics.encoded_fps,
                                snap.metrics.formatted_bitrate()
                            )
                        } else if let Some(ref room) = snap.room {
                            format!("Sala / {}", room.code)
                        } else {
                            "Captura e áudio prontos".into()
                        };

                        ui.vertical(|ui| {
                            ui.spacing_mut().interact_size.y = 13.0;
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(text_bold(title_txt, 11.5, icon_col));
                            ui.label(text_mono(
                                truncate_chars(&sub_txt, 24),
                                10.0,
                                Palette::MUTED_FG,
                            ));
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                Icon::PhoneOff,
                                28.0,
                                ButtonVariant::Ghost,
                                if snap.room.is_some() {
                                    "Desconectar da sala"
                                } else {
                                    "Sair do estúdio"
                                },
                            )
                            .clicked()
                            {
                                app.session.send(SessionCommand::LeaveRoom);
                                app.studio_mode = false;
                                app.active_modal = ActiveModal::None;
                            }
                        });
                    });
                });

            let sep1 = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
            ui.painter()
                .rect_filled(sep1, CornerRadius::ZERO, Palette::BORDER_SUBTLE);

            // 2. 2-Column Quick Action Grid (`Áudio / App` + `Compartilhar / Transmitindo`)
            egui::Frame::new()
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    let half = ((ui.available_width() - 6.0) * 0.5).max(80.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let audio_label = match app.settings.audio.mode {
                            AudioCaptureMode::SingleApp => "Só 1 App".to_string(),
                            AudioCaptureMode::SystemWithExclusions => {
                                let n = app.settings.audio.excluded_apps.len();
                                if n > 0 {
                                    format!("Áudio (-{n})")
                                } else {
                                    "Áudio Sys".into()
                                }
                            }
                            AudioCaptureMode::Off => "Sem Áudio".into(),
                        };
                        ui.allocate_ui(vec2(half, 32.0), |ui| {
                            if mri_button(
                                ui,
                                if app.active_modal == ActiveModal::AudioMixer {
                                    ButtonVariant::PrimarySoft
                                } else {
                                    ButtonVariant::Outline
                                },
                                Some(Icon::Sliders),
                                &audio_label,
                                None,
                                32.0,
                                true,
                            )
                            .on_hover_text("Mixer de Áudio · Modo A (1 app) / Modo B (exclusões)")
                            .clicked()
                            {
                                app.refresh_audio_devices();
                                app.active_modal = ActiveModal::AudioMixer;
                            }
                        });

                        ui.allocate_ui(vec2(half, 32.0), |ui| {
                            if snap.is_broadcasting {
                                if mri_button(
                                    ui,
                                    ButtonVariant::PrimarySoft,
                                    Some(Icon::MonitorX),
                                    "Transmitindo",
                                    None,
                                    32.0,
                                    true,
                                )
                                .on_hover_text("Parar transmissão")
                                .clicked()
                                {
                                    app.session.send(SessionCommand::StopBroadcast);
                                }
                            } else if mri_button(
                                ui,
                                ButtonVariant::Outline,
                                Some(Icon::MonitorPlay),
                                "Compartilhar",
                                None,
                                32.0,
                                true,
                            )
                            .on_hover_text("Escolher monitor ou janela (WGC / D3D11)")
                            .clicked()
                            {
                                app.refresh_capture_sources();
                                app.refresh_audio_devices();
                                app.active_modal = ActiveModal::SourcePicker {
                                    switching_live: false,
                                };
                            }
                        });
                    });
                });

            // 2b. Live Screen Audio Toggle Strip (matching DiscordVoicePanel.tsx)
            if snap.is_broadcasting {
                let sep2 = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
                ui.painter()
                    .rect_filled(sep2, CornerRadius::ZERO, Palette::BORDER_SUBTLE);

                let muted = app.settings.audio.desktop_muted;
                let bg = if muted {
                    Palette::DESTRUCTIVE_SOFT
                } else {
                    Palette::VOICE_STRIP
                };
                let fg = if muted {
                    Palette::DESTRUCTIVE
                } else {
                    Palette::ZINC_300
                };
                let resp = egui::Frame::new()
                    .fill(bg)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_icon(
                                ui,
                                13.0,
                                if muted { Icon::VolumeX } else { Icon::Volume2 },
                                fg,
                            );
                            ui.label(text_semibold(
                                if muted {
                                    "Som da live cortado"
                                } else {
                                    "Mandando som da live"
                                },
                                11.0,
                                fg,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    draw_vu_meter(ui, snap.metrics.desktop_peak, muted, 54.0, 8.0);
                                },
                            );
                        });
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Clique para cortar/reativar o áudio da transmissão");
                if resp.clicked() {
                    app.settings.audio.desktop_muted = !app.settings.audio.desktop_muted;
                    app.push_audio_settings();
                }
            }

            let sep3 = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
            ui.painter()
                .rect_filled(sep3, CornerRadius::ZERO, Palette::BORDER_SUBTLE);

            // 3. User Profile Bar + Mic / Deafen / Settings icons (Discord bottom-left bar!)
            egui::Frame::new()
                .fill(Palette::VOICE_STRIP)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let nick = if app.settings.nickname.trim().is_empty() {
                            "Você"
                        } else {
                            app.settings.nickname.trim()
                        };
                        let mic_active =
                            app.settings.audio.mic_enabled && !app.settings.audio.mic_muted;
                        let speaking = mic_active && snap.metrics.mic_peak > 0.06;

                        if app.editing_nickname {
                            let w = (ui.available_width() - 126.0).max(80.0);
                            let resp = mri_text_input(
                                ui,
                                &mut app.draft_nickname,
                                "Seu nome",
                                w,
                                28.0,
                                Some(MAX_NICKNAME),
                                false,
                                false,
                                false,
                            );
                            let enter =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if enter
                                || icon_button(
                                    ui,
                                    Icon::Check,
                                    26.0,
                                    ButtonVariant::PrimarySoft,
                                    "Salvar nome",
                                )
                                .clicked()
                            {
                                let clean = app.draft_nickname.trim().to_string();
                                if !clean.is_empty() && clean != app.settings.nickname {
                                    app.settings.nickname = clean.clone();
                                    app.save_settings();
                                    if snap.room.is_some() {
                                        app.session.send(SessionCommand::Rename(clean));
                                    }
                                }
                                app.editing_nickname = false;
                            }
                        } else {
                            let dot_color = if speaking {
                                Palette::PRIMARY
                            } else {
                                Palette::EMERALD_RING
                            };
                            draw_avatar(ui, nick, 30.0, speaking, Some((dot_color, Palette::CARD)));

                            let status_txt = if speaking {
                                "Falando..."
                            } else if snap.is_broadcasting {
                                "Ao vivo"
                            } else if mic_active {
                                "Mic ativo"
                            } else if app.settings.audio.mic_enabled {
                                "Mutado"
                            } else {
                                "Conectado"
                            };

                            let profile_resp = ui
                                .vertical(|ui| {
                                    ui.spacing_mut().interact_size.y = 13.0;
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(text_bold(
                                            truncate_chars(nick, 11),
                                            12.0,
                                            Palette::FG,
                                        ));
                                        draw_icon(ui, 10.0, Icon::Pencil, Palette::MUTED_FG_DIM);
                                    });
                                    ui.label(text_regular(status_txt, 10.0, Palette::MUTED_FG));
                                })
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Clique para alterar seu nome");
                            if profile_resp.clicked() {
                                app.draft_nickname = app.settings.nickname.clone();
                                app.editing_nickname = true;
                            }
                        }

                        // 3 crisp Discord corner buttons: Mic, Deafen, Settings
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;

                            if icon_button(
                                ui,
                                Icon::Settings,
                                28.0,
                                ButtonVariant::Ghost,
                                "Configurações de vídeo, áudio e atualizações",
                            )
                            .clicked()
                            {
                                app.active_modal = ActiveModal::Settings;
                            }

                            let deaf = app.settings.audio.deafened;
                            if icon_button(
                                ui,
                                if deaf {
                                    Icon::HeadphonesOff
                                } else {
                                    Icon::Headphones
                                },
                                28.0,
                                if deaf {
                                    ButtonVariant::DestructiveSoft
                                } else {
                                    ButtonVariant::Ghost
                                },
                                if deaf {
                                    "Voltar a ouvir a sala"
                                } else {
                                    "Silenciar a sala (Deafen)"
                                },
                            )
                            .clicked()
                            {
                                app.settings.audio.deafened = !app.settings.audio.deafened;
                                app.push_audio_settings();
                            }

                            let mic_on =
                                app.settings.audio.mic_enabled && !app.settings.audio.mic_muted;
                            let mic_muted =
                                app.settings.audio.mic_enabled && app.settings.audio.mic_muted;
                            if icon_button(
                                ui,
                                if mic_on { Icon::Mic } else { Icon::MicOff },
                                28.0,
                                if mic_muted {
                                    ButtonVariant::DestructiveSoft
                                } else if mic_on {
                                    ButtonVariant::PrimarySoft
                                } else {
                                    ButtonVariant::Ghost
                                },
                                if !app.settings.audio.mic_enabled {
                                    "Ativar microfone na live"
                                } else if mic_muted {
                                    "Desmutar microfone"
                                } else {
                                    "Mutar microfone"
                                },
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
                        });
                    });
                });
        });
}

// ============================================================================
// 3. RIGHT COLLAPSIBLE CHAT PANEL (ChatPanel.tsx)
// ============================================================================

fn render_right_chat_panel(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    let channel_name = snap.room.as_ref().and_then(|r| {
        let self_ch = snap
            .self_id
            .as_ref()
            .and_then(|sid| r.participants.iter().find(|p| &p.id == sid))
            .and_then(|p| p.channel.as_deref());
        self_ch.and_then(|cid| {
            r.channels
                .as_ref()?
                .iter()
                .find(|c| c.id == cid)
                .map(|c| c.name.as_str())
        })
    });

    egui::SidePanel::right("room-chat-panel")
        .resizable(true)
        .default_width(288.0)
        .min_width(240.0)
        .max_width(480.0)
        .frame(
            egui::Frame::new()
                .fill(Palette::SIDEBAR)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .inner_margin(egui::Margin::ZERO),
        )
        .show(ctx, |ui| {
            // Header (`BATE-PAPO` + PanelRightClose button)
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_icon(ui, 13.5, Icon::MessageSquare, Palette::MUTED_FG);
                        ui.label(text_bold("BATE-PAPO", 10.5, Palette::MUTED_FG));
                        if let Some(ch) = channel_name {
                            ui.label(text_semibold(format!("· {ch}"), 11.0, Palette::PRIMARY));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                Icon::PanelRightClose,
                                26.0,
                                ButtonVariant::Ghost,
                                "Encolher bate-papo",
                            )
                            .clicked()
                            {
                                app.settings.chat_open = false;
                                app.chat_seen_count = snap.messages.len();
                                app.save_settings();
                            }
                        });
                    });
                });

            let sep_top = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
            ui.painter()
                .rect_filled(sep_top, CornerRadius::ZERO, Palette::BORDER);

            // Messages list with Discord/ChatPanel.tsx grouping
            let composer_h = 52.0;
            let list_h = (ui.available_height() - composer_h).max(100.0);

            egui::ScrollArea::vertical()
                .id_salt("chat-messages-scroll")
                .max_height(list_h)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.set_min_height(list_h);
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            if snap.messages.is_empty() {
                                ui.add_space(28.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(text_regular(
                                        "Nada por aqui ainda.",
                                        12.0,
                                        Palette::MUTED_FG,
                                    ));
                                    ui.label(text_regular(
                                        "O que for escrito some quando a sala acabar.",
                                        11.0,
                                        Palette::MUTED_FG_DIM,
                                    ));
                                });
                            } else {
                                for (idx, msg) in snap.messages.iter().enumerate() {
                                    let grouped = idx > 0
                                        && snap.messages[idx - 1].from == msg.from
                                        && msg.at.saturating_sub(snap.messages[idx - 1].at)
                                            < 5 * 60_000;
                                    let is_self =
                                        snap.self_id.as_deref() == Some(msg.from.as_str());

                                    if !grouped {
                                        if idx > 0 {
                                            ui.add_space(10.0);
                                        }
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            draw_avatar(ui, &msg.nickname, 18.0, false, None);
                                            ui.label(text_semibold(
                                                &msg.nickname,
                                                11.5,
                                                if is_self {
                                                    Palette::PRIMARY
                                                } else {
                                                    Palette::FG
                                                },
                                            ));
                                            ui.label(text_regular(
                                                format_chat_time(msg.at),
                                                9.5,
                                                Palette::MUTED_FG_DIM,
                                            ));
                                        });
                                    }

                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        ui.add(
                                            egui::Label::new(text_regular(
                                                &msg.text,
                                                12.5,
                                                Palette::FG_90,
                                            ))
                                            .wrap(),
                                        );
                                    });
                                }
                            }
                        });
                });

            let sep_bot = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
            ui.painter()
                .rect_filled(sep_bot, CornerRadius::ZERO, Palette::BORDER);

            // Bottom composer (`Escreva algo...` + square `#FF5100` Send button)
            egui::Frame::new()
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let input_w = (ui.available_width() - 40.0).max(120.0);
                        let resp = mri_text_input(
                            ui,
                            &mut app.chat_draft,
                            "Escreva algo...",
                            input_w,
                            34.0,
                            Some(MAX_CHAT_LENGTH),
                            false,
                            false,
                            false,
                        );
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let can_send = !app.chat_draft.trim().is_empty();
                        ui.add_enabled_ui(can_send, |ui| {
                            if (enter
                                || icon_button(
                                    ui,
                                    Icon::Send,
                                    34.0,
                                    ButtonVariant::Primary,
                                    "Enviar mensagem",
                                )
                                .clicked())
                                && can_send
                            {
                                let txt = app.chat_draft.trim().to_string();
                                app.chat_draft.clear();
                                app.session.send(SessionCommand::SendChat(txt));
                            }
                        });
                    });
                });
        });
}

// ============================================================================
// 4. CENTER STAGE + AVAILABLE CARDS + STREAM TILES + FLOATING PILL DOCK
// ============================================================================

struct StageTileEntry {
    id: String,
    nickname: String,
    subtitle: String,
    tex_id: egui::TextureId,
    size: [usize; 2],
    is_self: bool,
    is_host: bool,
    peer_id: Option<String>,
}

fn count_visible_tiles(app: &ChulivesApp) -> usize {
    let local = usize::from(app.local_preview_tex.is_some() && !app.hide_local_preview);
    local + app.remote_textures.len()
}

fn render_center_stage(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    let stage_rect_out = egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(Palette::BG)
                .inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 12,
                    bottom: 84, // Reserve clean room for the floating pill ControlDock
                }),
        )
        .show(ctx, |ui| {
            let full_stage_rect = ui.max_rect();

            // Inline banners (error / notice / minimized window / audio warning)
            render_stage_banners(app, ui, snap);

            // Live telemetry strip at top when broadcasting
            if snap.is_broadcasting {
                render_live_telemetry_pill(app, ui, snap);
                ui.add_space(8.0);
            }

            // Collect visible tiles
            let mut tiles: Vec<StageTileEntry> = Vec::new();
            if let Some(ref tex) = app.local_preview_tex {
                if !app.hide_local_preview {
                    let nick = if app.settings.nickname.trim().is_empty() {
                        "Você".to_string()
                    } else {
                        app.settings.nickname.clone()
                    };
                    let src = snap
                        .active_source_label
                        .clone()
                        .unwrap_or_else(|| "Tela".into());
                    tiles.push(StageTileEntry {
                        id: "local".into(),
                        nickname: nick,
                        subtitle: src,
                        tex_id: tex.id(),
                        size: tex.size(),
                        is_self: true,
                        is_host: snap
                            .room
                            .as_ref()
                            .and_then(|r| {
                                snap.self_id
                                    .as_deref()
                                    .and_then(|sid| r.participants.iter().find(|p| p.id == sid))
                            })
                            .map(|p| p.host)
                            .unwrap_or(false),
                        peer_id: None,
                    });
                }
            }

            for (key, (tex, _)) in &app.remote_textures {
                let peer_id = key.split("::").next().unwrap_or(key).to_string();
                let participant = snap
                    .room
                    .as_ref()
                    .and_then(|r| r.participants.iter().find(|p| p.id == peer_id));
                let nick = participant
                    .map(|p| p.nickname.clone())
                    .unwrap_or_else(|| "Participante".into());
                let is_host = participant.map(|p| p.host).unwrap_or(false);
                tiles.push(StageTileEntry {
                    id: key.clone(),
                    nickname: nick,
                    subtitle: "Transmissão".into(),
                    tex_id: tex.id(),
                    size: tex.size(),
                    is_self: false,
                    is_host,
                    peer_id: Some(peer_id),
                });
            }

            // Unwatched available streams (remote sharers in same channel + hidden local preview)
            let available_peers: Vec<&Participant> = snap
                .room
                .as_ref()
                .map(|room| {
                    let self_ch = snap
                        .self_id
                        .as_deref()
                        .and_then(|sid| room.participants.iter().find(|p| p.id == sid))
                        .and_then(|p| p.channel.as_deref());
                    room.participants
                        .iter()
                        .filter(|p| {
                            snap.self_id.as_deref() != Some(p.id.as_str())
                                && same_channel(p.channel.as_deref(), self_ch)
                                && p.is_sharing()
                                && !snap.watched_keys.contains(&format!("{}:screen", p.id))
                        })
                        .collect()
                })
                .unwrap_or_default();

            let has_hidden_self = app.local_preview_tex.is_some() && app.hide_local_preview;

            // Available strip above stage when something is already visible
            if !tiles.is_empty() && (!available_peers.is_empty() || has_hidden_self) {
                render_available_strip(app, ui, &available_peers, has_hidden_self);
                ui.add_space(8.0);
            }

            if tiles.is_empty() {
                if !available_peers.is_empty() || has_hidden_self {
                    render_available_cards(app, ui, &available_peers, has_hidden_self);
                } else {
                    render_empty_stage(app, ui, snap);
                }
            } else {
                render_stage_grid(app, ui, snap, &tiles);
            }

            full_stage_rect
        })
        .inner;

    // Floating Pill ControlDock anchored at bottom-center of the Central Stage (`ControlDock.tsx`)
    render_floating_control_dock(app, ctx, snap, stage_rect_out);

    // Floating right-edge expand button when ChatPanel is collapsed (exact match to RoomPage.tsx)
    if snap.room.is_some() && !app.settings.chat_open {
        let unread = snap.messages.len().saturating_sub(app.chat_seen_count);
        egui::Area::new(egui::Id::new("collapsed-chat-tab"))
            .order(egui::Order::Middle)
            .pivot(Align2::RIGHT_CENTER)
            .fixed_pos(pos2(stage_rect_out.right(), stage_rect_out.center().y))
            .show(ctx, |ui| {
                if icon_button(
                    ui,
                    Icon::PanelRightOpen,
                    34.0,
                    if unread > 0 {
                        ButtonVariant::PrimarySoft
                    } else {
                        ButtonVariant::Outline
                    },
                    if unread > 0 {
                        "Abrir bate-papo (mensagens não lidas)"
                    } else {
                        "Abrir bate-papo"
                    },
                )
                .clicked()
                {
                    app.settings.chat_open = true;
                    app.chat_seen_count = snap.messages.len();
                    app.save_settings();
                }
            });
    }
}

fn render_stage_banners(app: &mut ChulivesApp, ui: &mut Ui, snap: &SessionSnapshot) {
    if let Some(err) = app.banner_error.clone() {
        egui::Frame::new()
            .fill(Palette::DESTRUCTIVE_SOFT)
            .stroke(Stroke::new(1.0_f32, Palette::DESTRUCTIVE_BORDER))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(text_semibold(&err, 12.0, Palette::DESTRUCTIVE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, Icon::X, 22.0, ButtonVariant::Ghost, "Fechar").clicked()
                        {
                            app.banner_error = None;
                        }
                    });
                });
            });
        ui.add_space(8.0);
    }

    if let Some((ref notice, _)) = app.banner_notice {
        egui::Frame::new()
            .fill(Palette::PRIMARY_TINT_10)
            .stroke(Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_30))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.label(text_regular(notice, 12.0, Palette::FG));
            });
        ui.add_space(8.0);
    }

    if snap.source_minimized {
        egui::Frame::new()
            .fill(Palette::AMBER_SOFT)
            .stroke(Stroke::new(1.0_f32, Palette::AMBER_BORDER))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.label(text_semibold(
                    "Janela capturada minimizada: o WGC pausa novos quadros até você restaurá-la.",
                    12.0,
                    Palette::AMBER,
                ));
            });
        ui.add_space(8.0);
    }

    if let Some(ref awarn) = snap.audio_warning {
        egui::Frame::new()
            .fill(Palette::CARD_ELEVATED)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER_STRONG))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(text_regular(awarn, 11.5, Palette::AMBER));
            });
        ui.add_space(8.0);
    }
}

fn render_live_telemetry_pill(app: &ChulivesApp, ui: &mut Ui, snap: &SessionSnapshot) {
    let m = &snap.metrics;
    ui.horizontal(|ui| {
        egui::Frame::new()
            .fill(Palette::CARD)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    badge_pill(
                        ui,
                        Some(Icon::Radio),
                        None,
                        &format!("AO VIVO · {}", m.formatted_duration()),
                        Color32::WHITE,
                        Palette::DESTRUCTIVE_SOLID,
                        Palette::DESTRUCTIVE_SOLID,
                    );

                    ui.label(text_mono(
                        format!(
                            "{}×{} · {:.0}fps",
                            m.video_width, m.video_height, m.encoded_fps
                        ),
                        11.5,
                        Palette::FG,
                    ));
                    ui.label(text_mono(m.formatted_bitrate(), 11.5, Palette::PRIMARY));
                    ui.label(text_regular(
                        format!("{} ({:.1}ms)", m.encoder_name, m.encode_latency_ms),
                        11.5,
                        Palette::MUTED_FG,
                    ));
                    if m.total_dropped_frames() > 0 {
                        ui.label(text_mono(
                            format!("Perdidos: {}", m.total_dropped_frames()),
                            11.0,
                            if m.total_dropped_frames() > 20 {
                                Palette::AMBER
                            } else {
                                Palette::MUTED_FG
                            },
                        ));
                    }

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(text_semibold("SYS", 9.5, Palette::MUTED_FG));
                        draw_vu_meter(
                            ui,
                            m.desktop_peak,
                            app.settings.audio.desktop_muted,
                            56.0,
                            7.0,
                        );
                        ui.label(text_semibold("MIC", 9.5, Palette::MUTED_FG));
                        draw_vu_meter(
                            ui,
                            m.mic_peak,
                            app.settings.audio.mic_muted || !app.settings.audio.mic_enabled,
                            56.0,
                            7.0,
                        );
                    });
                });
            });
    });
}

/// Exact desktop counterpart of `screen-share/web/src/components/EmptyStage.tsx`.
fn render_empty_stage(app: &mut ChulivesApp, ui: &mut Ui, snap: &SessionSnapshot) {
    let avail = ui.available_size();
    let top_pad = ((avail.y - 240.0) * 0.46).max(20.0);

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);

        // `h-20 w-20 rounded-2xl border border-border/70 bg-card/70`
        let (box_rect, _) = ui.allocate_exact_size(vec2(80.0, 80.0), Sense::hover());
        ui.painter().rect_filled(
            box_rect,
            CornerRadius::same(RADIUS_XL),
            Palette::CARD_ELEVATED,
        );
        ui.painter().rect_stroke(
            box_rect,
            CornerRadius::same(RADIUS_XL),
            Stroke::new(1.0_f32, Palette::BORDER),
            StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            box_rect.center(),
            34.0,
            Icon::Monitor,
            Palette::MUTED_FG,
        );

        ui.add_space(16.0);
        ui.label(text_bold(
            "Ninguém está compartilhando ainda",
            19.0,
            Palette::FG,
        ));
        ui.add_space(6.0);
        ui.label(text_regular(
            "Chame alguém com o link da sala, ou comece você — selecionando um monitor ou janela.",
            13.5,
            Palette::MUTED_FG,
        ));

        ui.add_space(20.0);

        // Centered action row matching EmptyStage.tsx
        let row_w: f32 = if snap.room.is_some() { 446.0 } else { 324.0 };
        let side_pad = ((avail.x - row_w) * 0.5).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side_pad);
            ui.spacing_mut().item_spacing.x = 10.0;
            if mri_button(
                ui,
                ButtonVariant::Primary,
                Some(Icon::MonitorPlay),
                "Compartilhar tela",
                None,
                40.0,
                false,
            )
            .clicked()
            {
                app.refresh_capture_sources();
                app.refresh_audio_devices();
                app.active_modal = ActiveModal::SourcePicker {
                    switching_live: false,
                };
            }

            if mri_button(
                ui,
                ButtonVariant::Secondary,
                Some(Icon::Sliders),
                "Áudio & Exclusões",
                None,
                40.0,
                false,
            )
            .clicked()
            {
                app.refresh_audio_devices();
                app.active_modal = ActiveModal::AudioMixer;
            }

            if let Some(ref room) = snap.room {
                let copied = app.copied_link_at.is_some();
                if mri_button(
                    ui,
                    if copied {
                        ButtonVariant::EmeraldSoft
                    } else {
                        ButtonVariant::Outline
                    },
                    Some(if copied { Icon::Check } else { Icon::Copy }),
                    if copied { "Copiado" } else { "Copiar link" },
                    None,
                    40.0,
                    false,
                )
                .clicked()
                {
                    let base = app.settings.server_url.trim_end_matches('/');
                    ui.ctx().copy_text(format!("{base}/sala/{}", room.code));
                    app.copied_link_at = Some(Instant::now());
                }
            }
        });
    });
}

/// Exact desktop counterpart of `AvailableCards` from `AvailableStreams.tsx`.
fn render_available_cards(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    peers: &[&Participant],
    has_hidden_self: bool,
) {
    let avail = ui.available_size();
    ui.allocate_ui_with_layout(
        avail,
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
        |ui| {
            ui.vertical_centered(|ui| {
                let card_w = (avail.x - 48.0).clamp(320.0, 620.0);
                let card_h = (card_w * 9.0 / 16.0).min(avail.y - 80.0).max(200.0);

                if has_hidden_self {
                    render_single_available_card(
                        ui,
                        card_w,
                        card_h,
                        if app.settings.nickname.trim().is_empty() {
                            "Você"
                        } else {
                            app.settings.nickname.trim()
                        },
                        "Sua tela, prévia oculta",
                        "Mostrar prévia",
                        || {
                            app.hide_local_preview = false;
                        },
                    );
                    ui.add_space(12.0);
                }

                for p in peers {
                    let pid = p.id.clone();
                    render_single_available_card(
                        ui,
                        card_w,
                        card_h,
                        &p.nickname,
                        "Transmitindo a tela",
                        "Assistir transmissão",
                        || {
                            app.session.send(SessionCommand::ToggleWatch {
                                peer_id: pid.clone(),
                                kind: ShareKind::Screen,
                            });
                        },
                    );
                    ui.add_space(12.0);
                }

                ui.label(text_regular(
                    "O vídeo só é decodificado quando você clica em assistir.",
                    12.0,
                    Palette::MUTED_FG,
                ));
            });
        },
    );
}

fn render_single_available_card(
    ui: &mut Ui,
    w: f32,
    h: f32,
    nickname: &str,
    subtitle: &str,
    cta: &str,
    mut on_click: impl FnMut(),
) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(RADIUS_LG), Palette::CARD);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_LG),
        Stroke::new(
            1.0_f32,
            if resp.hovered() {
                Palette::PRIMARY_BORDER_50
            } else {
                Palette::BORDER
            },
        ),
        StrokeKind::Inside,
    );

    // Subtle Avatar centered behind CTA
    paint_avatar(
        painter,
        pos2(rect.center().x, rect.center().y - 14.0),
        72.0,
        nickname,
        false,
        None,
    );
    painter.rect_filled(
        rect,
        CornerRadius::same(RADIUS_LG),
        Color32::from_black_alpha(if resp.hovered() { 95 } else { 125 }),
    );

    // Top-left AO VIVO badge
    let badge_r = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.top() + 12.0),
        vec2(74.0, 22.0),
    );
    painter.rect_filled(badge_r, CornerRadius::same(5), Palette::DESTRUCTIVE_SOLID);
    paint_icon(
        painter,
        pos2(badge_r.left() + 12.0, badge_r.center().y),
        11.0,
        Icon::MonitorPlay,
        Color32::WHITE,
    );
    painter.text(
        pos2(badge_r.left() + 22.0, badge_r.center().y),
        Align2::LEFT_CENTER,
        "AO VIVO",
        FontId::new(10.0, family_bold()),
        Color32::WHITE,
    );

    // Centered `#FF5100` Play CTA pill
    let cta_rect = Rect::from_center_size(rect.center(), vec2(196.0, 42.0));
    painter.rect_filled(
        cta_rect,
        CornerRadius::same(RADIUS_MD),
        if resp.hovered() {
            Palette::PRIMARY_HOVER
        } else {
            Palette::PRIMARY
        },
    );
    paint_icon(
        painter,
        pos2(cta_rect.left() + 24.0, cta_rect.center().y),
        13.0,
        Icon::Play,
        Palette::PRIMARY_FG,
    );
    painter.text(
        pos2(cta_rect.center().x + 8.0, cta_rect.center().y),
        Align2::CENTER_CENTER,
        cta,
        FontId::new(13.0, family_bold()),
        Palette::PRIMARY_FG,
    );

    // Bottom overlay with avatar + nickname + subtitle
    let footer_r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 52.0), rect.max);
    painter.rect_filled(
        footer_r,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: RADIUS_LG,
            se: RADIUS_LG,
        },
        Color32::from_black_alpha(190),
    );
    paint_avatar(
        painter,
        pos2(rect.left() + 26.0, footer_r.center().y),
        28.0,
        nickname,
        false,
        None,
    );
    painter.text(
        pos2(rect.left() + 48.0, footer_r.center().y - 7.0),
        Align2::LEFT_CENTER,
        nickname,
        FontId::new(13.0, family_semibold()),
        Color32::WHITE,
    );
    painter.text(
        pos2(rect.left() + 48.0, footer_r.center().y + 9.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::new(11.0, egui::FontFamily::Proportional),
        Color32::from_white_alpha(185),
    );

    if resp.clicked() {
        on_click();
    }
}

/// Compact top strip of unwatched streams (`AvailableStrip` from `AvailableStreams.tsx`).
fn render_available_strip(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    peers: &[&Participant],
    has_hidden_self: bool,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if has_hidden_self
            && mri_button(
                ui,
                ButtonVariant::PrimarySoft,
                Some(Icon::Play),
                "Mostrar minha prévia",
                None,
                30.0,
                false,
            )
            .clicked()
        {
            app.hide_local_preview = false;
        }
        for p in peers {
            if mri_button(
                ui,
                ButtonVariant::Secondary,
                Some(Icon::Play),
                &format!("Assistir {}", p.nickname),
                None,
                30.0,
                false,
            )
            .clicked()
            {
                app.session.send(SessionCommand::ToggleWatch {
                    peer_id: p.id.clone(),
                    kind: ShareKind::Screen,
                });
            }
        }
    });
}

fn render_stage_grid(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    snap: &SessionSnapshot,
    tiles: &[StageTileEntry],
) {
    let avail = ui.available_size();
    let active_tiles: Vec<&StageTileEntry> = if app.stage_mode == StageViewMode::Spotlight {
        let chosen = app
            .focused_tile_id
            .as_deref()
            .and_then(|fid| tiles.iter().find(|t| t.id == fid))
            .or_else(|| tiles.first());
        chosen.into_iter().collect()
    } else {
        tiles.iter().collect()
    };

    let count = active_tiles.len().max(1);
    let cols = if count == 1 {
        1
    } else if count <= 4 {
        2
    } else {
        3
    };
    let rows = count.div_ceil(cols).max(1);
    let gap = 12.0;
    let tile_w = ((avail.x - (cols as f32 - 1.0) * gap) / cols as f32).max(240.0);
    let tile_h = ((avail.y - (rows as f32 - 1.0) * gap) / rows as f32).max(180.0);

    egui::Grid::new("stage-video-grid")
        .num_columns(cols)
        .spacing(vec2(gap, gap))
        .show(ui, |ui| {
            for (idx, tile) in active_tiles.iter().enumerate() {
                render_stream_tile(app, ui, snap, tile, tile_w, tile_h, tiles.len() > 1);
                if (idx + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
}

/// Exact desktop counterpart of `StreamTile.tsx`: pure black rounded-xl card,
/// aspect-preserved video, translucent bottom scrim with Avatar + quality badge,
/// and hover top-right action buttons.
fn render_stream_tile(
    app: &mut ChulivesApp,
    ui: &mut Ui,
    snap: &SessionSnapshot,
    tile: &StageTileEntry,
    w: f32,
    h: f32,
    can_spotlight: bool,
) {
    let focused = app.stage_mode == StageViewMode::Spotlight;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter();

    // Pure black video surface (`rounded-xl border border-border/70 bg-black`)
    painter.rect_filled(rect, CornerRadius::same(RADIUS_LG), Color32::BLACK);

    // Aspect-preserving video centered inside tile
    let tw = tile.size[0].max(1) as f32;
    let th = tile.size[1].max(1) as f32;
    let aspect = tw / th;
    let inner = rect.shrink(1.0);
    let (draw_w, draw_h) = if inner.width() / inner.height() > aspect {
        (inner.height() * aspect, inner.height())
    } else {
        (inner.width(), inner.width() / aspect)
    };
    let vid_rect = Rect::from_center_size(inner.center(), vec2(draw_w, draw_h));
    painter.image(
        tile.tex_id,
        vid_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );

    // Bottom translucent scrim overlay (`from-black/85`)
    let bar_h = 36.0;
    let bar_rect = Rect::from_min_max(
        pos2(rect.left() + 1.0, rect.bottom() - bar_h),
        pos2(rect.right() - 1.0, rect.bottom() - 1.0),
    );
    painter.rect_filled(
        bar_rect,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: RADIUS_LG - 1,
            se: RADIUS_LG - 1,
        },
        Color32::from_black_alpha(195),
    );

    let cy = bar_rect.center().y;
    let mut cx = bar_rect.left() + 12.0;

    paint_avatar(
        painter,
        pos2(cx + 10.0, cy),
        20.0,
        &tile.nickname,
        false,
        None,
    );
    cx += 28.0;

    paint_icon(
        painter,
        pos2(cx + 6.0, cy),
        12.0,
        Icon::MonitorPlay,
        Color32::from_white_alpha(165),
    );
    cx += 18.0;

    let name_galley = painter.layout_no_wrap(
        tile.nickname.clone(),
        FontId::new(12.0, family_semibold()),
        Color32::from_white_alpha(235),
    );
    let name_w = name_galley.size().x;
    painter.galley(
        pos2(cx, cy - name_galley.size().y * 0.5),
        name_galley,
        Color32::WHITE,
    );
    cx += name_w + 8.0;

    if tile.is_host {
        paint_icon(
            painter,
            pos2(cx + 6.0, cy),
            12.0,
            Icon::Crown,
            Palette::AMBER,
        );
        cx += 18.0;
    }

    if tile.is_self {
        let badge_r = Rect::from_min_size(pos2(cx, cy - 9.0), vec2(40.0, 18.0));
        painter.rect_filled(badge_r, CornerRadius::same(4), Palette::PRIMARY_TINT_20);
        painter.rect_stroke(
            badge_r,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_50),
            StrokeKind::Inside,
        );
        painter.text(
            badge_r.center(),
            Align2::CENTER_CENTER,
            "você",
            FontId::new(9.5, family_bold()),
            Palette::PRIMARY,
        );
        cx += 48.0;

        // Quality pill on self tile (`1080p60 · 4.2 Mbps`)
        let m = &snap.metrics;
        let q_txt = format!(
            "{}p{:.0} · {}",
            m.video_height,
            m.encoded_fps,
            m.formatted_bitrate()
        );
        let q_g = painter.layout_no_wrap(
            q_txt,
            FontId::monospace(10.0),
            Color32::from_white_alpha(200),
        );
        let q_rect = Rect::from_min_size(pos2(cx, cy - 9.0), vec2(q_g.size().x + 10.0, 18.0));
        painter.rect_filled(
            q_rect,
            CornerRadius::same(4),
            Color32::from_black_alpha(160),
        );
        painter.galley(
            pos2(q_rect.left() + 5.0, cy - q_g.size().y * 0.5),
            q_g,
            Color32::from_white_alpha(200),
        );
    }

    // Source subtitle aligned right on bottom bar
    if bar_rect.width() > 360.0 {
        painter.text(
            pos2(bar_rect.right() - 12.0, cy),
            Align2::RIGHT_CENTER,
            truncate_chars(&tile.subtitle, 28),
            FontId::new(10.5, egui::FontFamily::Proportional),
            Color32::from_white_alpha(150),
        );
    }

    // Top-right hover action buttons (`StreamTile.tsx`)
    if hovered {
        let mut actions_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    pos2(rect.right() - 130.0, rect.top() + 8.0),
                    pos2(rect.right() - 8.0, rect.top() + 40.0),
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        actions_ui.spacing_mut().item_spacing.x = 5.0;

        if tile_overlay_button(
            &mut actions_ui,
            Icon::X,
            false,
            if tile.is_self {
                "Ocultar minha prévia (a transmissão continua)"
            } else {
                "Parar de assistir"
            },
        )
        .clicked()
        {
            if tile.is_self {
                app.hide_local_preview = true;
            } else if let Some(ref pid) = tile.peer_id {
                app.session.send(SessionCommand::ToggleWatch {
                    peer_id: pid.clone(),
                    kind: ShareKind::Screen,
                });
            }
        }

        if can_spotlight
            && tile_overlay_button(
                &mut actions_ui,
                if focused {
                    Icon::Minimize2
                } else {
                    Icon::Maximize2
                },
                focused,
                if focused {
                    "Voltar ao mosaico (Esc)"
                } else {
                    "Destacar esta tela"
                },
            )
            .clicked()
        {
            if focused {
                app.stage_mode = StageViewMode::Mosaic;
                app.focused_tile_id = None;
            } else {
                app.stage_mode = StageViewMode::Spotlight;
                app.focused_tile_id = Some(tile.id.clone());
            }
        }

        if tile.is_self
            && tile_overlay_button(
                &mut actions_ui,
                Icon::MonitorUp,
                false,
                "Trocar monitor ou janela sem interromper a live",
            )
            .clicked()
        {
            app.refresh_capture_sources();
            app.active_modal = ActiveModal::SourcePicker {
                switching_live: true,
            };
        }
    }

    // Outer tile border (`border-primary/50` when focused/self, hover highlight)
    let border_col = if tile.is_self || focused {
        Palette::PRIMARY_BORDER_50
    } else if hovered {
        Palette::PRIMARY_BORDER_30
    } else {
        Palette::BORDER
    };
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_LG),
        Stroke::new(1.0_f32, border_col),
        StrokeKind::Inside,
    );

    if resp.double_clicked() && can_spotlight {
        if focused {
            app.stage_mode = StageViewMode::Mosaic;
            app.focused_tile_id = None;
        } else {
            app.stage_mode = StageViewMode::Spotlight;
            app.focused_tile_id = Some(tile.id.clone());
        }
    }
}

/// Exact desktop counterpart of `screen-share/web/src/components/ControlDock.tsx`:
/// Floating centered pill at bottom of Stage with circular 40×40 icon buttons + Quick Settings popover.
fn render_floating_control_dock(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    stage_rect: Rect,
) {
    let dock_center_x = stage_rect.center().x;
    let dock_bottom_y = ctx.screen_rect().bottom() - 20.0;

    // Quick settings popover directly above the ControlDock (`MriPopoverContent side="top"`)
    if app.dock_quick_settings_open {
        let pop_w = 276.0;
        let pop_pos = pos2(
            dock_center_x - pop_w * 0.5,
            (dock_bottom_y - 388.0).max(62.0),
        );
        egui::Area::new(egui::Id::new("dock-quick-settings-popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Palette::CARD)
                    .stroke(Stroke::new(1.0_f32, Palette::BORDER_STRONG))
                    .corner_radius(CornerRadius::same(RADIUS_XL))
                    .shadow(Shadow {
                        offset: [0, 14],
                        blur: 32,
                        spread: 0,
                        color: Color32::from_black_alpha(190),
                    })
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(pop_w - 24.0);
                        render_dock_quick_settings_content(app, ui);
                    });
            });
    }

    // Floating pill dock
    let dock_area = egui::Area::new(egui::Id::new("floating-control-dock"))
        .order(egui::Order::Middle)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(Pos2::new(dock_center_x, dock_bottom_y));

    dock_area.show(ctx, |ui| {
        egui::Frame::new()
            .fill(Palette::CARD)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER_STRONG))
            .corner_radius(CornerRadius::same(28))
            .shadow(Shadow {
                offset: [0, 10],
                blur: 28,
                spread: 0,
                color: Color32::from_black_alpha(175),
            })
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // 1. Share / Stop screen
                    if snap.is_broadcasting {
                        if dock_circle_button(
                            ui,
                            Icon::MonitorX,
                            ButtonVariant::Destructive,
                            "Parar transmissão de tela",
                        )
                        .clicked()
                        {
                            app.session.send(SessionCommand::StopBroadcast);
                        }
                    } else if dock_circle_button(
                        ui,
                        Icon::MonitorPlay,
                        ButtonVariant::Primary,
                        "Compartilhar tela ou janela",
                    )
                    .clicked()
                    {
                        app.refresh_capture_sources();
                        app.refresh_audio_devices();
                        app.active_modal = ActiveModal::SourcePicker {
                            switching_live: false,
                        };
                    }

                    // 2. Mute live desktop/app audio (when live)
                    if snap.is_broadcasting {
                        let desk_muted = app.settings.audio.desktop_muted;
                        if dock_circle_button(
                            ui,
                            if desk_muted {
                                Icon::VolumeX
                            } else {
                                Icon::Volume2
                            },
                            if desk_muted {
                                ButtonVariant::Destructive
                            } else {
                                ButtonVariant::Secondary
                            },
                            if desk_muted {
                                "Voltar a mandar som da tela"
                            } else {
                                "Cortar som da tela (imagem continua)"
                            },
                        )
                        .clicked()
                        {
                            app.settings.audio.desktop_muted = !app.settings.audio.desktop_muted;
                            app.push_audio_settings();
                        }

                        // 3. Switch source live without stopping
                        if dock_circle_button(
                            ui,
                            Icon::MonitorUp,
                            ButtonVariant::Secondary,
                            "Trocar janela ou monitor sem parar a transmissão",
                        )
                        .clicked()
                        {
                            app.refresh_capture_sources();
                            app.active_modal = ActiveModal::SourcePicker {
                                switching_live: true,
                            };
                        }
                    }

                    dock_divider(ui);

                    // 4. Mic toggle
                    let mic_on = app.settings.audio.mic_enabled && !app.settings.audio.mic_muted;
                    let mic_muted = app.settings.audio.mic_enabled && app.settings.audio.mic_muted;
                    if dock_circle_button(
                        ui,
                        if mic_on { Icon::Mic } else { Icon::MicOff },
                        if mic_muted {
                            ButtonVariant::Destructive
                        } else if mic_on {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        },
                        if !app.settings.audio.mic_enabled {
                            "Ativar microfone"
                        } else if mic_muted {
                            "Desmutar microfone"
                        } else {
                            "Silenciar microfone"
                        },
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

                    // 5. Deafen toggle
                    let deaf = app.settings.audio.deafened;
                    if dock_circle_button(
                        ui,
                        if deaf {
                            Icon::HeadphonesOff
                        } else {
                            Icon::Headphones
                        },
                        if deaf {
                            ButtonVariant::Destructive
                        } else {
                            ButtonVariant::Ghost
                        },
                        if deaf {
                            "Voltar a ouvir a sala"
                        } else {
                            "Silenciar a sala (Deafen)"
                        },
                    )
                    .clicked()
                    {
                        app.settings.audio.deafened = !app.settings.audio.deafened;
                        app.push_audio_settings();
                    }

                    // 6. Audio Mixer & Discord Exclusions
                    if dock_circle_button(
                        ui,
                        Icon::Sliders,
                        if app.active_modal == ActiveModal::AudioMixer {
                            ButtonVariant::PrimarySoft
                        } else {
                            ButtonVariant::Ghost
                        },
                        "Mixer de Áudio e Exclusões (Modo A / B / C)",
                    )
                    .clicked()
                    {
                        app.dock_quick_settings_open = false;
                        app.refresh_audio_devices();
                        app.active_modal = ActiveModal::AudioMixer;
                    }

                    // 7. Quick Quality / Resolution / Encoder popover
                    if dock_circle_button(
                        ui,
                        Icon::Settings,
                        if app.dock_quick_settings_open {
                            ButtonVariant::PrimarySoft
                        } else {
                            ButtonVariant::Ghost
                        },
                        "Qualidade, resolução e codificação",
                    )
                    .clicked()
                    {
                        app.dock_quick_settings_open = !app.dock_quick_settings_open;
                    }

                    dock_divider(ui);

                    // 8. Leave room / exit studio
                    if dock_circle_button(
                        ui,
                        Icon::LogOut,
                        ButtonVariant::Destructive,
                        if snap.room.is_some() {
                            "Sair da sala"
                        } else {
                            "Sair do estúdio"
                        },
                    )
                    .clicked()
                    {
                        app.dock_quick_settings_open = false;
                        app.session.send(SessionCommand::LeaveRoom);
                        app.studio_mode = false;
                        app.active_modal = ActiveModal::None;
                    }
                });
            });
    });
}

fn dock_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(5.0, 24.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.center().x, rect.top()),
            pos2(rect.center().x, rect.bottom()),
        ],
        Stroke::new(1.0_f32, Palette::BORDER),
    );
}

fn render_dock_quick_settings_content(app: &mut ChulivesApp, ui: &mut Ui) {
    let mut video_changed = false;

    ui.horizontal(|ui| {
        ui.label(text_bold(
            "QUALIDADE DA TRANSMISSÃO",
            10.0,
            Palette::PRIMARY,
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, Icon::X, 22.0, ButtonVariant::Ghost, "Fechar").clicked() {
                app.dock_quick_settings_open = false;
            }
        });
    });
    ui.add_space(4.0);

    for q in QualityPreset::ALL {
        let active = app.settings.video.quality == q;
        let desc = match q {
            QualityPreset::Auto => "30 fps · equilibrado para telas e jogos",
            QualityPreset::Fluido => "60 fps · máximo movimento (NVENC/GPU)",
            QualityPreset::Nitido => "15 fps · ideal para código e leitura",
        };
        if popover_option_row(ui, q.label(), desc, active) {
            app.settings.video.quality = q;
            app.settings.video.fps_override = None;
            video_changed = true;
        }
    }

    ui.add_space(6.0);
    ui.label(text_bold("RESOLUÇÃO", 10.0, Palette::PRIMARY));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for r in ResolutionPreset::ALL {
            let active = app.settings.video.resolution == r;
            if mri_button(
                ui,
                if active {
                    ButtonVariant::PrimarySoft
                } else {
                    ButtonVariant::Outline
                },
                None,
                r.label(),
                None,
                26.0,
                false,
            )
            .clicked()
            {
                app.settings.video.resolution = r;
                video_changed = true;
            }
        }
    });

    ui.add_space(8.0);
    ui.label(text_bold("CODIFICAÇÃO & CAPTURA", 10.0, Palette::PRIMARY));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (pref, short) in [
            (EncoderPreference::Auto, "Auto"),
            (EncoderPreference::HardwareOnly, "GPU"),
            (EncoderPreference::Software, "CPU"),
        ] {
            let active = app.settings.video.encoder_preference == pref;
            if mri_button(
                ui,
                if active {
                    ButtonVariant::PrimarySoft
                } else {
                    ButtonVariant::Outline
                },
                None,
                short,
                None,
                26.0,
                false,
            )
            .clicked()
            {
                app.settings.video.encoder_preference = pref;
                video_changed = true;
            }
        }
    });

    ui.add_space(6.0);
    if ui
        .checkbox(
            &mut app.settings.video.capture_cursor,
            "Capturar cursor do mouse",
        )
        .changed()
    {
        video_changed = true;
    }

    if video_changed {
        app.push_video_settings();
    }
}

fn popover_option_row(ui: &mut Ui, title: &str, subtitle: &str, active: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = if active {
        Palette::PRIMARY_TINT_15
    } else if resp.hovered() {
        Palette::ROW_HOVER
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
    }
    if active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_30),
            StrokeKind::Inside,
        );
    }
    ui.painter().text(
        pos2(rect.left() + 9.0, rect.top() + 12.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(12.0, family_semibold()),
        if active {
            Palette::PRIMARY
        } else {
            Palette::FG
        },
    );
    ui.painter().text(
        pos2(rect.left() + 9.0, rect.top() + 27.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::new(10.0, egui::FontFamily::Proportional),
        Palette::MUTED_FG,
    );
    resp.clicked()
}

fn format_chat_time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let taken: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}
