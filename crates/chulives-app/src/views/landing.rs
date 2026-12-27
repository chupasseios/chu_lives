//! Landing view faithfully matching `screen-share/web/src/pages/LandingPage.tsx`
//! and `PinModal.tsx` with CHULIVES `#FF5100` visual identity and Saira typography.

use std::time::Instant;

use chulives_core::metrics::StreamLifecycleState;
use chulives_core::protocol::{format_room_code, is_complete_room_code, MAX_NICKNAME};
use chulives_core::APP_NAME;
use chulives_transport::SessionSnapshot;
use chulives_updater::UpdateState;
use egui::{vec2, CornerRadius, Sense, Stroke, StrokeKind};

use crate::app::{ActiveModal, ChulivesApp, LandingTab, SettingsTab};
use crate::icons::{draw_icon, paint_icon, Icon};
use crate::theme::{
    card_frame, text_bold, text_extrabold, text_mono, text_regular, text_semibold, Palette,
    RADIUS_LG, RADIUS_MD,
};
use crate::ui_kit::{
    badge_pill, draw_avatar, icon_button, mri_button, mri_text_input, segmented_tabs,
    show_mri_modal, ButtonVariant,
};

pub fn show_landing_view(
    app: &mut ChulivesApp,
    ctx: &egui::Context,
    snap: &SessionSnapshot,
    upd_state: &UpdateState,
) {
    let busy = snap.metrics.state == StreamLifecycleState::Preparing;

    // Subtle minimal top utility bar (desktop app chrome: logo, version, update status, Settings)
    egui::TopBottomPanel::top("landing-topbar")
        .exact_height(54.0)
        .frame(
            egui::Frame::new()
                .fill(Palette::BG)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER_SUBTLE))
                .inner_margin(egui::Margin::symmetric(24, 10)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if let Some(ref tex) = app.logo_texture {
                    ui.image((tex.id(), vec2(26.0, 26.0)));
                }
                ui.add_space(4.0);
                ui.label(text_extrabold(APP_NAME, 15.0, Palette::FG));
                badge_pill(
                    ui,
                    None,
                    None,
                    &format!("v{}", chulives_core::APP_VERSION),
                    Palette::MUTED_FG,
                    Palette::CARD,
                    Palette::BORDER,
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Settings,
                        34.0,
                        ButtonVariant::Outline,
                        "Configurações e atualizações",
                    )
                    .clicked()
                    {
                        app.active_modal = ActiveModal::Settings;
                    }

                    if mri_button(
                        ui,
                        ButtonVariant::Secondary,
                        Some(Icon::MonitorPlay),
                        "Estúdio Local",
                        None,
                        34.0,
                        false,
                    )
                    .on_hover_text(
                        "Testar captura, prévia GPU e mixer de áudio sem entrar numa sala",
                    )
                    .clicked()
                    {
                        app.studio_mode = true;
                        app.refresh_capture_sources();
                        app.refresh_audio_devices();
                    }

                    match upd_state {
                        UpdateState::Available { manifest } => {
                            if mri_button(
                                ui,
                                ButtonVariant::PrimarySoft,
                                Some(Icon::Download),
                                &format!("v{} disponível", manifest.version),
                                None,
                                32.0,
                                false,
                            )
                            .clicked()
                            {
                                app.settings_tab = SettingsTab::Updates;
                                app.active_modal = ActiveModal::Settings;
                            }
                        }
                        UpdateState::Checking => {
                            badge_pill(
                                ui,
                                None,
                                Some(Palette::AMBER),
                                "Verificando atualizações...",
                                Palette::MUTED_FG,
                                Palette::CARD,
                                Palette::BORDER,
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
                .inner_margin(egui::Margin::symmetric(36, 24)),
        )
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let two_col = avail.x >= 900.0;

            egui::ScrollArea::vertical().show(ui, |ui| {
                let container_w = avail.x.min(1100.0);
                let left_pad = ((avail.x - container_w) * 0.5).max(0.0);
                let top_pad = if two_col {
                    ((avail.y - 520.0) * 0.42).max(12.0)
                } else {
                    12.0
                };

                ui.add_space(top_pad);
                ui.horizontal_top(|ui| {
                    if left_pad > 0.0 {
                        ui.add_space(left_pad);
                    }

                    if two_col {
                        let card_w = 436.0_f32;
                        let gap = 52.0_f32;
                        let hero_w = (container_w - card_w - gap).max(340.0);

                        ui.vertical(|ui| {
                            ui.set_width(hero_w);
                            ui.add_space(16.0);
                            render_hero_column(app, ui);
                        });
                        ui.add_space(gap);
                        ui.vertical(|ui| {
                            ui.set_width(card_w);
                            render_form_card(app, ui, snap, busy, card_w);
                        });
                    } else {
                        let col_w = container_w.min(520.0);
                        ui.vertical(|ui| {
                            ui.set_width(col_w);
                            render_hero_column(app, ui);
                            ui.add_space(24.0);
                            render_form_card(app, ui, snap, busy, col_w);
                        });
                    }
                });
            });
        });
}

