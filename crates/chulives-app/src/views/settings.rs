//! Settings, Hardware Diagnostics, DPAPI Security, and GitHub Releases Auto-Updater modal
//! styled with `@mriqbox/ui-kit` tabs, cards, and `#FF5100` accents.

use chulives_core::config::{EncoderPreference, QualityPreset, ResolutionPreset};
use chulives_core::APP_VERSION;
use chulives_transport::SessionSnapshot;
use chulives_updater::UpdateState;
use egui::{vec2, CornerRadius, Stroke};

use crate::app::{ActiveModal, ChulivesApp, SettingsTab};
use crate::icons::Icon;
use crate::theme::{
    section_frame, text_bold, text_mono, text_regular, text_semibold, Palette, RADIUS_MD,
};
use crate::ui_kit::{
    badge_pill, mri_button, mri_text_input, segmented_tabs, show_mri_modal, ButtonVariant,
};

pub fn show_settings_modal(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    let mut video_changed = false;
    let mut config_changed = false;

    let keep_open = show_mri_modal(
        ctx,
        "settings-modal",
        640.0,
        Icon::Settings,
        Palette::PRIMARY,
        Palette::PRIMARY_TINT_15,
        Palette::PRIMARY_BORDER_30,
        "Configurações",
        &format!("CHULIVES v{APP_VERSION} · {}", app.win_ver.display_name()),
        |ui| {
            // Segmented navigation tabs
            segmented_tabs(
                ui,
                &mut app.settings_tab,
                &[
                    (
                        SettingsTab::General,
                        Some(Icon::ShieldCheck),
                        "Geral & Segurança",
                    ),
                    (SettingsTab::Video, Some(Icon::Cpu), "Vídeo & GPU"),
                    (SettingsTab::Updates, Some(Icon::Download), "Atualizações"),
                ],
                true,
                32.0,
            );

            ui.add_space(14.0);

            egui::ScrollArea::vertical()
                .id_salt("settings-scroll")
                .max_height(430.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match app.settings_tab {
                        SettingsTab::General => {
                            render_general_tab(app, ui, &mut config_changed);
                        }
                        SettingsTab::Video => {
                            render_video_tab(app, ui, &mut video_changed);
                        }
                        SettingsTab::Updates => {
                            render_updates_tab(app, ui, snap, upd_state, &mut config_changed);
                        }
                    }
                });
        },
    );

    if video_changed {
        app.push_video_settings();
    } else if config_changed {
        app.save_settings();
    }
    if !keep_open {
        app.active_modal = ActiveModal::None;
    }
}

