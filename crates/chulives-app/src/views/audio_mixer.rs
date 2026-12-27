//! Audio Mixer & Per-App Exclusion modal (Modes A, B, and C).

use chulives_core::config::AudioCaptureMode;
use chulives_transport::SessionSnapshot;
use egui::{CornerRadius, RichText, Stroke};

use crate::app::{ActiveModal, ChulivesApp};
use crate::theme::{draw_vu_meter, secondary_button, section_frame, Palette};

const QUICK_EXCLUSION_PRESETS: [(&str, &str); 5] = [
    ("Discord", "discord.exe"),
    ("Spotify", "spotify.exe"),
    ("Chrome", "chrome.exe"),
    ("Edge", "msedge.exe"),
    ("Firefox", "firefox.exe"),
];

pub fn show_audio_mixer_modal(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    let mut open = true;
    let mut changed = false;

    egui::Window::new("Mixer de Áudio · Modo A / B / C")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(egui::vec2(660.0, 580.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Active strategy feedback banner
                if snap.is_broadcasting {
                    egui::Frame::new()
                        .fill(Palette::PRIMARY_SOFT)
                        .stroke(Stroke::new(1.0_f32, Palette::PRIMARY))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Roteamento ativo: {}",
                                    snap.metrics.audio_mode_detail
                                ))
                                .strong()
                                .size(12.0)
                                .color(Palette::FG),
                            );
                        });
                    ui.add_space(10.0);
                }

                // 1. Desktop / Application Audio Mode Selector
                section_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ÁUDIO DO APLICATIVO / SISTEMA")
                                .strong()
                                .size(11.5)
                                .color(Palette::PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Atualizar apps/dispositivos").clicked() {
                                app.refresh_audio_devices();
                            }
                        });
                    });
                    ui.add_space(6.0);

                    ui.horizontal_wrapped(|ui| {
                        for mode in [
                            AudioCaptureMode::SingleApp,
                            AudioCaptureMode::SystemWithExclusions,
                            AudioCaptureMode::Off,
                        ] {
                            if secondary_button(
                                ui,
                                mode.label(),
                                app.settings.audio.mode == mode,
                            )
                            .clicked()
                            {
                                app.settings.audio.mode = mode;
                                changed = true;
                            }
                        }
                    });

                    ui.add_space(10.0);

                    match app.settings.audio.mode {
                        AudioCaptureMode::SingleApp => {
                            ui.label(
                                RichText::new(
                                    "Modo A: transmite exclusivamente o áudio do aplicativo selecionado, acompanhando processos filhos e irmãos (ex.: Electron, navegadores e jogos com launcher).",
                                )
                                .size(11.5)
                                .color(Palette::MUTED_FG),
                            );
                            ui.add_space(6.0);
                            if ui
                                .checkbox(
                                    &mut app.settings.audio.follow_captured_window,
                                    "Associar automaticamente à janela capturada",
                                )
                                .changed()
                            {
                                changed = true;
                            }

                            if !app.settings.audio.follow_captured_window {
                                let current_label = app
                                    .settings
                                    .audio
                                    .target_app_exe
                                    .as_deref()
                                    .unwrap_or("Selecionar aplicativo...");
                                egui::ComboBox::from_id_salt("mode-a-app")
                                    .width(340.0)
                                    .selected_text(current_label)
                                    .show_ui(ui, |ui| {
                                        for info in &app.audio_apps {
                                            let label = format!(
                                                "{} [{}] ({} árvore(s){})",
                                                info.display_name,
                                                info.exe_key,
                                                info.root_pids.len(),
                                                if info.has_audio_session {
                                                    " · tocando"
                                                } else {
                                                    ""
                                                }
                                            );
                                            if ui
                                                .selectable_label(
                                                    app.settings.audio.target_app_exe.as_deref()
                                                        == Some(info.exe_key.as_str()),
                                                    label,
                                                )
                                                .clicked()
                                            {
                                                app.settings.audio.target_app_exe =
                                                    Some(info.exe_key.clone());
                                                changed = true;
                                            }
                                        }
                                    });
                            }
                        }

                        AudioCaptureMode::SystemWithExclusions => {
                            ui.label(
                                RichText::new(
                                    "Modo B: captura o som do sistema removendo os aplicativos marcados abaixo APENAS da live. Eles continuam 100% audíveis para você no Windows (nunca silenciados).",
                                )
                                .size(11.5)
                                .color(Palette::MUTED_FG),
                            );
                            ui.add_space(8.0);

                            // Quick exclusion toggles
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Exclusões rápidas:").size(11.5));
                                for (label, exe) in QUICK_EXCLUSION_PRESETS {
                                    let is_excl = app
                                        .settings
                                        .audio
                                        .excluded_apps
                                        .iter()
                                        .any(|e| e.eq_ignore_ascii_case(exe));
                                    if secondary_button(
                                        ui,
                                        &format!("{} {}", if is_excl { "✕" } else { "+" }, label),
                                        is_excl,
                                    )
                                    .clicked()
                                    {
                                        if is_excl {
                                            app.settings
                                                .audio
                                                .excluded_apps
                                                .retain(|e| !e.eq_ignore_ascii_case(exe));
                                        } else {
                                            app.settings
                                                .audio
                                                .excluded_apps
                                                .push(exe.to_string());
                                        }
                                        changed = true;
                                    }
                                }
                            });

                            ui.add_space(6.0);
                            // Discovered active audio apps checkboxes
                            if !app.audio_apps.is_empty() {
                                ui.label(
                                    RichText::new("Aplicativos detectados com áudio:")
                                        .size(11.5)
                                        .color(Palette::MUTED_FG),
                                );
                                egui::ScrollArea::vertical()
                                    .id_salt("excl-apps-scroll")
                                    .max_height(110.0)
                                    .show(ui, |ui| {
                                        for info in &app.audio_apps {
                                            let mut excluded = app
                                                .settings
                                                .audio
                                                .excluded_apps
                                                .iter()
                                                .any(|e| e.eq_ignore_ascii_case(&info.exe_key));
                                            let lbl = format!(
                                                "{} ({}){}",
                                                info.display_name,
                                                info.exe_key,
                                                if info.has_audio_session {
                                                    " · sessão WASAPI ativa"
                                                } else {
                                                    ""
                                                }
                                            );
                                            if ui.checkbox(&mut excluded, lbl).changed() {
                                                if excluded {
                                                    app.settings
                                                        .audio
                                                        .excluded_apps
                                                        .push(info.exe_key.clone());
                                                } else {
                                                    app.settings.audio.excluded_apps.retain(|e| {
                                                        !e.eq_ignore_ascii_case(&info.exe_key)
                                                    });
                                                }
                                                changed = true;
                                            }
                                        }
                                    });
                            }

                            ui.add_space(6.0);
                            // Add custom executable to exclusion list
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [240.0, 28.0],
                                    egui::TextEdit::singleline(&mut app.custom_exclude_input)
                                        .hint_text("Outro executável (ex.: teams.exe)"),
                                );
                                if ui.button("Excluir app").clicked() {
                                    let val = app.custom_exclude_input.trim().to_ascii_lowercase();
                                    if !val.is_empty()
                                        && !app
                                            .settings
                                            .audio
                                            .excluded_apps
                                            .iter()
                                            .any(|e| e.eq_ignore_ascii_case(&val))
                                    {
                                        app.settings.audio.excluded_apps.push(val);
                                        app.custom_exclude_input.clear();
                                        changed = true;
                                    }
                                }
                            });

                            if !app.settings.audio.excluded_apps.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Excluídos da live: {}",
                                        app.settings.audio.excluded_apps.join(", ")
                                    ))
                                    .size(11.5)
                                    .color(Palette::PRIMARY),
                                );
                            }
                        }

                        AudioCaptureMode::Off => {
                            ui.label(
                                RichText::new("Apenas o vídeo (e microfone, se ativado) será enviado.")
                                    .size(11.5)
                                    .color(Palette::MUTED_FG),
                            );
                        }
                    }
                });

                ui.add_space(10.0);

                // 2. Mode C: Output Device & Microphone Selection
                section_frame().show(ui, |ui| {
                    ui.label(
                        RichText::new("MODO C · DISPOSITIVOS E MIXAGEM EM TEMPO REAL")
                            .strong()
                            .size(11.5)
                            .color(Palette::PRIMARY),
                    );
                    ui.add_space(8.0);

                    // Output render device dropdown
                    ui.horizontal(|ui| {
                        ui.label("Saída de áudio (referência):");
                        let sel_name = app
                            .settings
                            .audio
                            .output_device_id
                            .as_ref()
                            .and_then(|id| app.render_devices.iter().find(|d| &d.id == id))
                            .map(|d| d.name.as_str())
                            .unwrap_or("Padrão do Windows");
                        egui::ComboBox::from_id_salt("render-dev")
                            .width(340.0)
                            .selected_text(sel_name)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        app.settings.audio.output_device_id.is_none(),
                                        "Padrão do Windows",
                                    )
                                    .clicked()
                                {
                                    app.settings.audio.output_device_id = None;
                                    changed = true;
                                }
                                for dev in &app.render_devices {
                                    let active = app.settings.audio.output_device_id.as_deref()
                                        == Some(dev.id.as_str());
                                    if ui.selectable_label(active, &dev.name).clicked() {
                                        app.settings.audio.output_device_id = Some(dev.id.clone());
                                        changed = true;
                                    }
                                }
                            });
                    });

                    ui.add_space(6.0);
                    // Independent Microphone enable + device selector
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(
                                &mut app.settings.audio.mic_enabled,
                                "Mixar microfone na transmissão",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        let mic_name = app
                            .settings
                            .audio
                            .mic_device_id
                            .as_ref()
                            .and_then(|id| app.capture_devices.iter().find(|d| &d.id == id))
                            .map(|d| d.name.as_str())
                            .unwrap_or("Microfone padrão do Windows");
                        egui::ComboBox::from_id_salt("mic-dev")
                            .width(300.0)
                            .selected_text(mic_name)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        app.settings.audio.mic_device_id.is_none(),
                                        "Microfone padrão do Windows",
                                    )
                                    .clicked()
                                {
                                    app.settings.audio.mic_device_id = None;
                                    changed = true;
                                }
                                for dev in &app.capture_devices {
                                    let active = app.settings.audio.mic_device_id.as_deref()
                                        == Some(dev.id.as_str());
                                    if ui.selectable_label(active, &dev.name).clicked() {
                                        app.settings.audio.mic_device_id = Some(dev.id.clone());
                                        changed = true;
                                    }
                                }
                            });
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);

                    // Channel strips with volume, mute, and live VU meters
                    changed |= draw_mixer_strip(
                        ui,
                        "Sistema / Aplicativo",
                        &mut app.settings.audio.desktop_volume,
                        &mut app.settings.audio.desktop_muted,
                        snap.metrics.desktop_peak,
                    );
                    ui.add_space(8.0);
                    changed |= draw_mixer_strip(
                        ui,
                        "Microfone",
                        &mut app.settings.audio.mic_volume,
                        &mut app.settings.audio.mic_muted,
                        if app.settings.audio.mic_enabled {
                            snap.metrics.mic_peak
                        } else {
                            0.0
                        },
                    );
                    ui.add_space(8.0);

                    // Master strip (no mute, shows soft-limiter protection)
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Saída Master (Opus 48 kHz):").strong().size(12.5));
                        if ui
                            .add(
                                egui::Slider::new(&mut app.settings.audio.master_volume, 0.0..=1.5)
                                    .show_value(false),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        ui.label(format!("{}%", (app.settings.audio.master_volume * 100.0).round() as i32));
                    });
                    draw_vu_meter(ui, snap.metrics.master_peak, false, ui.available_width(), 12.0);

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Limiter anti-clipping ativo · amostras limitadas: {}",
                                snap.metrics.clipped_samples
                            ))
                            .size(11.0)
                            .color(Palette::MUTED_FG),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label("Bitrate Opus:");
                            egui::ComboBox::from_id_salt("opus-bps")
                                .width(92.0)
                                .selected_text(format!("{} kbps", app.settings.audio.opus_bitrate_kbps))
                                .show_ui(ui, |ui| {
                                    for kbps in [64u32, 96, 128, 160, 192] {
                                        if ui
                                            .selectable_value(
                                                &mut app.settings.audio.opus_bitrate_kbps,
                                                kbps,
                                                format!("{kbps} kbps"),
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    }
                                });
                        });
                    });
                });
            });
        });

    if changed {
        app.push_audio_settings();
    }
    if !open {
        app.active_modal = ActiveModal::None;
    }
}

fn draw_mixer_strip(
    ui: &mut egui::Ui,
    label: &str,
    volume: &mut f32,
    muted: &mut bool,
    peak: f32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).strong().size(12.5));
        if secondary_button(ui, if *muted { "Mudo" } else { "Ativo" }, *muted).clicked() {
            *muted = !*muted;
            changed = true;
        }
        if ui
            .add(egui::Slider::new(volume, 0.0..=2.0).show_value(false))
            .changed()
        {
            changed = true;
        }
        ui.label(format!("{}%", (*volume * 100.0).round() as i32));
    });
    draw_vu_meter(ui, peak, *muted, ui.available_width(), 10.0);
    changed
}
