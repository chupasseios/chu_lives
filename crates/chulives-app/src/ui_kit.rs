//! Reusable `@mriqbox/ui-kit` & Discord-style UI primitives for CHULIVES:
//! deterministic `Avatar`, `MriButton` variants, circular `ControlDock` buttons,
//! `MriSegmentedTabs`, sleek `MriInput`, `MriModal` with dimmed backdrop, badges, and VU meters.

use egui::{
    epaint::Shadow, pos2, vec2, Align2, Color32, CornerRadius, FontId, Galley, Pos2, Rect,
    Response, Sense, Stroke, StrokeKind, Ui,
};

use crate::icons::{paint_icon, Icon};
use crate::theme::{
    family_bold, family_semibold, text_bold, text_regular, text_semibold, Palette, RADIUS_LG,
    RADIUS_MD, RADIUS_SM, RADIUS_XL,
};

/// Deterministic hue matching `screen-share/web/src/lib/format.ts` (`avatarHue`).
pub fn avatar_hue(nickname: &str) -> f32 {
    let mut hash: u32 = 0;
    for ch in nickname.chars() {
        hash = (hash.wrapping_mul(31).wrapping_add(ch as u32)) % 360;
    }
    hash as f32
}

/// Exact initials rule matching `screen-share/web/src/lib/format.ts` (`initialsOf`).
pub fn initials_of(nickname: &str) -> String {
    let words: Vec<&str> = nickname.split_whitespace().collect();
    if words.is_empty() {
        return "??".into();
    }
    if words.len() == 1 {
        return words[0].chars().take(2).collect::<String>().to_uppercase();
    }
    let a = words[0].chars().next().unwrap_or('?');
    let b = words[1].chars().next().unwrap_or('?');
    format!("{a}{b}").to_uppercase()
}

/// Converts HSL (`h` in `[0, 360)`, `s`/`l` in `[0, 1]`) to `Color32`.
pub fn hsl_to_color32(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h_prime = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (h_prime % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match h_prime as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    Color32::from_rgb(
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

/// Paints a circular avatar matching `screen-share`'s `Avatar.tsx` (`hsl(hue, 65%, 62%)` + black bold initials).
pub fn paint_avatar(
    painter: &egui::Painter,
    center: Pos2,
    diameter: f32,
    nickname: &str,
    speaking_ring: bool,
    status_dot: Option<(Color32, Color32)>,
) {
    let radius = diameter * 0.5;
    let label = if nickname.trim().is_empty() {
        "?"
    } else {
        nickname.trim()
    };
    let hue = avatar_hue(label);
    let bg = hsl_to_color32(hue, 0.65, 0.62);

    if speaking_ring {
        painter.circle_stroke(
            center,
            radius + 2.0,
            Stroke::new(2.0_f32, Palette::EMERALD_RING),
        );
    }

    painter.circle_filled(center, radius, bg);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0_f32, Color32::from_black_alpha(45)),
    );

    let initials = initials_of(label);
    let font_size = (diameter * 0.42).max(9.0);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        initials,
        FontId::new(font_size, family_bold()),
        Palette::PRIMARY_FG,
    );

    if let Some((dot_color, border_bg)) = status_dot {
        let dot_r = (diameter * 0.17).clamp(3.5, 5.5);
        let dot_c = pos2(center.x + radius * 0.72, center.y + radius * 0.72);
        painter.circle_filled(dot_c, dot_r + 1.8, border_bg);
        painter.circle_filled(dot_c, dot_r, dot_color);
    }
}

/// Allocates and renders an `Avatar` widget inline.
pub fn draw_avatar(
    ui: &mut Ui,
    nickname: &str,
    diameter: f32,
    speaking_ring: bool,
    status_dot: Option<(Color32, Color32)>,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    paint_avatar(
        ui.painter(),
        rect.center(),
        diameter,
        nickname,
        speaking_ring,
        status_dot,
    );
    resp
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Solid `#FF5100` primary CTA
    Primary,
    /// Soft `#FF5100` tinted surface with `#FF5100` border/text
    PrimarySoft,
    /// Solid `#242428` secondary surface
    Secondary,
    /// Transparent / subtle card fill with `#242428` border
    Outline,
    /// Ghost button (transparent idle, `#242428` hover)
    Ghost,
    /// Solid destructive red (`#DC2626`)
    Destructive,
    /// Soft destructive red tint (for DiscordVoicePanel mute/deafen/stop active state)
    DestructiveSoft,
    /// Soft emerald tint (active connected state)
    EmeraldSoft,
    /// Amber CTA (PinModal submit)
    Amber,
}

