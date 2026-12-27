//! Audio Mixer & Per-App Exclusion modal (Modes A, B, and C) styled in `@mriqbox/ui-kit` + `#FF5100`.

use chulives_core::config::AudioCaptureMode;
use chulives_transport::SessionSnapshot;
use egui::{vec2, CornerRadius, Stroke};

use crate::app::{ActiveModal, ChulivesApp};
use crate::icons::Icon;
use crate::theme::{
    section_frame, text_bold, text_mono, text_regular, text_semibold, Palette, RADIUS_MD,
};
use crate::ui_kit::{
    draw_vu_meter, icon_button, mri_button, mri_text_input, segmented_tabs, show_mri_modal,
    ButtonVariant,
};

const QUICK_EXCLUSION_PRESETS: [(&str, &str); 5] = [
    ("Discord", "discord.exe"),
    ("Spotify", "spotify.exe"),
    ("Chrome", "chrome.exe"),
    ("Edge", "msedge.exe"),
    ("Firefox", "firefox.exe"),
];

pub fn show_audio_mixer_modal(app: &mut ChulivesApp, ctx: &egui::Context, snap: &SessionSnapshot) {
    let mut changed = false;

    let keep_open = show_mri_modal(
        ctx,
        "audio-mixer-modal",
        680.0,
        Icon::Sliders,
        Palette::PRIMARY,
        Palette::PRIMARY_TINT_15,
        Palette::PRIMARY_BORDER_30,
        "Mixer de Áudio & Exclusões",
        "WASAPI Process Loopback (Modos A, B e C) · mixagem 48 kHz em tempo real",
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("audio-mixer-scroll")
                .max_height(520.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    // Live routing banner when active
                    if snap.is_broadcasting {
                        egui::Frame::new()
                            .fill(Palette::PRIMARY_TINT_10)
                            .stroke(Stroke::new(1.0_f32, Palette::PRIMARY_BORDER_30))
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.label(text_semibold(
                                    format!("Roteamento ativo: {}", snap.metrics.audio_mode_detail),
                                    12.0,
                                    Palette::FG,
                                ));
                            });
                        ui.add_space(10.0);
                    }

                    // 1. Desktop / Application Audio Routing (Modes A / B / Off)
                    section_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(text_bold(
                                "ÁUDIO DO APLICATIVO / SISTEMA",
                                10.5,
                                Palette::PRIMARY,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(
                                        ui,
                                        Icon::RefreshCw,
                                        26.0,
                                        ButtonVariant::Ghost,
                                        "Atualizar lista de apps e dispositivos WASAPI",
                                    )
                                    .clicked()
                                    {
                                        app.refresh_audio_devices();
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);

                        if segmented_tabs(
                            ui,
                            &mut app.settings.audio.mode,
                            &[
                                (
                                    AudioCaptureMode::SingleApp,
                                    Some(Icon::AppWindow),
                                    "Modo A · Só 1 App",
                                ),
                                (
                                    AudioCaptureMode::SystemWithExclusions,
                                    Some(Icon::Volume2),
                                    "Modo B · Sistema c/ Exclusões",
                                ),
                                (AudioCaptureMode::Off, Some(Icon::VolumeX), "Sem Áudio"),
                            ],
                            true,
                            32.0,
                        ) {
                            changed = true;
                        }

                        ui.add_space(10.0);

                        match app.settings.audio.mode {
                            AudioCaptureMode::SingleApp => {
                                ui.label(text_regular(
                                    "Transmite exclusivamente o áudio do aplicativo selecionado, acompanhando processos filhos e irmãos (Electron, navegadores e jogos com launcher).",
                                    12.0,
                                    Palette::MUTED_FG,
                                ));
                                ui.add_space(8.0);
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
                                    ui.add_space(6.0);
                                    let current_label = app
                                        .settings
                                        .audio
                                        .target_app_exe
                                        .as_deref()
                                        .unwrap_or("Selecionar aplicativo...");
                                    egui::ComboBox::from_id_salt("mode-a-app")
                                        .width(380.0)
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
                                                        app.settings
                                                            .audio
                                                            .target_app_exe
                                                            .as_deref()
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
                                ui.label(text_regular(
                                    "Captura o áudio do sistema removendo os apps marcados APENAS da live. Eles continuam 100% audíveis para você no Windows (nunca silenciados).",
                                    12.0,
                                    Palette::MUTED_FG,
                                ));
                                ui.add_space(10.0);

                                ui.label(text_semibold(
                                    "Exclusões rápidas (clique para excluir da live):",
                                    11.5,
                                    Palette::FG,
                                ));
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    for (label, exe) in QUICK_EXCLUSION_PRESETS {
                                        let is_excl = app
                                            .settings
                                            .audio
                                            .excluded_apps
                                            .iter()
                                            .any(|e| e.eq_ignore_ascii_case(exe));
                                        if mri_button(
                                            ui,
                                            if is_excl {
                                                ButtonVariant::PrimarySoft
                                            } else {
                                                ButtonVariant::Outline
                                            },
                                            Some(if is_excl { Icon::X } else { Icon::Plus }),
                                            label,
                                            None,
                                            30.0,
                                            false,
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

                                if !app.audio_apps.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(text_semibold(
                                        "Aplicativos detectados com áudio no Windows:",
                                        11.5,
                                        Palette::MUTED_FG,
                                    ));
                                    ui.add_space(4.0);
                                    egui::Frame::new()
                                        .fill(Palette::BG)
                                        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                                        .corner_radius(CornerRadius::same(RADIUS_MD))
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("excl-apps-scroll")
                                                .max_height(104.0)
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    for info in &app.audio_apps {
                                                        let mut excluded = app
                                                            .settings
                                                            .audio
                                                            .excluded_apps
                                                            .iter()
                                                            .any(|e| {
                                                                e.eq_ignore_ascii_case(
                                                                    &info.exe_key,
                                                                )
                                                            });
                                                        let lbl = format!(
                                                            "{} ({}){}",
                                                            info.display_name,
                                                            info.exe_key,
                                                            if info.has_audio_session {
                                                                " · tocando"
                                                            } else {
                                                                ""
                                                            }
                                                        );
                                                        if ui.checkbox(&mut excluded, lbl).changed()
                                                        {
                                                            if excluded {
                                                                app.settings
                                                                    .audio
                                                                    .excluded_apps
                                                                    .push(info.exe_key.clone());
                                                            } else {
                                                                app.settings
                                                                    .audio
                                                                    .excluded_apps
                                                                    .retain(|e| {
                                                                        !e.eq_ignore_ascii_case(
                                                                            &info.exe_key,
                                                                        )
                                                                    });
                                                            }
                                                            changed = true;
                                                        }
                                                    }
                                                });
                                        });
                                }

                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let resp = mri_text_input(
                                        ui,
                                        &mut app.custom_exclude_input,
                                        "Outro executável (ex.: teams.exe)",
                                        260.0,
                                        32.0,
                                        None,
                                        true,
                                        false,
                                        false,
                                    );
                                    let enter = resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if enter
                                        || mri_button(
                                            ui,
                                            ButtonVariant::Secondary,
                                            Some(Icon::Plus),
                                            "Excluir app",
                                            None,
                                            32.0,
                                            false,
                                        )
                                        .clicked()
                                    {
                                        let val =
                                            app.custom_exclude_input.trim().to_ascii_lowercase();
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
                                    ui.add_space(6.0);
                                    ui.label(text_semibold(
                                        format!(
                                            "Excluídos da live: {}",
                                            app.settings.audio.excluded_apps.join(", ")
                                        ),
                                        11.5,
                                        Palette::PRIMARY,
                                    ));
                                }
                            }

                            AudioCaptureMode::Off => {
                                ui.label(text_regular(
                                    "Apenas o vídeo (e o microfone, se ativado abaixo) será transmitido.",
                                    12.0,
                                    Palette::MUTED_FG,
                                ));
                            }
                        }
                    });

                    ui.add_space(12.0);

                    // 2. Mode C: Devices & Real-Time Mixer
                    section_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(text_bold(
                            "MODO C · DISPOSITIVOS E MIXAGEM EM TEMPO REAL",
                            10.5,
                            Palette::PRIMARY,
                        ));
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            ui.label(text_semibold("Dispositivo de saída:", 12.0, Palette::FG));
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
                                            app.settings.audio.output_device_id =
                                                Some(dev.id.clone());
                                            changed = true;
                                        }
                                    }
                                });
                        });

                        ui.add_space(6.0);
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
                                .width(290.0)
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
                        let sep = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
                        ui.painter()
                            .rect_filled(sep, CornerRadius::ZERO, Palette::BORDER);
                        ui.add_space(10.0);

                        changed |= draw_mixer_strip(
                            ui,
                            Icon::Volume2,
                            Icon::VolumeX,
                            "Sistema / Aplicativo",
                            &mut app.settings.audio.desktop_volume,
                            &mut app.settings.audio.desktop_muted,
                            snap.metrics.desktop_peak,
                        );
                        ui.add_space(10.0);
                        changed |= draw_mixer_strip(
                            ui,
                            Icon::Mic,
                            Icon::MicOff,
                            "Microfone",
                            &mut app.settings.audio.mic_volume,
                            &mut app.settings.audio.mic_muted,
                            if app.settings.audio.mic_enabled {
                                snap.metrics.mic_peak
                            } else {
                                0.0
                            },
                        );
                        ui.add_space(10.0);

                        // Master strip
                        ui.horizontal(|ui| {
                            ui.label(text_semibold(
                                "Saída Master (Opus 48 kHz)",
                                12.0,
                                Palette::FG,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(text_mono(
                                        format!(
                                            "{}%",
                                            (app.settings.audio.master_volume * 100.0).round()
                                                as i32
                                        ),
                                        11.5,
                                        Palette::PRIMARY,
                                    ));
                                    if ui
                                        .add(
                                            egui::Slider::new(
                                                &mut app.settings.audio.master_volume,
                                                0.0..=1.5,
                                            )
                                            .show_value(false),
                                        )
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                },
                            );
                        });
                        draw_vu_meter(
                            ui,
                            snap.metrics.master_peak,
                            false,
                            ui.available_width(),
                            10.0,
                        );

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(text_regular(
                                format!(
                                    "Limiter anti-clipping ativo · amostras limitadas: {}",
                                    snap.metrics.clipped_samples
                                ),
                                11.0,
                                Palette::MUTED_FG,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    for kbps in [192u32, 160, 128, 96, 64] {
                                        let active = app.settings.audio.opus_bitrate_kbps == kbps;
                                        if mri_button(
                                            ui,
                                            if active {
                                                ButtonVariant::PrimarySoft
                                            } else {
                                                ButtonVariant::Outline
                                            },
                                            None,
                                            &format!("{kbps}k"),
                                            None,
                                            24.0,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            app.settings.audio.opus_bitrate_kbps = kbps;
                                            changed = true;
                                        }
                                    }
                                    ui.label(text_regular("Opus:", 11.0, Palette::MUTED_FG));
                                },
                            );
                        });
                    });
                });
        },
    );

    if changed {
        app.push_audio_settings();
    }
    if !keep_open {
        app.active_modal = ActiveModal::None;
    }
}

fn draw_mixer_strip(
    ui: &mut egui::Ui,
    active_icon: Icon,
    muted_icon: Icon,
    label: &str,
    volume: &mut f32,
    muted: &mut bool,
    peak: f32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if icon_button(
            ui,
            if *muted { muted_icon } else { active_icon },
            28.0,
            if *muted {
                ButtonVariant::DestructiveSoft
            } else {
                ButtonVariant::Secondary
            },
            if *muted {
                "Desmutar fonte"
            } else {
                "Mutar fonte"
            },
        )
        .clicked()
        {
            *muted = !*muted;
            changed = true;
        }
        ui.label(text_semibold(label, 12.0, Palette::FG));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(text_mono(
                format!("{}%", (*volume * 100.0).round() as i32),
                11.5,
                if *muted {
                    Palette::MUTED_FG
                } else {
                    Palette::FG
                },
            ));
            if ui
                .add(egui::Slider::new(volume, 0.0..=2.0).show_value(false))
                .changed()
            {
                changed = true;
            }
        });
    });
    draw_vu_meter(ui, peak, *muted, ui.available_width(), 9.0);
    changed
}