fn render_hero_column(app: &ChulivesApp, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        // Exact brand eyebrow from LandingPage.tsx:
        // <span class="h-4 w-1 rounded-full bg-primary" /> <span>CHULIVES</span> <span>screen share</span>
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (rect, _) = ui.allocate_exact_size(vec2(4.0, 18.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(2), Palette::PRIMARY);
            ui.label(text_bold("CHULIVES", 13.5, Palette::FG));
            ui.label(text_regular("screen share", 13.5, Palette::MUTED_FG));
        });

        ui.add_space(20.0);

        // Hero headline in Saira ExtraBold matching LandingPage.tsx (text-5xl font-extrabold leading-tight)
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = -4.0;
            match app.landing_tab {
                LandingTab::Quick => {
                    ui.label(text_extrabold("Sua tela, ao vivo,", 46.0, Palette::FG));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(text_extrabold("direto para a", 46.0, Palette::FG));
                        ui.label(text_extrabold("sala.", 46.0, Palette::PRIMARY));
                    });
                }
                LandingTab::Studio => {
                    ui.label(text_extrabold("Seu estúdio,", 46.0, Palette::FG));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(text_extrabold("pronto para", 46.0, Palette::FG));
                        ui.label(text_extrabold("transmitir.", 46.0, Palette::PRIMARY));
                    });
                }
            }
        });

        ui.add_space(18.0);

        let desc = match app.landing_tab {
            LandingTab::Quick => {
                "Crie uma sala em um clique, mande o link e transmita em baixa latência com captura nativa Windows e áudio isolado por aplicativo."
            }
            LandingTab::Studio => {
                "Configure o servidor de sinalização ou abra o Estúdio Local para testar captura WGC/D3D11, encoder GPU e exclusões de áudio antes da live."
            }
        };
        ui.label(text_regular(desc, 14.5, Palette::MUTED_FG));

        ui.add_space(24.0);

        // 3 Feature rows matching LandingPage.tsx's `<Feature icon={...}>`
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            render_feature_row(
                ui,
                Icon::Zap,
                "Sala instantânea, entra por código ou link",
            );
            render_feature_row(
                ui,
                Icon::Sliders,
                "Áudio só do jogo/app ou sistema excluindo Discord sem mutar no Windows",
            );
            render_feature_row(
                ui,
                Icon::ShieldCheck,
                "Captura GPU Direct3D 11 + encoder por hardware NVENC / QSV / AMF",
            );
        });

        ui.add_space(24.0);

        // Subtle compact detected environment badges (Windows + HW encoder + WASAPI loopback)
        let hw_enc = app
            .available_encoders
            .iter()
            .find(|e| e.is_hardware)
            .map(|e| e.name.as_str())
            .unwrap_or("OpenH264 CPU");
        let loopback_ok = app.win_ver.supports_process_loopback();

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            badge_pill(
                ui,
                Some(Icon::Cpu),
                None,
                hw_enc,
                Palette::ZINC_300,
                Palette::CARD,
                Palette::BORDER,
            );
            badge_pill(
                ui,
                None,
                Some(if loopback_ok {
                    Palette::EMERALD
                } else {
                    Palette::AMBER
                }),
                if loopback_ok {
                    "WASAPI por processo OK"
                } else {
                    "Requer Win10 20348+"
                },
                if loopback_ok {
                    Palette::EMERALD
                } else {
                    Palette::AMBER
                },
                if loopback_ok {
                    Palette::EMERALD_SOFT
                } else {
                    Palette::AMBER_SOFT
                },
                if loopback_ok {
                    Palette::EMERALD_BORDER
                } else {
                    Palette::AMBER_BORDER
                },
            );
        });
    });
}

fn render_feature_row(ui: &mut egui::Ui, icon: Icon, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), Palette::CARD);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, Palette::BORDER),
            StrokeKind::Inside,
        );
        paint_icon(ui.painter(), rect.center(), 14.5, icon, Palette::PRIMARY);
        ui.label(text_regular(text, 13.5, Palette::MUTED_FG));
    });
}

