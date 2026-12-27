//! Settings, Hardware Diagnostics, DPAPI Security, and GitHub Releases Auto-Updater modal.

use chulives_core::config::{EncoderPreference, QualityPreset, ResolutionPreset};
use chulives_core::APP_VERSION;
use chulives_transport::SessionSnapshot;
use chulives_updater::UpdateState;
use egui::RichText;

use crate::app::{ActiveModal, ChulivesApp};
use crate::theme::{danger_button, primary_button, secondary_button, section_frame, Palette};

pub fn show_settings_modal(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    let mut open = true;
    let mut video_changed = false;
    let mut config_changed = false;

    egui::Window::new("Configurações · CHULIVES")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(640.0, 560.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // 1. Server & Security
                section_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new("SERVIDOR E SEGURANÇA")
                            .strong()
                            .size(11.5)
                            .color(Palette::PRIMARY),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("URL do servidor:");
                        if ui
                            .add_sized(
                                [340.0, 28.0],
                                egui::TextEdit::singleline(&mut app.settings.server_url),
                            )
                            .changed()
                        {
                            config_changed = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let has_secrets = app
                            .secrets
                            .as_ref()
                            .map(|s| !s.is_empty())
                            .unwrap_or(false);
                        ui.add_enabled_ui(has_secrets, |ui| {
                            if danger_button(ui, "Limpar PINs salvos (DPAPI)").clicked() {
                                if let Some(ref mut sec) = app.secrets {
                                    let _ = sec.clear_all();
                                }
                                app.banner_notice = Some((
                                    "Credenciais armazenadas via Windows DPAPI removidas.".into(),
                                    std::time::Instant::now(),
                                ));
                            }
                        });
                        ui.label(
                            RichText::new("PINs e tokens são cifrados com Windows DPAPI.")
                                .size(11.5)
                                .color(Palette::MUTED_FG),
                        );
                    });
                });

                ui.add_space(10.0);

                // 2. Video & Encoding
                section_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new("VÍDEO E CODIFICAÇÃO H.264")
                            .strong()
                            .size(11.5)
                            .color(Palette::PRIMARY),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        ui.label("Resolução máxima:");
                        egui::ComboBox::from_id_salt("set-res")
                            .selected_text(app.settings.video.resolution.label())
                            .show_ui(ui, |ui| {
                                for r in ResolutionPreset::ALL {
                                    if ui
                                        .selectable_value(&mut app.settings.video.resolution, r, r.label())
                                        .changed()
                                    {
                                        video_changed = true;
                                    }
                                }
                            });

                        ui.label("Qualidade:");
                        egui::ComboBox::from_id_salt("set-qual")
                            .selected_text(app.settings.video.quality.label())
                            .show_ui(ui, |ui| {
                                for q in QualityPreset::ALL {
                                    if ui
                                        .selectable_value(&mut app.settings.video.quality, q, q.label())
                                        .changed()
                                    {
                                        app.settings.video.fps_override = None;
                                        video_changed = true;
                                    }
                                }
                            });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Preferência de encoder:");
                        egui::ComboBox::from_id_salt("set-enc")
                            .width(260.0)
                            .selected_text(app.settings.video.encoder_preference.label())
                            .show_ui(ui, |ui| {
                                for p in [
                                    EncoderPreference::Auto,
                                    EncoderPreference::HardwareOnly,
                                    EncoderPreference::Software,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut app.settings.video.encoder_preference,
                                            p,
                                            p.label(),
                                        )
                                        .changed()
                                    {
                                        video_changed = true;
                                    }
                                }
                            });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Bitrate manual (kbps, 0 = automático):");
                        if ui
                            .add(egui::DragValue::new(&mut app.settings.video.bitrate_kbps_override).range(0..=20_000).speed(100))
                            .changed()
                        {
                            video_changed = true;
                        }
                    });

                    if ui
                        .checkbox(&mut app.settings.video.capture_cursor, "Capturar cursor do mouse")
                        .changed()
                    {
                        video_changed = true;
                    }

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Codificadores disponíveis nesta máquina:")
                            .size(11.5)
                            .color(Palette::MUTED_FG),
                    );
                    for enc in &app.available_encoders {
                        ui.label(
                            RichText::new(format!(
                                "  • {} [{}]",
                                enc.name,
                                if enc.is_hardware { "Hardware GPU" } else { "Software CPU" }
                            ))
                            .size(11.5)
                            .color(if enc.is_hardware {
                                Palette::CONNECTED
                            } else {
                                Palette::MUTED_FG
                            }),
                        );
                    }
                });

                ui.add_space(10.0);

                // 3. Automatic Updates via GitHub Releases
                section_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new("ATUALIZAÇÕES AUTOMÁTICAS (GITHUB RELEASES)")
                            .strong()
                            .size(11.5)
                            .color(Palette::PRIMARY),
                    );
                    ui.add_space(6.0);

                    ui.label(
                        RichText::new(format!(
                            "Versão instalada: v{APP_VERSION} · Verificação criptográfica Ed25519 + SHA-256"
                        ))
                        .size(12.0)
                        .color(Palette::FG),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Repositório GitHub:");
                        if ui
                            .add_sized(
                                [280.0, 28.0],
                                egui::TextEdit::singleline(&mut app.settings.updater.github_repo),
                            )
                            .changed()
                        {
                            config_changed = true;
                            app.updater.update_config(
                                app.settings.updater.github_repo.clone(),
                                app.settings.updater.periodic_check_hours,
                            );
                        }
                    });
                    if ui
                        .checkbox(
                            &mut app.settings.updater.check_on_startup,
                            "Verificar atualizações automaticamente ao iniciar",
                        )
                        .changed()
                    {
                        config_changed = true;
                    }

                    ui.add_space(8.0);
                    match upd_state {
                        UpdateState::Idle => {
                            if secondary_button(ui, "Verificar atualizações", false).clicked() {
                                app.updater.check_now();
                            }
                        }
                        UpdateState::Checking => {
                            ui.label(
                                RichText::new("Consultando GitHub Releases...")
                                    .color(Palette::MUTED_FG),
                            );
                        }
                        UpdateState::UpToDate { checked_at } => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Você já está na versão mais recente (verificado às {checked_at})."
                                    ))
                                    .color(Palette::CONNECTED),
                                );
                                if secondary_button(ui, "Verificar atualizações", false).clicked() {
                                    app.updater.check_now();
                                }
                            });
                        }
                        UpdateState::Available { manifest } => {
                            ui.label(
                                RichText::new(format!(
                                    "Nova versão disponível: v{} ({})",
                                    manifest.version, manifest.installer_name
                                ))
                                .strong()
                                .color(Palette::PRIMARY),
                            );
                            if !manifest.notes.is_empty() {
                                ui.label(
                                    RichText::new(&manifest.notes)
                                        .size(11.5)
                                        .color(Palette::MUTED_FG),
                                );
                            }
                            ui.add_space(6.0);
                            if primary_button(ui, "Baixar e verificar atualização").clicked() {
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
                            ui.label(format!(
                                "Baixando v{version}: {:.1} / {:.1} MB",
                                *downloaded_bytes as f64 / 1_048_576.0,
                                *total_bytes as f64 / 1_048_576.0
                            ));
                            ui.add(egui::ProgressBar::new(frac).show_percentage());
                        }
                        UpdateState::Verifying { version } => {
                            ui.label(
                                RichText::new(format!(
                                    "Verificando assinatura Ed25519 e integridade SHA-256 da v{version}..."
                                ))
                                .color(Palette::PRIMARY),
                            );
                        }
                        UpdateState::ReadyToInstall { version, .. } => {
                            ui.label(
                                RichText::new(format!(
                                    "Atualização v{version} verificada e pronta. Suas configurações serão preservadas."
                                ))
                                .color(Palette::CONNECTED),
                            );
                            if snap.is_broadcasting {
                                ui.label(
                                    RichText::new(
                                        "Encerre a transmissão atual antes de instalar para não interromper sua live.",
                                    )
                                    .color(Palette::WARNING),
                                );
                            } else if primary_button(ui, "Instalar e reiniciar agora").clicked() {
                                app.save_settings();
                                app.updater.install_staged();
                            }
                        }
                        UpdateState::DeferredWhileLive { version, .. } => {
                            ui.label(
                                RichText::new(format!(
                                    "Atualização v{version} baixada e verificada, mas adiada para não interromper sua live."
                                ))
                                .color(Palette::WARNING),
                            );
                            if !snap.is_broadcasting
                                && primary_button(ui, "Instalar v agora").clicked()
                            {
                                app.save_settings();
                                app.updater.install_staged();
                            }
                        }
                        UpdateState::Installing { version } => {
                            ui.label(
                                RichText::new(format!("Iniciando instalador da v{version}..."))
                                    .color(Palette::PRIMARY),
                            );
                        }
                        UpdateState::Error(err) => {
                            ui.label(RichText::new(format!("Aviso: {err}")).color(Palette::WARNING));
                            ui.add_space(4.0);
                            if secondary_button(ui, "Tentar verificar novamente", false).clicked() {
                                app.updater.check_now();
                            }
                        }
                    }
                });
            });
        });

    if video_changed {
        app.push_video_settings();
    } else if config_changed {
        app.save_settings();
    }
    if !open {
        app.active_modal = ActiveModal::None;
    }
}
