//! Landing view faithfully adapted from `screen-share/web/src/pages/LandingPage.tsx`
//! to desktop with CHULIVES `#FF5100` visual identity.

use chulives_core::metrics::StreamLifecycleState;
use chulives_core::protocol::{format_room_code, is_complete_room_code, MAX_NICKNAME};
use chulives_core::APP_NAME;
use chulives_transport::SessionSnapshot;
use chulives_updater::UpdateState;
use egui::{CornerRadius, RichText, Stroke};

use crate::app::{ActiveModal, ChulivesApp};
use crate::theme::{card_frame, primary_button, secondary_button, status_pill, Palette};

pub fn show_landing_view(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    let busy = snap.metrics.state == StreamLifecycleState::Preparing;

    egui::TopBottomPanel::top("landing-topbar")
        .frame(
            egui::Frame::new()
                .fill(Palette::BG)
                .inner_margin(egui::Margin::symmetric(24, 14)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(ref tex) = app.logo_texture {
                    ui.image((tex.id(), egui::vec2(28.0, 28.0)));
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(APP_NAME)
                        .strong()
                        .size(16.0)
                        .color(Palette::FG),
                );
                ui.label(
                    RichText::new(format!("v{}", chulives_core::APP_VERSION))
                        .size(11.5)
                        .color(Palette::MUTED_FG),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_button(ui, "Configurações", false).clicked() {
                        app.active_modal = ActiveModal::Settings;
                    }
                    if secondary_button(ui, "Estúdio Local", false).clicked() {
                        app.studio_mode = true;
                        app.refresh_capture_sources();
                        app.refresh_audio_devices();
                    }
                    match upd_state {
                        UpdateState::Available { manifest } => {
                            status_pill(
                                ui,
                                &format!("Atualização v{}", manifest.version),
                                Palette::PRIMARY,
                                Palette::PRIMARY_SOFT,
                            );
                        }
                        UpdateState::Checking => {
                            status_pill(
                                ui,
                                "Verificando atualizações...",
                                Palette::MUTED_FG,
                                Palette::ELEVATED,
                            );
                        }
                        _ => {}
                    }
                });
            });
        });

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(Palette::BG)
                .inner_margin(egui::Margin::same(32)),
        )
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let two_col = avail.x >= 840.0;

            ui.vertical_centered(|ui| {
                ui.set_max_width(1060.0);
                let top_pad = ((avail.y - 460.0) * 0.35).max(8.0);
                ui.add_space(top_pad);

                if two_col {
                    ui.columns(2, |cols| {
                        render_hero_column(app, &mut cols[0]);
                        render_form_column(app, &mut cols[1], snap, busy);
                    });
                } else {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_hero_column(app, ui);
                        ui.add_space(20.0);
                        render_form_column(app, ui, snap, busy);
                    });
                }
            });
        });
}

fn render_hero_column(app: &mut ChulivesApp, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        ui.set_max_width(480.0);

        // Brand bar matching reference `<span class="h-4 w-1 rounded-full bg-primary" />`
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(4.0, 18.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), Palette::PRIMARY);
            ui.label(
                RichText::new(APP_NAME)
                    .strong()
                    .size(14.0)
                    .color(Palette::FG),
            );
            ui.label(
                RichText::new("desktop screen share")
                    .size(13.0)
                    .color(Palette::MUTED_FG),
            );
        });

        ui.add_space(18.0);
        ui.label(
            RichText::new("Sua tela, ao vivo,")
                .strong()
                .size(40.0)
                .color(Palette::FG),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new("direto para a")
                    .strong()
                    .size(40.0)
                    .color(Palette::FG),
            );
            ui.label(
                RichText::new("sala.")
                    .strong()
                    .size(40.0)
                    .color(Palette::PRIMARY),
            );
        });

        ui.add_space(14.0);
        ui.label(
            RichText::new(
                "Captura nativa Direct3D 11 + WGC, áudio isolado por aplicativo ou exclusão do Discord sem silenciar no Windows, e codificação por hardware.",
            )
            .size(14.0)
            .color(Palette::MUTED_FG),
        );

        ui.add_space(24.0);
        // Hardware & OS readiness summary card
        egui::Frame::new()
            .fill(Palette::CARD)
            .stroke(Stroke::new(1.0_f32, Palette::BORDER))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("AMBIENTE DETECTADO")
                        .size(10.5)
                        .strong()
                        .color(Palette::MUTED_FG),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Sistema: {}", app.win_ver.display_name()))
                        .size(12.5)
                        .color(Palette::FG),
                );
                let hw_enc = app
                    .available_encoders
                    .iter()
                    .find(|e| e.is_hardware)
                    .map(|e| e.name.as_str())
                    .unwrap_or("Software (OpenH264 CPU)");
                ui.label(
                    RichText::new(format!("Codificador H.264: {hw_enc}"))
                        .size(12.5)
                        .color(Palette::FG),
                );
                let proc_audio = if app.win_ver.supports_process_loopback() {
                    "Suportado (WASAPI Process Loopback)"
                } else {
                    "Limitado (requer Windows 10 build 20348+ / Windows 11)"
                };
                ui.label(
                    RichText::new(format!("Áudio por aplicativo / exclusões: {proc_audio}"))
                        .size(12.5)
                        .color(if app.win_ver.supports_process_loopback() {
                            Palette::CONNECTED
                        } else {
                            Palette::WARNING
                        }),
                );
            });
    });
}