fn render_form_card(
    app: &mut ChulivesApp,
    ui: &mut egui::Ui,
    snap: &SessionSnapshot,
    busy: bool,
    card_w: f32,
) {
    card_frame().show(ui, |ui| {
        let inner_w = (card_w - 44.0).max(280.0);
        ui.set_width(inner_w);

        // Avatar + Nickname row — exact layout from LandingPage.tsx
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;

            ui.vertical(|ui| {
                ui.add_space(18.0);
                let nick = app.settings.nickname.trim();
                draw_avatar(
                    ui,
                    if nick.is_empty() { "?" } else { nick },
                    48.0,
                    false,
                    Some((Palette::PRIMARY, Palette::CARD)),
                );
            });

            let field_w = (inner_w - 64.0).max(180.0);
            ui.vertical(|ui| {
                ui.set_width(field_w);
                ui.spacing_mut().item_spacing.y = 5.0;

                ui.horizontal(|ui| {
                    ui.label(text_semibold("Seu nome", 12.5, Palette::FG));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(text_mono(
                            format!("{}/{}", app.settings.nickname.chars().count(), MAX_NICKNAME),
                            10.5,
                            Palette::MUTED_FG,
                        ));
                    });
                });

                let invalid = app.name_missing_warn && app.settings.nickname.trim().is_empty();
                let nick_resp = mri_text_input(
                    ui,
                    &mut app.settings.nickname,
                    "Como querem te chamar?",
                    field_w,
                    38.0,
                    Some(MAX_NICKNAME),
                    false,
                    false,
                    invalid,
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

                if invalid {
                    ui.label(text_semibold(
                        "Coloque seu nome pra continuar.",
                        11.5,
                        Palette::DESTRUCTIVE,
                    ));
                } else {
                    ui.label(text_regular(
                        "É assim que você aparece pra sala.",
                        11.5,
                        Palette::MUTED_FG,
                    ));
                }
            });
        });

        ui.add_space(18.0);

        // Segmented tabs matching LandingPage.tsx (`Sala Rápida` | `Servidor & Estúdio`)
        segmented_tabs(
            ui,
            &mut app.landing_tab,
            &[
                (LandingTab::Quick, Some(Icon::Zap), "Sala Rápida"),
                (
                    LandingTab::Studio,
                    Some(Icon::Sliders),
                    "Servidor & Estúdio",
                ),
            ],
            true,
            34.0,
        );

        ui.add_space(18.0);

        match app.landing_tab {
            LandingTab::Quick => {
                // Primary CTA button: `+ Criar sala instantânea`
                ui.add_enabled_ui(!busy, |ui| {
                    let create_resp = mri_button(
                        ui,
                        ButtonVariant::Primary,
                        Some(Icon::Plus),
                        if busy {
                            "Conectando..."
                        } else {
                            "Criar sala instantânea"
                        },
                        None,
                        44.0,
                        true,
                    );
                    if create_resp.clicked() {
                        app.start_create_room();
                    }
                });

                ui.add_space(5.0);
                ui.vertical_centered(|ui| {
                    ui.label(text_regular(
                        "Sala temporária, com link pra mandar pros outros",
                        11.5,
                        Palette::MUTED_FG,
                    ));
                });

                ui.add_space(16.0);

                // Divider `─── OU ENTRAR NUMA SALA ───`
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 14.0;
                    let text_g = ui.painter().layout_no_wrap(
                        "OU ENTRAR NUMA SALA".to_owned(),
                        egui::FontId::new(10.0, crate::theme::family_semibold()),
                        Palette::MUTED_FG,
                    );
                    let side_w = ((inner_w - text_g.size().x - 24.0) * 0.5).max(20.0);
                    let (l_rect, _) = ui.allocate_exact_size(vec2(side_w, 14.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            egui::pos2(l_rect.left(), l_rect.center().y),
                            egui::pos2(l_rect.right(), l_rect.center().y),
                        ],
                        Stroke::new(1.0_f32, Palette::BORDER),
                    );
                    ui.label(text_semibold(
                        "OU ENTRAR NUMA SALA",
                        10.0,
                        Palette::MUTED_FG,
                    ));
                    let (r_rect, _) = ui.allocate_exact_size(vec2(side_w, 14.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            egui::pos2(r_rect.left(), r_rect.center().y),
                            egui::pos2(r_rect.right(), r_rect.center().y),
                        ],
                        Stroke::new(1.0_f32, Palette::BORDER),
                    );
                });

                ui.add_space(14.0);

                // Room code input + Outline `Entrar ->` button (flush right alignment)
                ui.label(text_semibold("Código da sala", 12.5, Palette::FG));
                ui.add_space(4.0);

                let btn_w = 96.0;
                let input_w = (inner_w - btn_w - 8.0).max(140.0);
                let mut enter_hit = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let code_resp = mri_text_input(
                        ui,
                        &mut app.room_code_input,
                        "XXXX-XXXX",
                        input_w,
                        38.0,
                        Some(40),
                        true,
                        false,
                        false,
                    );
                    if code_resp.changed() {
                        let formatted = format_room_code(&app.room_code_input);
                        if formatted != app.room_code_input && is_complete_room_code(&formatted) {
                            app.room_code_input = formatted;
                        }
                    }
                    enter_hit =
                        code_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    let can_join = !busy && is_complete_room_code(&app.room_code_input);
                    ui.allocate_ui(vec2(btn_w, 38.0), |ui| {
                        ui.add_enabled_ui(can_join, |ui| {
                            if mri_button(
                                ui,
                                ButtonVariant::Outline,
                                None,
                                "Entrar",
                                Some(Icon::ArrowRight),
                                38.0,
                                true,
                            )
                            .clicked()
                            {
                                let code = app.room_code_input.clone();
                                app.start_join_room(&code, None);
                            }
                        });
                    });
                });

                if enter_hit && !busy && is_complete_room_code(&app.room_code_input) {
                    let code = app.room_code_input.clone();
                    app.start_join_room(&code, None);
                }

                ui.add_space(5.0);
                ui.label(text_regular(
                    "Pode colar o link que te mandaram ou o slug de uma sala fixa.",
                    11.5,
                    Palette::MUTED_FG,
                ));
            }
            LandingTab::Studio => {
                ui.label(text_semibold("Servidor de sinalização", 12.5, Palette::FG));
                ui.add_space(4.0);
                if mri_text_input(
                    ui,
                    &mut app.settings.server_url,
                    "https://live.chupasseios.com ou http://127.0.0.1:8787",
                    inner_w,
                    38.0,
                    None,
                    true,
                    false,
                    false,
                )
                .changed()
                {
                    app.save_settings();
                }
                ui.add_space(4.0);
                ui.label(text_regular(
                    "Compatível com qualquer servidor screen-share (Mesh P2P ou Cloudflare SFU).",
                    11.5,
                    Palette::MUTED_FG,
                ));

                ui.add_space(16.0);
                if mri_button(
                    ui,
                    ButtonVariant::PrimarySoft,
                    Some(Icon::MonitorPlay),
                    "Abrir Estúdio Local (sem sala)",
                    Some(Icon::ArrowRight),
                    42.0,
                    true,
                )
                .clicked()
                {
                    app.studio_mode = true;
                    app.refresh_capture_sources();
                    app.refresh_audio_devices();
                }
                ui.add_space(5.0);
                ui.vertical_centered(|ui| {
                    ui.label(text_regular(
                        "Teste captura WGC, encoder GPU e exclusões do Discord offline",
                        11.5,
                        Palette::MUTED_FG,
                    ));
                });
            }
        }

        // Error banner matching `border-destructive/40 bg-destructive/10 text-destructive`
        if let Some(err) = app.banner_error.as_ref().or(snap.last_error.as_ref()) {
            ui.add_space(14.0);
            egui::Frame::new()
                .fill(Palette::DESTRUCTIVE_SOFT)
                .stroke(Stroke::new(1.0_f32, Palette::DESTRUCTIVE_BORDER))
                .corner_radius(CornerRadius::same(RADIUS_MD))
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.label(text_regular(err, 12.5, Palette::DESTRUCTIVE));
                });
        }

        // Forget saved PINs & last room code footer matching LandingPage.tsx
        let has_saved = !app.settings.last_room_code.is_empty()
            || app.secrets.as_ref().map(|s| !s.is_empty()).unwrap_or(false);
        let just_forgot = app.device_forgotten_at.is_some();
        if has_saved || just_forgot {
            ui.add_space(16.0);
            let sep = ui.allocate_space(vec2(inner_w, 1.0)).1;
            ui.painter()
                .rect_filled(sep, CornerRadius::ZERO, Palette::BORDER_SUBTLE);
            ui.add_space(10.0);

            ui.vertical_centered(|ui| {
                let (ic, txt, col) = if just_forgot {
                    (Icon::Check, "Dispositivo esquecido", Palette::PRIMARY)
                } else {
                    (
                        Icon::Trash2,
                        "Esquecer PINs e último código salvos neste computador",
                        Palette::MUTED_FG,
                    )
                };
                let resp = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        draw_icon(ui, 12.0, ic, col);
                        ui.label(text_regular(txt, 11.5, col));
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() && !just_forgot {
                    if let Some(ref mut sec) = app.secrets {
                        let _ = sec.clear_all();
                    }
                    app.settings.last_room_code.clear();
                    app.room_code_input.clear();
                    app.save_settings();
                    app.device_forgotten_at = Some(Instant::now());
                }
            });
        }
    });
}