fn button_colors(
    variant: ButtonVariant,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) -> (Color32, Color32, Color32) {
    let (mut bg, mut border, mut fg) = match variant {
        ButtonVariant::Primary => (
            if pressed {
                Palette::PRIMARY_ACTIVE
            } else if hovered {
                Palette::PRIMARY_HOVER
            } else {
                Palette::PRIMARY
            },
            if hovered {
                Palette::PRIMARY_HOVER
            } else {
                Palette::PRIMARY
            },
            Palette::PRIMARY_FG,
        ),
        ButtonVariant::PrimarySoft => (
            if hovered {
                Palette::PRIMARY_TINT_20
            } else {
                Palette::PRIMARY_TINT_15
            },
            Palette::PRIMARY_BORDER_50,
            Palette::PRIMARY,
        ),
        ButtonVariant::Secondary => (
            if hovered {
                Palette::SECONDARY_HOVER
            } else {
                Palette::SECONDARY
            },
            if hovered {
                Palette::BORDER_STRONG
            } else {
                Palette::BORDER
            },
            Palette::FG,
        ),
        ButtonVariant::Outline => (
            if hovered {
                Palette::MUTED_BG
            } else {
                Palette::CARD
            },
            if hovered {
                Palette::BORDER_STRONG
            } else {
                Palette::BORDER
            },
            Palette::FG,
        ),
        ButtonVariant::Ghost => (
            if hovered {
                Palette::SECONDARY
            } else {
                Color32::TRANSPARENT
            },
            Color32::TRANSPARENT,
            if hovered {
                Palette::FG
            } else {
                Palette::MUTED_FG
            },
        ),
        ButtonVariant::Destructive => (
            if hovered {
                Palette::DESTRUCTIVE_HOVER
            } else {
                Palette::DESTRUCTIVE_SOLID
            },
            Palette::DESTRUCTIVE_SOLID,
            Color32::WHITE,
        ),
        ButtonVariant::DestructiveSoft => (
            if hovered {
                Color32::from_rgb(0x3D, 0x16, 0x19)
            } else {
                Palette::DESTRUCTIVE_SOFT
            },
            Palette::DESTRUCTIVE_BORDER,
            Palette::DESTRUCTIVE,
        ),
        ButtonVariant::EmeraldSoft => (
            if hovered {
                Color32::from_rgb(0x12, 0x35, 0x2A)
            } else {
                Palette::EMERALD_SOFT
            },
            Palette::EMERALD_BORDER,
            Palette::EMERALD,
        ),
        ButtonVariant::Amber => (
            if hovered {
                Palette::AMBER
            } else {
                Palette::AMBER_SOLID
            },
            Palette::AMBER_SOLID,
            Palette::PRIMARY_FG,
        ),
    };

    if !enabled {
        bg = bg.linear_multiply(0.5);
        border = border.linear_multiply(0.5);
        fg = fg.linear_multiply(0.5);
    }
    (bg, border, fg)
}

/// Custom painted `@mriqbox/ui-kit` button with crisp vector icon, Saira SemiBold/Bold label,
/// smooth hover/press states, keyboard focus ring, and exact sizing.
#[allow(clippy::too_many_arguments)]
pub fn mri_button(
    ui: &mut Ui,
    variant: ButtonVariant,
    leading_icon: Option<Icon>,
    label: &str,
    trailing_icon: Option<Icon>,
    height: f32,
    full_width: bool,
) -> Response {
    let enabled = ui.is_enabled();
    let font_size = if height >= 40.0 {
        13.5
    } else if height >= 32.0 {
        12.5
    } else {
        11.5
    };
    let icon_size = if height >= 40.0 {
        15.0
    } else if height >= 32.0 {
        14.0
    } else {
        12.5
    };
    let pad_x = if height >= 40.0 { 16.0 } else { 12.0 };
    let gap = 7.0;

    let font_family = if matches!(variant, ButtonVariant::Primary | ButtonVariant::Amber) {
        family_bold()
    } else {
        family_semibold()
    };

    let galley: std::sync::Arc<Galley> = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(font_size, font_family),
        Color32::WHITE,
    );

    let mut content_w = galley.size().x;
    if leading_icon.is_some() {
        content_w += icon_size + if label.is_empty() { 0.0 } else { gap };
    }
    if trailing_icon.is_some() {
        content_w += icon_size + if label.is_empty() { 0.0 } else { gap };
    }

    let desired_w = if full_width {
        ui.available_width().max(content_w + pad_x * 2.0)
    } else {
        content_w + pad_x * 2.0
    };

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(desired_w, height), sense);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };

    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, border, fg) = button_colors(variant, hovered, pressed, enabled);

    let paint_rect = if pressed { rect.shrink(0.6) } else { rect };

    let radius = CornerRadius::same(RADIUS_MD);
    let painter = ui.painter();

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(paint_rect, radius, bg);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(
            paint_rect,
            radius,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(RADIUS_MD + 1),
            Stroke::new(1.5_f32, Palette::PRIMARY),
            StrokeKind::Outside,
        );
    }

    let mut cursor_x = paint_rect.center().x - content_w * 0.5;
    let cy = paint_rect.center().y;

    if let Some(ic) = leading_icon {
        paint_icon(
            painter,
            pos2(cursor_x + icon_size * 0.5, cy),
            icon_size,
            ic,
            fg,
        );
        cursor_x += icon_size + gap;
    }

    if !label.is_empty() {
        let text_galley = painter.layout_no_wrap(
            label.to_owned(),
            FontId::new(
                font_size,
                if matches!(variant, ButtonVariant::Primary | ButtonVariant::Amber) {
                    family_bold()
                } else {
                    family_semibold()
                },
            ),
            fg,
        );
        let text_pos = pos2(cursor_x, cy - text_galley.size().y * 0.5);
        painter.galley(text_pos, text_galley, fg);
        cursor_x += galley.size().x + gap;
    }

    if let Some(ic) = trailing_icon {
        paint_icon(
            painter,
            pos2(cursor_x + icon_size * 0.5, cy),
            icon_size,
            ic,
            fg,
        );
    }

    resp
}

