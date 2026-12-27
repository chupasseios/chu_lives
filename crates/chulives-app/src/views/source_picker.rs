//! Native Windows monitor & window source picker modal (`@mriqbox/ui-kit` style + `#FF5100`).

use chulives_core::config::{AudioCaptureMode, QualityPreset, ResolutionPreset};
use chulives_transport::SessionCommand;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Sense, Stroke, StrokeKind};

use crate::app::{ActiveModal, ChulivesApp};
use crate::icons::{paint_icon, Icon};
use crate::theme::{
    family_semibold, text_bold, text_mono, text_regular, text_semibold, Palette, RADIUS_LG,
    RADIUS_MD,
};
use crate::ui_kit::{
    icon_button, mri_button, mri_text_input, segmented_tabs, show_mri_modal, ButtonVariant,
};

pub fn show_source_picker_modal(app: &mut ChulivesApp, ctx: &egui::Context, switching_live: bool) {
    let title = if switching_live {
        "Trocar Fonte ao Vivo"
    } else {
        "Compartilhar Tela ou Janela"
    };
    let subtitle = "Captura nativa Windows Graphics Capture + Direct3D 11";
    let mut should_close = false;
    let mut start_clicked = false;

    let keep_open = show_mri_modal(
        ctx,
        "source-picker-modal",
        640.0,
        if switching_live {
            Icon::MonitorUp
        } else {
            Icon::MonitorPlay
        },
        Palette::PRIMARY,
        Palette::PRIMARY_TINT_15,
        Palette::PRIMARY_BORDER_30,
        title,
        subtitle,
        |ui| {
            let w = ui.available_width();

            // Segmented tabs: Monitores vs Janelas + Refresh button
            ui.horizontal(|ui| {
                let mut tab = app.source_picker_tab;
                let mon_lbl = format!("Monitores ({})", app.monitors.len());
                let win_lbl = format!("Janelas ({})", app.windows.len());
                segmented_tabs(
                    ui,
                    &mut tab,
                    &[
                        (0usize, Some(Icon::Monitor), mon_lbl.as_str()),
                        (1usize, Some(Icon::AppWindow), win_lbl.as_str()),
                    ],
                    false,
                    30.0,
                );
                app.source_picker_tab = tab;

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::RefreshCw,
                        34.0,
                        ButtonVariant::Outline,
                        "Atualizar monitores e janelas",
                    )
                    .clicked()
                    {
                        app.refresh_capture_sources();
                    }
                });
            });

            ui.add_space(10.0);

            if app.source_picker_tab == 1 {
                mri_text_input(
                    ui,
                    &mut app.window_filter,
                    "Filtrar janelas por título ou executável...",
                    w,
                    34.0,
                    None,
                    false,
                    false,
                    false,
                );
                ui.add_space(8.0);
            }

            // Source list
            egui::ScrollArea::vertical()
                .id_salt("source-picker-scroll")
                .max_height(236.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if app.source_picker_tab == 0 {
                        for m in &app.monitors {
                            let src = m.to_source();
                            let selected = app.selected_source.as_ref() == Some(&src);
                            let meta = format!(
                                "{}×{} · DPI {}%{}",
                                m.width,
                                m.height,
                                m.dpi_percent,
                                if m.is_primary { " · Principal" } else { "" }
                            );
                            if render_source_item(
                                ui,
                                Icon::Monitor,
                                &m.name,
                                &meta,
                                selected,
                                false,
                            ) {
                                app.selected_source = Some(src);
                            }
                            ui.add_space(6.0);
                        }
                    } else {
                        let filter = app.window_filter.trim().to_ascii_lowercase();
                        for win in &app.windows {
                            if !filter.is_empty()
                                && !win.title.to_ascii_lowercase().contains(&filter)
                                && !win.exe_name.to_ascii_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            let src = win.to_source();
                            let selected = app.selected_source.as_ref() == Some(&src);
                            let meta = format!(
                                "{} (PID {}) · {}×{}{}",
                                win.exe_name,
                                win.pid,
                                win.width,
                                win.height,
                                if win.is_minimized {
                                    " · Minimizada"
                                } else {
                                    ""
                                }
                            );
                            if render_source_item(
                                ui,
                                Icon::AppWindow,
                                &win.title,
                                &meta,
                                selected,
                                win.is_minimized,
                            ) {
                                app.selected_source = Some(src);
                            }
                            ui.add_space(5.0);
                        }
                    }
                });

            ui.add_space(12.0);

            // Compact settings card inside picker
            egui::Frame::new()
                .fill(Palette::BG)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.label(text_bold("RESOLUÇÃO", 10.0, Palette::MUTED_FG));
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
                            }
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.label(text_bold("CADÊNCIA", 10.0, Palette::MUTED_FG));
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
                                26.0,
                                false,
                            )
                            .clicked()
                            {
                                app.settings.video.quality = q;
                                app.settings.video.fps_override = None;
                            }
                        }
                        ui.add_space(6.0);
                        ui.checkbox(&mut app.settings.video.capture_cursor, "Capturar cursor");
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.label(text_bold("ÁUDIO", 10.0, Palette::MUTED_FG));
                        for (mode, short) in [
                            (AudioCaptureMode::SingleApp, "Modo A · Só 1 App"),
                            (
                                AudioCaptureMode::SystemWithExclusions,
                                "Modo B · Sistema c/ Exclusões",
                            ),
                            (AudioCaptureMode::Off, "Sem Áudio"),
                        ] {
                            let active = app.settings.audio.mode == mode;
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
                                app.settings.audio.mode = mode;
                            }
                        }
                    });
                });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let has_sel = app.selected_source.is_some();
                    ui.add_enabled_ui(has_sel, |ui| {
                        if mri_button(
                            ui,
                            ButtonVariant::Primary,
                            Some(Icon::Play),
                            if switching_live {
                                "Trocar fonte agora"
                            } else {
                                "Iniciar transmissão"
                            },
                            None,
                            38.0,
                            false,
                        )
                        .clicked()
                        {
                            start_clicked = true;
                        }
                    });
                    if mri_button(
                        ui,
                        ButtonVariant::Ghost,
                        None,
                        "Cancelar",
                        None,
                        38.0,
                        false,
                    )
                    .clicked()
                    {
                        should_close = true;
                    }
                });
            });
        },
    );

    if start_clicked {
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
            app.hide_local_preview = false;
            app.active_modal = ActiveModal::None;
        }
    } else if !keep_open || should_close {
        app.active_modal = ActiveModal::None;
    }
}