fn render_form_column(
    app: &mut ChulivesApp,
    ui: &mut egui::Ui,
    snap: &SessionSnapshot,
    busy: bool,
) {
    card_frame().show(ui, |ui| {
        ui.set_min_width(360.0);

        // Nickname field
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Seu nome")
                    .strong()
                    .size(12.5)
                    .color(Palette::FG),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}/{}",
                        app.settings.nickname.chars().count(),
                        MAX_NICKNAME
                    ))
                    .size(11.0)
                    .color(Palette::MUTED_FG),
                );
            });
        });

        let nick_resp = ui.add_sized(
            [ui.available_width(), 36.0],
            egui::TextEdit::singleline(&mut app.settings.nickname)
                .char_limit(MAX_NICKNAME)
                .hint_text("Como querem te chamar?"),
        );
        if nick_resp.changed() && !app.settings.nickname.trim().is_empty() {
            app.name_missing_warn = false;
        }
        if nick_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if is_complete_room_code(&app.room_code_input) {
                let code = app.room_code_input.clone();
                app.start_join_room(&code, None);
            } else {
                app.start_create_room();
            }
        }

        if app.name_missing_warn {
            ui.label(
                RichText::new("Coloque seu nome para continuar.")
                    .size(11.5)
                    .color(Palette::DESTRUCTIVE),
            );
        } else {
            ui.label(
                RichText::new("É assim que você aparece para a sala.")
                    .size(11.5)
                    .color(Palette::MUTED_FG),
            );
        }

        ui.add_space(12.0);
        // Server URL selector
        ui.label(
            RichText::new("Servidor de sinalização")
                .size(11.5)
                .color(Palette::MUTED_FG),
        );
        ui.add_sized(
            [ui.available_width(), 32.0],
            egui::TextEdit::singleline(&mut app.settings.server_url)
                .hint_text("https://live.chupasseios.com ou http://127.0.0.1:8787"),
        );

        ui.add_space(14.0);
        ui.add_enabled_ui(!busy, |ui| {
            let create_btn = ui
                .allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 40.0),
                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        primary_button(
                            ui,
                            if busy {
                                "Conectando..."
                            } else {
                                "Criar nova sala"
                            },
                        )
                    },
                )
                .inner;
            if create_btn.clicked() {
                app.start_create_room();
            }
        });

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(10.0);

        ui.label(
            RichText::new("Entrar em uma sala existente")
                .strong()
                .size(12.5)
                .color(Palette::FG),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 96.0).max(160.0);
            let code_resp = ui.add_sized(
                [w, 36.0],
                egui::TextEdit::singleline(&mut app.room_code_input)
                    .hint_text("XXXX-XXXX, link ou nome fixo"),
            );
            if code_resp.changed() {
                let formatted = format_room_code(&app.room_code_input);
                if formatted != app.room_code_input && is_complete_room_code(&formatted) {
                    app.room_code_input = formatted;
                }
            }

            let can_join = !busy && is_complete_room_code(&app.room_code_input);
            let enter_hit = code_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_enabled_ui(can_join, |ui| {
                if secondary_button(ui, "Entrar", can_join).clicked() || (can_join && enter_hit) {
                    let code = app.room_code_input.clone();
                    app.start_join_room(&code, None);
                }
            });
        });

        if let Some(err) = app.banner_error.as_ref().or(snap.last_error.as_ref()) {
            ui.add_space(12.0);
            egui::Frame::new()
                .fill(Palette::DESTRUCTIVE_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::DESTRUCTIVE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new(err).color(Palette::FG).size(12.0));
                });
        }
    });
}

pub fn show_pin_modal(app: &mut ChulivesApp, ctx: &egui::Context) {
    let mut open = true;
    egui::Window::new("Sala protegida por PIN")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(egui::vec2(360.0, 210.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!("Informe o PIN da sala {}", app.pin_modal_code))
                    .color(Palette::MUTED_FG),
            );
            ui.add_space(8.0);
            let resp = ui.add_sized(
                [ui.available_width(), 34.0],
                egui::TextEdit::singleline(&mut app.pin_modal_input)
                    .password(true)
                    .hint_text("PIN da sala (4 a 12 caracteres)"),
            );
            ui.checkbox(
                &mut app.pin_modal_remember,
                "Lembrar PIN neste computador (criptografado via Windows DPAPI)",
            );

            if let Some(ref err) = app.pin_modal_error {
                ui.label(RichText::new(err).color(Palette::DESTRUCTIVE).size(12.0));
            }

            ui.add_space(10.0);
            let submit = (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                || primary_button(ui, "Entrar com PIN").clicked();
            if submit && !app.pin_modal_input.trim().is_empty() {
                let pin = app.pin_modal_input.trim().to_string();
                let code = app.pin_modal_code.clone();
                if app.pin_modal_remember {
                    if let Some(ref mut sec) = app.secrets {
                        let _ = sec.set_room_pin(&code, &pin);
                    }
                }
                app.active_modal = ActiveModal::None;
                app.start_join_room(&code, Some(pin));
            }
        });
    if !open {
        app.active_modal = ActiveModal::None;
    }
}