fn render_general_tab(app: &mut ChulivesApp, ui: &mut egui::Ui, config_changed: &mut bool) {
    section_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text_bold("SERVIDOR DE SINALIZAÇÃO", 10.5, Palette::PRIMARY));
        ui.add_space(6.0);

        let w = ui.available_width();
        if mri_text_input(
            ui,
            &mut app.settings.server_url,
            "https://live.chupasseios.com",
            w,
            36.0,
            None,
            true,
            false,
            false,
        )
        .changed()
        {
            *config_changed = true;
        }
        ui.add_space(4.0);
        ui.label(text_regular(
            "URL HTTP/HTTPS do servidor screen-share usado para criar e entrar em salas.",
            11.5,
            Palette::MUTED_FG,
        ));
    });

    ui.add_space(10.0);

    section_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text_bold(
            "CREDENCIAIS E WINDOWS DPAPI",
            10.5,
            Palette::PRIMARY,
        ));
        ui.add_space(6.0);
        ui.label(text_regular(
            "PINs de salas fixas são cifrados com Windows DPAPI vinculados à sua conta de usuário e armazenados fora da pasta do executável.",
            12.0,
            Palette::MUTED_FG,
        ));
        ui.add_space(10.0);

        let has_secrets = app.secrets.as_ref().map(|s| !s.is_empty()).unwrap_or(false);
        ui.add_enabled_ui(has_secrets, |ui| {
            if mri_button(
                ui,
                ButtonVariant::DestructiveSoft,
                Some(Icon::Trash2),
                "Limpar todos os PINs salvos (DPAPI)",
                None,
                34.0,
                false,
            )
            .clicked()
            {
                if let Some(ref mut sec) = app.secrets {
                    let _ = sec.clear_all();
                }
                app.banner_notice = Some((
                    "Credenciais armazenadas via Windows DPAPI removidas.".into(),
                    std::time::Instant::now(),
                ));
            }
        });
    });

    ui.add_space(10.0);

    section_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text_bold(
            "COMPATIBILIDADE DO SISTEMA",
            10.5,
            Palette::PRIMARY,
        ));
        ui.add_space(6.0);
        ui.label(text_regular(
            format!("Sistema operacional: {}", app.win_ver.display_name()),
            12.0,
            Palette::FG,
        ));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let wgc = app.win_ver.supports_wgc();
            let loopback = app.win_ver.supports_process_loopback();
            badge_pill(
                ui,
                Some(Icon::Check),
                None,
                if wgc {
                    "WGC + D3D11 OK"
                } else {
                    "WGC indisponível"
                },
                if wgc {
                    Palette::EMERALD
                } else {
                    Palette::DESTRUCTIVE
                },
                if wgc {
                    Palette::EMERALD_SOFT
                } else {
                    Palette::DESTRUCTIVE_SOFT
                },
                if wgc {
                    Palette::EMERALD_BORDER
                } else {
                    Palette::DESTRUCTIVE_BORDER
                },
            );
            badge_pill(
                ui,
                Some(Icon::Sliders),
                None,
                if loopback {
                    "Áudio por processo OK"
                } else {
                    "Requer Win10 20348+"
                },
                if loopback {
                    Palette::EMERALD
                } else {
                    Palette::AMBER
                },
                if loopback {
                    Palette::EMERALD_SOFT
                } else {
                    Palette::AMBER_SOFT
                },
                if loopback {
                    Palette::EMERALD_BORDER
                } else {
                    Palette::AMBER_BORDER
                },
            );
        });
    });
}

fn render_video_tab(app: &mut ChulivesApp, ui: &mut egui::Ui, video_changed: &mut bool) {
    section_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text_bold(
            "VÍDEO E CODIFICAÇÃO H.264",
            10.5,
            Palette::PRIMARY,
        ));
        ui.add_space(8.0);

        ui.label(text_semibold("Resolução máxima", 12.0, Palette::FG));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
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
                    30.0,
                    false,
                )
                .clicked()
                {
                    app.settings.video.resolution = r;
                    *video_changed = true;
                }
            }
        });

        ui.add_space(10.0);
        ui.label(text_semibold("Cadência / Qualidade", 12.0, Palette::FG));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for q in QualityPreset::ALL {
                let active = app.settings.video.quality == q;
                if mri_button(
                    ui,
                    if active {
                        ButtonVariant::PrimarySoft
                    } else {
                        ButtonVariant::Outline
                    },
                    None,
                    q.label(),
                    None,
                    30.0,
                    false,
                )
                .clicked()
                {
                    app.settings.video.quality = q;
                    app.settings.video.fps_override = None;
                    *video_changed = true;
                }
            }
        });

        ui.add_space(10.0);
        ui.label(text_semibold(
            "Preferência de codificador",
            12.0,
            Palette::FG,
        ));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for pref in [
                EncoderPreference::Auto,
                EncoderPreference::HardwareOnly,
                EncoderPreference::Software,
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
                    pref.label(),
                    None,
                    30.0,
                    false,
                )
                .clicked()
                {
                    app.settings.video.encoder_preference = pref;
                    *video_changed = true;
                }
            }
        });

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(text_semibold(
                "Bitrate manual (kbps, 0 = automático):",
                12.0,
                Palette::FG,
            ));
            if ui
                .add(
                    egui::DragValue::new(&mut app.settings.video.bitrate_kbps_override)
                        .range(0..=20_000)
                        .speed(100),
                )
                .changed()
            {
                *video_changed = true;
            }
        });

        ui.add_space(6.0);
        if ui
            .checkbox(
                &mut app.settings.video.capture_cursor,
                "Capturar cursor do mouse na transmissão",
            )
            .changed()
        {
            *video_changed = true;
        }
    });

    ui.add_space(10.0);

    section_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text_bold(
            "CODIFICADORES DETECTADOS NESTA MÁQUINA",
            10.5,
            Palette::PRIMARY,
        ));
        ui.add_space(8.0);
        for enc in &app.available_encoders {
            ui.horizontal(|ui| {
                badge_pill(
                    ui,
                    Some(Icon::Cpu),
                    None,
                    if enc.is_hardware { "GPU HW" } else { "CPU SW" },
                    if enc.is_hardware {
                        Palette::EMERALD
                    } else {
                        Palette::MUTED_FG
                    },
                    if enc.is_hardware {
                        Palette::EMERALD_SOFT
                    } else {
                        Palette::BG
                    },
                    if enc.is_hardware {
                        Palette::EMERALD_BORDER
                    } else {
                        Palette::BORDER
                    },
                );
                ui.label(text_semibold(&enc.name, 12.0, Palette::FG));
            });
            ui.add_space(4.0);
        }
    });
}