/// Exact desktop counterpart of `screen-share/web/src/components/PinModal.tsx`.
pub fn show_pin_modal(app: &mut ChulivesApp, ctx: &egui::Context) {
    let subtitle = format!("Código: {}", app.pin_modal_code);
    let mut should_submit = false;
    let mut close_clicked = false;

    let keep_open = show_mri_modal(
        ctx,
        "pin-modal",
        420.0,
        Icon::Lock,
        Palette::AMBER,
        Palette::AMBER_SOFT,
        Palette::AMBER_BORDER,
        "Sala Protegida",
        &subtitle,
        |ui| {
            let w = ui.available_width();
            ui.label(text_regular(
                "Esta sala exige um PIN de acesso definido pelo criador para autorizar sua entrada.",
                12.5,
                Palette::MUTED_FG,
            ));

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                draw_icon(ui, 12.0, Icon::KeyRound, Palette::AMBER);
                ui.label(text_semibold("PIN DA SALA", 10.5, Palette::MUTED_FG));
            });
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                let input_w = (w - 42.0).max(200.0);
                let resp = mri_text_input(
                    ui,
                    &mut app.pin_modal_input,
                    "Digite a senha de 4 a 12 dígitos",
                    input_w,
                    38.0,
                    Some(12),
                    false,
                    !app.pin_show_password,
                    app.pin_modal_error.is_some(),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    should_submit = true;
                }
                if icon_button(
                    ui,
                    if app.pin_show_password {
                        Icon::EyeOff
                    } else {
                        Icon::Eye
                    },
                    38.0,
                    ButtonVariant::Outline,
                    if app.pin_show_password {
                        "Ocultar PIN"
                    } else {
                        "Mostrar PIN"
                    },
                )
                .clicked()
                {
                    app.pin_show_password = !app.pin_show_password;
                }
            });

            ui.add_space(12.0);
            // Remember box with Windows DPAPI encryption callout
            egui::Frame::new()
                .fill(Palette::BG)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER))
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut app.pin_modal_remember, "");
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(text_semibold(
                                "Lembrar PIN neste computador",
                                12.0,
                                Palette::FG,
                            ));
                            ui.label(text_regular(
                                "Armazenado de forma criptografada com Windows DPAPI.",
                                11.0,
                                Palette::MUTED_FG,
                            ));
                        });
                    });
                });

            if let Some(ref err) = app.pin_modal_error {
                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(Palette::DESTRUCTIVE_SOFT)
                    .stroke(Stroke::new(1.0_f32, Palette::DESTRUCTIVE_BORDER))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.label(text_regular(err, 12.0, Palette::DESTRUCTIVE));
                    });
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let half = (w - 8.0) * 0.5;
                ui.allocate_ui(vec2(half, 38.0), |ui| {
                    if mri_button(ui, ButtonVariant::Ghost, None, "Cancelar", None, 38.0, true)
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
                ui.allocate_ui(vec2(half, 38.0), |ui| {
                    ui.add_enabled_ui(!app.pin_modal_input.trim().is_empty(), |ui| {
                        if mri_button(
                            ui,
                            ButtonVariant::Amber,
                            None,
                            "Entrar na Sala",
                            Some(Icon::ArrowRight),
                            38.0,
                            true,
                        )
                        .clicked()
                        {
                            should_submit = true;
                        }
                    });
                });
            });
        },
    );

    if should_submit && !app.pin_modal_input.trim().is_empty() {
        let pin = app.pin_modal_input.trim().to_string();
        let code = app.pin_modal_code.clone();
        if app.pin_modal_remember {
            if let Some(ref mut sec) = app.secrets {
                let _ = sec.set_room_pin(&code, &pin);
            }
        }
        app.active_modal = ActiveModal::None;
        app.start_join_room(&code, Some(pin));
    } else if !keep_open || close_clicked {
        app.active_modal = ActiveModal::None;
    }
}