/// Square rounded icon button (for Topbar, DiscordVoicePanel, ChatPanel, Modal Close).
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    variant: ButtonVariant,
    tooltip: &str,
) -> Response {
    let enabled = ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(size, size), sense);
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if !tooltip.is_empty() {
        resp = resp.on_hover_text(tooltip);
    }

    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, border, fg) = button_colors(variant, hovered, pressed, enabled);

    let paint_rect = if pressed { rect.shrink(0.5) } else { rect };
    let radius = CornerRadius::same(RADIUS_MD);
    let painter = ui.painter();

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(paint_rect, radius, bg);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(
            paint_rect,
            radius,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.0),
            radius,
            Stroke::new(1.5_f32, Palette::PRIMARY),
            StrokeKind::Outside,
        );
    }

    paint_icon(painter, paint_rect.center(), size * 0.48, icon, fg);
    resp
}

/// Exact 40×40 circular button matching `screen-share/web/src/components/ControlDock.tsx` (`h-10 w-10 rounded-full`).
pub fn dock_circle_button(
    ui: &mut Ui,
    icon: Icon,
    variant: ButtonVariant,
    tooltip: &str,
) -> Response {
    let enabled = ui.is_enabled();
    let diameter = 40.0;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(diameter, diameter), sense);
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if !tooltip.is_empty() {
        resp = resp.on_hover_text(tooltip);
    }

    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let (bg, border, fg) = button_colors(variant, hovered, pressed, enabled);

    let r = if pressed {
        diameter * 0.47
    } else {
        diameter * 0.5
    };
    let painter = ui.painter();

    if bg != Color32::TRANSPARENT {
        painter.circle_filled(rect.center(), r, bg);
    }
    if border != Color32::TRANSPARENT {
        painter.circle_stroke(rect.center(), r - 0.5, Stroke::new(1.0_f32, border));
    }
    if resp.has_focus() {
        painter.circle_stroke(
            rect.center(),
            r + 1.5,
            Stroke::new(1.5_f32, Palette::PRIMARY),
        );
    }

    paint_icon(painter, rect.center(), 16.5, icon, fg);
    resp
}

/// Translucent dark circular action button overlaid on top-right of `StreamTile`.
pub fn tile_overlay_button(ui: &mut Ui, icon: Icon, active: bool, tooltip: &str) -> Response {
    let (rect, resp) = ui
        .allocate_exact_size(vec2(28.0, 28.0), Sense::click())
        .tap_cursor_and_tip(tooltip);

    let hovered = resp.hovered();
    let bg = if hovered {
        Color32::from_black_alpha(220)
    } else {
        Color32::from_black_alpha(168)
    };
    let fg = if active {
        Palette::PRIMARY
    } else if hovered {
        Color32::WHITE
    } else {
        Color32::from_white_alpha(210)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
        StrokeKind::Inside,
    );
    paint_icon(ui.painter(), rect.center(), 14.0, icon, fg);
    resp
}

trait ResponseExt {
    fn tap_cursor_and_tip(self, tip: &str) -> (Rect, Response);
}