fn render_updates_tab(
    app: &mut ChulivesApp,
    ui: &mut egui::Ui,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
    config_changed: &mut bool,
) {
    section_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text_bold(
            "ATUALIZAÇÕES AUTOMÁTICAS (GITHUB RELEASES)",
            10.5,
            Palette::PRIMARY,
        ));
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label(text_semibold("Versão instalada:", 12.5, Palette::MUTED_FG));
            ui.label(text_mono(format!("v{APP_VERSION}"), 13.0, Palette::FG));
            badge_pill(
                ui,
                Some(Icon::ShieldCheck),
                None,
                "Ed25519 + SHA-256",
                Palette::EMERALD,
                Palette::EMERALD_SOFT,
                Palette::EMERALD_BORDER,
            );
        });

        ui.add_space(10.0);
        ui.label(text_semibold("Repositório GitHub", 12.0, Palette::FG));
        ui.add_space(4.0);
        let w = ui.available_width();
        if mri_text_input(
            ui,
            &mut app.settings.updater.github_repo,
            "chupasseios/chu_lives",
            w,
            34.0,
            None,
            true,
            false,
            false,
        )
        .changed()
        {
            *config_changed = true;
            app.updater.update_config(
                app.settings.updater.github_repo.clone(),
                app.settings.updater.periodic_check_hours,
            );
        }

        ui.add_space(8.0);
        if ui
            .checkbox(
                &mut app.settings.updater.check_on_startup,
                "Verificar atualizações automaticamente ao iniciar",
            )
            .changed()
        {
            *config_changed = true;
        }

        ui.add_space(12.0);
        egui::Frame::new()
            .fill(Palette::BG)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match upd_state {
                    UpdateState::Idle => {
                        if mri_button(
                            ui,
                            ButtonVariant::Secondary,
                            Some(Icon::RefreshCw),
                            "Verificar atualizações",
                            None,
                            34.0,
                            false,
                        )
                        .clicked()
                        {
                            app.updater.check_now();
                        }
                    }
                    UpdateState::Checking => {
                        ui.label(text_semibold(
                            "Consultando GitHub Releases...",
                            12.5,
                            Palette::MUTED_FG,
                        ));
                    }
                    UpdateState::UpToDate { checked_at } => {
                        ui.horizontal(|ui| {
                            ui.label(text_semibold(
                                format!(
                                    "Você já está na versão mais recente (verificado às {checked_at})."
                                ),
                                12.0,
                                Palette::EMERALD,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if mri_button(
                                        ui,
                                        ButtonVariant::Outline,
                                        Some(Icon::RefreshCw),
                                        "Verificar",
                                        None,
                                        30.0,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        app.updater.check_now();
                                    }
                                },
                            );
                        });
                    }
                    UpdateState::Available { manifest } => {
                        ui.label(text_bold(
                            format!("Nova versão v{} disponível", manifest.version),
                            13.5,
                            Palette::PRIMARY,
                        ));
                        if !manifest.notes.is_empty() {
                            ui.add_space(4.0);
                            ui.label(text_regular(&manifest.notes, 11.5, Palette::MUTED_FG));
                        }
                        ui.add_space(10.0);
                        if mri_button(
                            ui,
                            ButtonVariant::Primary,
                            Some(Icon::Download),
                            "Baixar e verificar assinatura",
                            None,
                            36.0,
                            false,
                        )
                        .clicked()
                        {
                            app.updater.download_update();
                        }
                    }
                    UpdateState::Downloading {
                        version,
                        downloaded_bytes,
                        total_bytes,
                    } => {
                        let frac = if *total_bytes > 0 {
                            (*downloaded_bytes as f32 / *total_bytes as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        ui.label(text_semibold(
                            format!(
                                "Baixando v{version}: {:.1} / {:.1} MB",
                                *downloaded_bytes as f64 / 1_048_576.0,
                                *total_bytes as f64 / 1_048_576.0
                            ),
                            12.0,
                            Palette::FG,
                        ));
                        ui.add_space(6.0);
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .fill(Palette::PRIMARY)
                                .show_percentage(),
                        );
                    }
                    UpdateState::Verifying { version } => {
                        ui.label(text_semibold(
                            format!(
                                "Verificando assinatura Ed25519 e integridade SHA-256 da v{version}..."
                            ),
                            12.0,
                            Palette::PRIMARY,
                        ));
                    }
                    UpdateState::ReadyToInstall { version, .. } => {
                        ui.label(text_semibold(
                            format!(
                                "Atualização v{version} verificada e pronta. Suas configurações serão preservadas."
                            ),
                            12.0,
                            Palette::EMERALD,
                        ));
                        ui.add_space(8.0);
                        if snap.is_broadcasting {
                            ui.label(text_semibold(
                                "Encerre a transmissão atual antes de instalar para não interromper sua live.",
                                12.0,
                                Palette::AMBER,
                            ));
                        } else if mri_button(
                            ui,
                            ButtonVariant::Primary,
                            Some(Icon::Download),
                            "Instalar e reiniciar agora",
                            None,
                            36.0,
                            false,
                        )
                        .clicked()
                        {
                            app.save_settings();
                            app.updater.install_staged();
                        }
                    }
                    UpdateState::DeferredWhileLive { version, .. } => {
                        ui.label(text_semibold(
                            format!(
                                "Atualização v{version} baixada e verificada, mas adiada enquanto a live está ativa."
                            ),
                            12.0,
                            Palette::AMBER,
                        ));
                        if !snap.is_broadcasting {
                            ui.add_space(8.0);
                            if mri_button(
                                ui,
                                ButtonVariant::Primary,
                                Some(Icon::Download),
                                "Instalar atualização agora",
                                None,
                                36.0,
                                false,
                            )
                            .clicked()
                            {
                                app.save_settings();
                                app.updater.install_staged();
                            }
                        }
                    }
                    UpdateState::Installing { version } => {
                        ui.label(text_semibold(
                            format!("Iniciando instalador da v{version}..."),
                            12.0,
                            Palette::PRIMARY,
                        ));
                    }
                    UpdateState::Error(err) => {
                        ui.label(text_regular(format!("Aviso: {err}"), 12.0, Palette::AMBER));
                        ui.add_space(8.0);
                        if mri_button(
                            ui,
                            ButtonVariant::Outline,
                            Some(Icon::RefreshCw),
                            "Tentar novamente",
                            None,
                            32.0,
                            false,
                        )
                        .clicked()
                        {
                            app.updater.check_now();
                        }
                    }
                }
            });
    });
}
