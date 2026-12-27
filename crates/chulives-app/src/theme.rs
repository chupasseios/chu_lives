//! Centralized CHULIVES visual design system: colors, radii, typography,
//! accessible high-contrast states, and reusable widgets (VU meter, badges, buttons).
//!
//! Replaces the reference site's green accent (`hsl(160 100% 45%)`) with
//! CHULIVES orange `#FF5100` while preserving the dark zinc/slate palette.

use egui::{epaint::Shadow, Color32, CornerRadius, RichText, Stroke, Style, Visuals};

pub struct Palette;

impl Palette {
    // Core surfaces matching reference screen-share dark theme (#09090b / #0e0e11 / #242428)
    pub const BG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0B);
    pub const CARD: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x11);
    pub const ELEVATED: Color32 = Color32::from_rgb(0x14, 0x14, 0x19);
    pub const MUTED_SURFACE: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x22);
    pub const BORDER: Color32 = Color32::from_rgb(0x26, 0x26, 0x2C);
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x36, 0x36, 0x40);

    // Typography
    pub const FG: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFA);
    pub const MUTED_FG: Color32 = Color32::from_rgb(0x98, 0x98, 0xA4);

    // CHULIVES brand accent (#FF5100)
    pub const PRIMARY: Color32 = Color32::from_rgb(0xFF, 0x51, 0x00);
    pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0xFF, 0x6A, 0x26);
    pub const PRIMARY_SOFT: Color32 = Color32::from_rgba_premultiplied(0x3B, 0x16, 0x05, 0xFF);
    pub const PRIMARY_FG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0B);

    // Semantic statuses
    pub const CONNECTED: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
    pub const WARNING: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    pub const WARNING_SOFT: Color32 = Color32::from_rgba_premultiplied(0x38, 0x27, 0x08, 0xFF);
    pub const DESTRUCTIVE: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
    pub const DESTRUCTIVE_SOFT: Color32 = Color32::from_rgba_premultiplied(0x3A, 0x12, 0x12, 0xFF);
}

pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 12;
pub const RADIUS_XL: u8 = 16;

/// Applies the centralized CHULIVES dark theme and keyboard focus styling to `egui::Context`.
pub fn apply_theme(ctx: &egui::Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.override_text_color = Some(Palette::FG);
    visuals.panel_fill = Palette::BG;
    visuals.window_fill = Palette::CARD;
    visuals.window_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    visuals.extreme_bg_color = Palette::BG;
    visuals.faint_bg_color = Palette::CARD;
    visuals.code_bg_color = Palette::ELEVATED;

    // Selection & keyboard focus ring in #FF5100
    visuals.selection.bg_fill = Palette::PRIMARY_SOFT;
    visuals.selection.stroke = Stroke::new(1.5_f32, Palette::PRIMARY);
    visuals.hyperlink_color = Palette::PRIMARY;
    visuals.warn_fg_color = Palette::WARNING;
    visuals.error_fg_color = Palette::DESTRUCTIVE;

    visuals.widgets.noninteractive.bg_fill = Palette::CARD;
    visuals.widgets.noninteractive.weak_bg_fill = Palette::ELEVATED;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.inactive.bg_fill = Palette::MUTED_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = Palette::ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.hovered.bg_fill = Palette::BORDER;
    visuals.widgets.hovered.weak_bg_fill = Palette::MUTED_SURFACE;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::PRIMARY);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.active.bg_fill = Palette::PRIMARY_SOFT;
    visuals.widgets.active.weak_bg_fill = Palette::PRIMARY_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, Palette::PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, Palette::FG);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.open.bg_fill = Palette::ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, Palette::PRIMARY);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_MD);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.interact_size.y = 32.0;

    ctx.set_style(style);
}

/// Primary brand CTA button (#FF5100 fill with accessible dark foreground text).
pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .color(Palette::PRIMARY_FG)
            .strong()
            .size(13.5),
    )
    .fill(Palette::PRIMARY)
    .stroke(Stroke::new(1.0_f32, Palette::PRIMARY_HOVER))
    .corner_radius(CornerRadius::same(RADIUS_MD))
    .min_size(egui::vec2(0.0, 36.0));
    ui.add(btn)
}

/// Destructive button (Stop live, Leave room, Kick).
pub fn danger_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .color(Color32::WHITE)
            .strong()
            .size(13.0),
    )
    .fill(Palette::DESTRUCTIVE)
    .stroke(Stroke::new(1.0_f32, Palette::DESTRUCTIVE))
    .corner_radius(CornerRadius::same(RADIUS_MD))
    .min_size(egui::vec2(0.0, 34.0));
    ui.add(btn)
}

/// Secondary / subtle outline button.
pub fn secondary_button(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let fill = if active {
        Palette::PRIMARY_SOFT
    } else {
        Palette::MUTED_SURFACE
    };
    let border = if active {
        Palette::PRIMARY
    } else {
        Palette::BORDER
    };
    let text_color = if active {
        Palette::PRIMARY
    } else {
        Palette::FG
    };
    let btn = egui::Button::new(RichText::new(label).color(text_color).size(13.0))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .min_size(egui::vec2(0.0, 34.0));
    ui.add(btn)
}

/// Elevated dark card frame matching `screen-share` `rounded-2xl border border-border bg-card`.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Palette::CARD)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(RADIUS_XL))
        .inner_margin(egui::Margin::same(18))
}

/// Compact inner section frame.
pub fn section_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Palette::ELEVATED)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(egui::Margin::same(12))
}

/// Status badge pill with dot indicator.
pub fn status_pill(ui: &mut egui::Ui, label: &str, color: Color32, fill: Color32) {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, color.linear_multiply(0.5)))
        .corner_radius(CornerRadius::same(20))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.0, color);
                ui.label(RichText::new(label).color(color).strong().size(12.0));
            });
        });
}

/// Real-time painted audio VU level bar (green -> amber -> #FF5100/red peak).
pub fn draw_vu_meter(ui: &mut egui::Ui, level: f32, muted: bool, width: f32, height: f32) {
    let clamped = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(4), Palette::BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, Palette::BORDER),
        egui::StrokeKind::Inside,
    );

    if clamped > 0.005 {
        let fill_w = (rect.width() - 2.0) * clamped;
        let fill_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 1.0, rect.top() + 1.0),
            egui::vec2(fill_w.max(2.0), rect.height() - 2.0),
        );
        let color = if clamped > 0.88 {
            Palette::DESTRUCTIVE
        } else if clamped > 0.65 {
            Palette::PRIMARY
        } else {
            Palette::CONNECTED
        };
        painter.rect_filled(fill_rect, CornerRadius::same(3), color);
    }

    // Subtle dB tick marks at 50% and 85%
    for frac in [0.5, 0.85] {
        let x = rect.left() + rect.width() * frac;
        painter.line_segment(
            [
                egui::pos2(x, rect.top() + 2.0),
                egui::pos2(x, rect.bottom() - 2.0),
            ],
            Stroke::new(1.0_f32, Palette::BORDER_STRONG),
        );
    }
}

/// Loads the embedded provisional CHULIVES icon (`assets/icon-256.png`) for window chrome and UI branding.
pub fn load_embedded_logo_rgba() -> (u32, u32, Vec<u8>) {
    const BYTES: &[u8] = include_bytes!("../../../assets/icon-256.png");
    let img = image::load_from_memory(BYTES)
        .expect("embedded CHULIVES icon PNG must decode")
        .to_rgba8();
    let (w, h) = img.dimensions();
    (w, h, img.into_raw())
}