impl ResponseExt for (Rect, Response) {
    fn tap_cursor_and_tip(self, tip: &str) -> (Rect, Response) {
        let r = self
            .1
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        (self.0, r)
    }
}

/// Exact `@mriqbox/ui-kit` `MriSegmentedTabs` pill switcher (`rounded-xl border border-border/50 bg-muted/60 p-1`).
pub fn segmented_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, Option<Icon>, &str)],
    full_width: bool,
    height: f32,
) -> bool {
    let mut changed = false;
    let count = items.len().max(1) as f32;
    let gap = 3.0;
    let font_size = if height >= 32.0 { 12.0 } else { 11.5 };
    let icon_sz = 13.0;

    let item_widths: Vec<(f32, f32)> = items
        .iter()
        .map(|&(_, icon, label)| {
            let galley = ui.painter().layout_no_wrap(
                label.to_owned(),
                FontId::new(font_size, family_semibold()),
                Color32::WHITE,
            );
            let mut content_w = galley.size().x;
            if icon.is_some() {
                content_w += icon_sz + 6.0;
            }
            (content_w, content_w + 20.0)
        })
        .collect();

    let inner_total_w = if full_width {
        (ui.available_width() - 6.0).max(120.0)
    } else {
        item_widths.iter().map(|(_, w)| *w).sum::<f32>() + gap * (count - 1.0)
    };
    let each_w = ((inner_total_w - gap * (count - 1.0)) / count).max(60.0);

    egui::Frame::new()
        .fill(Palette::MUTED_BG)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                vec2(inner_total_w, height),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (idx, &(val, icon, label)) in items.iter().enumerate() {
                        let active = *current == val;
                        let (content_w, natural_w) = item_widths[idx];
                        let w = if full_width { each_w } else { natural_w };
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

                        let hovered = resp.hovered();
                        if active {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(RADIUS_MD),
                                Palette::CARD,
                            );
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(RADIUS_MD),
                                Stroke::new(1.0_f32, Palette::BORDER),
                                StrokeKind::Inside,
                            );
                        } else if hovered {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(RADIUS_MD),
                                Color32::from_white_alpha(10),
                            );
                        }

                        let fg = if active {
                            Palette::FG
                        } else if hovered {
                            Palette::FG_90
                        } else {
                            Palette::MUTED_FG
                        };
                        let icon_color = if active { Palette::PRIMARY } else { fg };

                        let mut cx = rect.center().x - content_w * 0.5;
                        let cy = rect.center().y;
                        if let Some(ic) = icon {
                            paint_icon(
                                ui.painter(),
                                pos2(cx + icon_sz * 0.5, cy),
                                icon_sz,
                                ic,
                                icon_color,
                            );
                            cx += icon_sz + 6.0;
                        }
                        let text_g = ui.painter().layout_no_wrap(
                            label.to_owned(),
                            FontId::new(font_size, family_semibold()),
                            fg,
                        );
                        ui.painter()
                            .galley(pos2(cx, cy - text_g.size().y * 0.5), text_g, fg);

                        if resp.clicked() && !active {
                            *current = val;
                            changed = true;
                        }
                    }
                },
            );
        });
    changed
}

/// Sleek `MriInput` single-line text field matching `@mriqbox/ui-kit` dark inputs.
#[allow(clippy::too_many_arguments)]
pub fn mri_text_input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
    char_limit: Option<usize>,
    monospace: bool,
    password: bool,
    invalid: bool,
) -> Response {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = Palette::BG;
        v.widgets.inactive.bg_stroke = Stroke::new(
            if invalid { 1.4_f32 } else { 1.0_f32 },
            if invalid {
                Palette::DESTRUCTIVE
            } else {
                Palette::BORDER
            },
        );
        v.widgets.hovered.bg_stroke = Stroke::new(
            1.0_f32,
            if invalid {
                Palette::DESTRUCTIVE
            } else {
                Palette::BORDER_STRONG
            },
        );
        v.selection.stroke = Stroke::new(
            1.5_f32,
            if invalid {
                Palette::DESTRUCTIVE
            } else {
                Palette::PRIMARY
            },
        );

        let v_pad = ((height - 18.0) * 0.5).clamp(4.0, 12.0) as i8;
        let mut edit = egui::TextEdit::singleline(value)
            .hint_text(text_regular(hint, 12.5, Palette::MUTED_FG_DIM))
            .desired_width(width)
            .margin(egui::Margin::symmetric(11, v_pad))
            .password(password)
            .background_color(Palette::BG);
        if let Some(limit) = char_limit {
            edit = edit.char_limit(limit);
        }
        if monospace {
            edit = edit.font(egui::TextStyle::Monospace);
        }
        ui.add_sized([width, height], edit)
    })
    .inner
}

