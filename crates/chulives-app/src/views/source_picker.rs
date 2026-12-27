//! Native Windows monitor & window source picker modal (no browser getDisplayMedia).

use chulives_core::config::{AudioCaptureMode, QualityPreset, ResolutionPreset};
use chulives_transport::SessionCommand;
use egui::{CornerRadius, RichText, Stroke};

use crate::app::{ActiveModal, ChulivesApp};
use crate::theme::{primary_button, secondary_button, Palette};

pub fn show_source_picker_modal(app: &mut ChulivesApp, ctx: &egui::Context, switching_live: bool) {
    let mut open = true;
    let title = if switching_live {
        "Trocar fonte durante a transmissão"
    } else {
        "Selecionar fonte de captura nativa (WGC / D3D11)"
    };

    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(640.0, 520.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            // Tabs: Monitors vs Windows
            ui.horizontal(|ui| {
                if secondary_button(
                    ui,
                    &format!("Monitores ({})", app.monitors.len()),
                    app.source_picker_tab == 0,
                )
                .clicked()
                {
                    app.source_picker_tab = 0;
                }
                if secondary_button(
                    ui,
                    &format!("Janelas ({})", app.windows.len()),
                    app.source_picker_tab == 1,
                )
                .clicked()
                {
                    app.source_picker_tab = 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Atualizar lista").clicked() {
                        app.refresh_capture_sources();
                    }
                });
            });

            ui.add_space(8.0);
            if app.source_picker_tab == 1 {
                ui.add_sized(
                    [ui.available_width(), 30.0],
                    egui::TextEdit::singleline(&mut app.window_filter)
                        .hint_text("Filtrar janelas por título ou executável..."),
                );
                ui.add_space(6.0);
            }

            // Source list
            egui::ScrollArea::vertical()
                .max_height(250.0)
                .show(ui, |ui| {
                    if app.source_picker_tab == 0 {
                        for m in &app.monitors {
                            let src = m.to_source();
                            let selected = app.selected_source.as_ref() == Some(&src);
                            egui::Frame::new()
                                .fill(if selected {
                                    Palette::PRIMARY_SOFT
                                } else {
                                    Palette::ELEVATED
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if selected {
                                        Palette::PRIMARY
                                    } else {
                                        Palette::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    let resp = ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&m.name)
                                                    .strong()
                                                    .size(13.5)
                                                    .color(Palette::FG),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}×{} · Escala DPI {}%{}",
                                                    m.width,
                                                    m.height,
                                                    m.dpi_percent,
                                                    if m.is_primary { " · Principal" } else { "" }
                                                ))
                                                .size(11.5)
                                                .color(Palette::MUTED_FG),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .selectable_label(
                                                        selected,
                                                        if selected {
                                                            "Selecionado"
                                                        } else {
                                                            "Escolher"
                                                        },
                                                    )
                                                    .clicked()
                                                {
                                                    app.selected_source = Some(src.clone());
                                                }
                                            },
                                        );
                                    });
                                    if resp.response.interact(egui::Sense::click()).clicked() {
                                        app.selected_source = Some(src);
                                    }
                                });
                            ui.add_space(6.0);
                        }
                    } else {
                        let filter = app.window_filter.trim().to_ascii_lowercase();
                        for w in &app.windows {
                            if !filter.is_empty()
                                && !w.title.to_ascii_lowercase().contains(&filter)
                                && !w.exe_name.to_ascii_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            let src = w.to_source();
                            let selected = app.selected_source.as_ref() == Some(&src);
                            egui::Frame::new()
                                .fill(if selected {
                                    Palette::PRIMARY_SOFT
                                } else {
                                    Palette::ELEVATED
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if selected {
                                        Palette::PRIMARY
                                    } else {
                                        Palette::BORDER
                                    },
                                ))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&w.title)
                                                    .strong()
                                                    .size(13.0)
                                                    .color(Palette::FG),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} (PID {}) · {}×{}{}",
                                                    w.exe_name,
                                                    w.pid,
                                                    w.width,
                                                    w.height,
                                                    if w.is_minimized {
                                                        " · Minimizada (restaure para atualizar)"
                                                    } else {
                                                        ""
                                                    }
                                                ))
                                                .size(11.0)
                                                .color(if w.is_minimized {
                                                    Palette::WARNING
                                                } else {
                                                    Palette::MUTED_FG
                                                }),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .selectable_label(
                                                        selected,
                                                        if selected {
                                                            "Selecionada"
                                                        } else {
                                                            "Escolher"
                                                        },
                                                    )
                                                    .clicked()
                                                {
                                                    app.selected_source = Some(src.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(5.0);
                        }
                    }
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            // Quick capture & audio options right in the picker
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Resolução:").size(12.0));
                egui::ComboBox::from_id_salt("picker-res")
                    .selected_text(app.settings.video.resolution.label())
                    .show_ui(ui, |ui| {
                        for r in ResolutionPreset::ALL {
                            ui.selectable_value(&mut app.settings.video.resolution, r, r.label());
                        }
                    });

                ui.label(RichText::new("Qualidade/FPS:").size(12.0));
                egui::ComboBox::from_id_salt("picker-qual")
                    .selected_text(app.settings.video.quality.label())
                    .show_ui(ui, |ui| {
                        for q in QualityPreset::ALL {
                            ui.selectable_value(&mut app.settings.video.quality, q, q.label());
                        }
                    });

                ui.checkbox(&mut app.settings.video.capture_cursor, "Capturar cursor");
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Áudio:").size(12.0));
                for mode in [
                    AudioCaptureMode::SingleApp,
                    AudioCaptureMode::SystemWithExclusions,
                    AudioCaptureMode::Off,
                ] {
                    ui.selectable_value(&mut app.settings.audio.mode, mode, mode.label());
                }
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let has_sel = app.selected_source.is_some();
                    ui.add_enabled_ui(has_sel, |ui| {
                        let cta = if switching_live {
                            "Trocar fonte agora"
                        } else {
                            "Iniciar transmissão"
                        };
                        if primary_button(ui, cta).clicked() {
                            if let Some(src) = app.selected_source.clone() {
                                app.save_settings();
                                if switching_live {
                                    app.session.send(SessionCommand::SwitchCaptureSource(src));
                                } else {
                                    app.session.send(SessionCommand::StartBroadcast {
                                        source: src,
                                        video: app.settings.video.clone(),
                                        audio: app.settings.audio.clone(),
                                    });
                                }
                                app.active_modal = ActiveModal::None;
                            }
                        }
                    });
                    if secondary_button(ui, "Cancelar", false).clicked() {
                        app.active_modal = ActiveModal::None;
                    }
                });
            });
        });

    if !open {
        app.active_modal = ActiveModal::None;
    }
}