fn render_source_item(
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    meta: &str,
    selected: bool,
    warn_meta: bool,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 54.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered();

    let bg = if selected {
        Palette::PRIMARY_TINT_10
    } else if hovered {
        Palette::ROW_HOVER
    } else {
        Palette::CARD_ELEVATED
    };
    let border = if selected {
        Palette::PRIMARY
    } else if hovered {
        Palette::BORDER_STRONG
    } else {
        Palette::BORDER
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_LG), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_LG),
        Stroke::new(if selected { 1.4_f32 } else { 1.0_f32 }, border),
        StrokeKind::Inside,
    );

    // Leading icon box
    let icon_r =
        egui::Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(32.0, 32.0));
    painter.rect_filled(
        icon_r,
        CornerRadius::same(RADIUS_MD),
        if selected {
            Palette::PRIMARY_TINT_20
        } else {
            Palette::BG
        },
    );
    paint_icon(
        painter,
        icon_r.center(),
        16.0,
        icon,
        if selected {
            Palette::PRIMARY
        } else {
            Palette::MUTED_FG
        },
    );

    // Title & meta
    let clean_title: String = title.chars().take(54).collect();
    let display_title = if title.chars().count() > 54 {
        format!("{clean_title}…")
    } else {
        clean_title
    };
    painter.text(
        pos2(rect.left() + 52.0, rect.top() + 18.0),
        Align2::LEFT_CENTER,
        display_title,
        FontId::new(13.0, family_semibold()),
        Palette::FG,
    );
    painter.text(
        pos2(rect.left() + 52.0, rect.top() + 36.0),
        Align2::LEFT_CENTER,
        meta,
        FontId::new(11.0, egui::FontFamily::Proportional),
        if warn_meta {
            Palette::AMBER
        } else {
            Palette::MUTED_FG
        },
    );

    // Right selected indicator
    if selected {
        let check_c = pos2(rect.right() - 22.0, rect.center().y);
        painter.circle_filled(check_c, 10.0, Palette::PRIMARY);
        paint_icon(painter, check_c, 11.0, Icon::Check, Palette::PRIMARY_FG);
    } else {
        let _ = (
            text_semibold("", 1.0, Color32::TRANSPARENT),
            text_mono("", 1.0, Color32::TRANSPARENT),
            text_regular("", 1.0, Color32::TRANSPARENT),
        );
    }

    resp.clicked()
}