/// Crisp status / tag badge pill with optional leading vector icon or dot.
pub fn badge_pill(
    ui: &mut Ui,
    icon: Option<Icon>,
    dot_color: Option<Color32>,
    label: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
) {
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 14.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if let Some(dc) = dot_color {
                    let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, dc);
                }
                if let Some(ic) = icon {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    paint_icon(ui.painter(), r.center(), 12.0, ic, fg);
                }
                ui.label(text_semibold(label, 11.0, fg));
            });
        });
}

/// Real-time painted audio VU level bar (emerald -> #FF5100 -> red peak).
pub fn draw_vu_meter(ui: &mut Ui, level: f32, muted: bool, width: f32, height: f32) {
    let clamped = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(4), Palette::BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, Palette::BORDER),
        StrokeKind::Inside,
    );

    if clamped > 0.005 {
        let fill_w = (rect.width() - 2.0) * clamped;
        let fill_rect = Rect::from_min_size(
            pos2(rect.left() + 1.0, rect.top() + 1.0),
            vec2(fill_w.max(2.0), rect.height() - 2.0),
        );
        let color = if clamped > 0.88 {
            Palette::DESTRUCTIVE
        } else if clamped > 0.62 {
            Palette::PRIMARY
        } else {
            Palette::EMERALD_RING
        };
        painter.rect_filled(fill_rect, CornerRadius::same(3), color);
    }

    for frac in [0.5, 0.85] {
        let x = rect.left() + rect.width() * frac;
        painter.line_segment(
            [pos2(x, rect.top() + 1.5), pos2(x, rect.bottom() - 1.5)],
            Stroke::new(1.0_f32, Color32::from_black_alpha(120)),
        );
    }
}

/// Renders a centered `@mriqbox/ui-kit` modal with dimmed backdrop scrim, custom icon header,
/// subtitle, top-right close button, and click-outside dismissal.
/// Returns `true` if the modal should stay open, `false` if closed.
#[allow(clippy::too_many_arguments)]
pub fn show_mri_modal(
    ctx: &egui::Context,
    id: &str,
    width: f32,
    icon: Icon,
    icon_color: Color32,
    icon_bg: Color32,
    icon_border: Color32,
    title: &str,
    subtitle: &str,
    add_contents: impl FnOnce(&mut Ui),
) -> bool {
    let mut keep_open = true;
    let screen = ctx.screen_rect();

    // Full-screen dimmed backdrop scrim
    egui::Area::new(egui::Id::new((id, "backdrop")))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Palette::SCRIM);
            if resp.clicked() {
                keep_open = false;
            }
        });

    // Centered modal card on top
    egui::Area::new(egui::Id::new((id, "dialog")))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let max_h = (screen.height() - 64.0).max(320.0);
            egui::Frame::new()
                .fill(Palette::CARD)
                .stroke(Stroke::new(1.0_f32, Palette::BORDER_STRONG))
                .corner_radius(CornerRadius::same(RADIUS_XL))
                .shadow(Shadow {
                    offset: [0, 20],
                    blur: 48,
                    spread: 0,
                    color: Color32::from_black_alpha(200),
                })
                .inner_margin(egui::Margin::same(22))
                .show(ui, |ui| {
                    ui.set_width(width.min(screen.width() - 48.0));
                    ui.set_max_height(max_h);

                    // Modal header matching PinModal.tsx / MriModal
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
                        ui.painter()
                            .rect_filled(icon_rect, CornerRadius::same(RADIUS_LG), icon_bg);
                        ui.painter().rect_stroke(
                            icon_rect,
                            CornerRadius::same(RADIUS_LG),
                            Stroke::new(1.0_f32, icon_border),
                            StrokeKind::Inside,
                        );
                        paint_icon(ui.painter(), icon_rect.center(), 20.0, icon, icon_color);

                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(text_bold(title, 16.0, Palette::FG));
                            ui.label(text_regular(subtitle, 12.0, Palette::MUTED_FG));
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                            if icon_button(ui, Icon::X, 30.0, ButtonVariant::Ghost, "Fechar (Esc)")
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });

                    ui.add_space(14.0);
                    let sep_rect = ui.allocate_space(vec2(ui.available_width(), 1.0)).1;
                    ui.painter()
                        .rect_filled(sep_rect, CornerRadius::ZERO, Palette::BORDER_SUBTLE);
                    ui.add_space(14.0);

                    add_contents(ui);
                });
        });

    keep_open
}
