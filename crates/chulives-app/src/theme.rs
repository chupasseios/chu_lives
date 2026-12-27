//! Centralized CHULIVES visual design system mirroring `screen-share`'s
//! `@mriqbox/ui-kit` dark theme (`#09090B` / `#0E0E11` / `#242428` + Saira font),
//! replacing the green accent with CHULIVES orange `#FF5100`.
//!
//! Embedded Saira font family (weights 400, 600, 700, 800) is licensed under SIL OFL 1.1.

use egui::{
    epaint::Shadow, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, RichText, Stroke,
    Style, Visuals,
};

pub struct Palette;

impl Palette {
    // Core surfaces matching `@mriqbox/ui-kit` `.dark`
    // --background: hsl(240 10% 4%) -> #09090B
    pub const BG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0B);
    // --card / --popover: hsl(240 10% 6%) -> #0E0E11
    pub const CARD: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x11);
    // bg-card/40 over bg-background (sidebar & chat columns)
    pub const SIDEBAR: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0E);
    // bg-card/50 (topbar)
    pub const TOPBAR: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0F);
    // bg-card/70 (invite card, empty stage icon box)
    pub const CARD_ELEVATED: Color32 = Color32::from_rgb(0x12, 0x12, 0x16);
    // bg-background/40 inside card (DiscordVoicePanel status strip)
    pub const VOICE_STRIP: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0D);
    // --secondary / --muted / --accent: hsl(240 5% 15%) -> #242428
    pub const SECONDARY: Color32 = Color32::from_rgb(0x24, 0x24, 0x28);
    pub const SECONDARY_HOVER: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x34);
    pub const MUTED_BG: Color32 = Color32::from_rgb(0x19, 0x19, 0x1D);
    pub const ROW_HOVER: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x20);
    // --border / --input: hsl(240 5% 15%)
    pub const BORDER: Color32 = Color32::from_rgb(0x24, 0x24, 0x28);
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x1A, 0x1A, 0x1F);
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x34, 0x34, 0x3C);

    // Typography
    pub const FG: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFA);
    pub const FG_90: Color32 = Color32::from_rgb(0xE4, 0xE4, 0xE7);
    pub const ZINC_300: Color32 = Color32::from_rgb(0xD4, 0xD4, 0xD8);
    pub const ZINC_400: Color32 = Color32::from_rgb(0xA1, 0xA1, 0xAA);
    pub const MUTED_FG: Color32 = Color32::from_rgb(0x94, 0x94, 0x9E);
    pub const MUTED_FG_DIM: Color32 = Color32::from_rgb(0x68, 0x68, 0x72);

    // CHULIVES Brand Primary (#FF5100)
    pub const PRIMARY: Color32 = Color32::from_rgb(0xFF, 0x51, 0x00);
    pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0xFF, 0x6A, 0x26);
    pub const PRIMARY_ACTIVE: Color32 = Color32::from_rgb(0xE0, 0x47, 0x00);
    pub const PRIMARY_TINT_10: Color32 = Color32::from_rgb(0x22, 0x13, 0x0C);
    pub const PRIMARY_TINT_15: Color32 = Color32::from_rgb(0x2E, 0x16, 0x0B);
    pub const PRIMARY_TINT_20: Color32 = Color32::from_rgb(0x3B, 0x1A, 0x0A);
    pub const PRIMARY_BORDER_30: Color32 = Color32::from_rgb(0x5E, 0x24, 0x0B);
    pub const PRIMARY_BORDER_50: Color32 = Color32::from_rgb(0x91, 0x32, 0x07);
    // High-contrast dark ink on #FF5100 (6.58:1 contrast ratio, matches screen-share's dark-on-primary)
    pub const PRIMARY_FG: Color32 = Color32::from_rgb(0x09, 0x09, 0x0B);

    // Semantic statuses (matching screen-share / Discord)
    pub const EMERALD: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
    pub const EMERALD_RING: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
    pub const EMERALD_SOFT: Color32 = Color32::from_rgb(0x0D, 0x26, 0x1E);
    pub const EMERALD_BORDER: Color32 = Color32::from_rgb(0x15, 0x4E, 0x3B);

    pub const DESTRUCTIVE: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);
    pub const DESTRUCTIVE_SOLID: Color32 = Color32::from_rgb(0xDC, 0x26, 0x26);
    pub const DESTRUCTIVE_HOVER: Color32 = Color32::from_rgb(0xB9, 0x1C, 0x1C);
    pub const DESTRUCTIVE_SOFT: Color32 = Color32::from_rgb(0x2A, 0x11, 0x13);
    pub const DESTRUCTIVE_BORDER: Color32 = Color32::from_rgb(0x63, 0x1F, 0x23);

    pub const AMBER: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
    pub const AMBER_SOLID: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    pub const AMBER_SOFT: Color32 = Color32::from_rgb(0x2A, 0x1F, 0x0A);
    pub const AMBER_BORDER: Color32 = Color32::from_rgb(0x63, 0x46, 0x10);

    pub const SKY: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
    pub const SCRIM: Color32 = Color32::from_black_alpha(178);
}

pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 12;
pub const RADIUS_XL: u8 = 16;

pub fn family_semibold() -> FontFamily {
    FontFamily::Name("SairaSemiBold".into())
}

pub fn family_bold() -> FontFamily {
    FontFamily::Name("SairaBold".into())
}

pub fn family_extrabold() -> FontFamily {
    FontFamily::Name("SairaExtraBold".into())
}

pub fn text_regular(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s)
        .family(FontFamily::Proportional)
        .size(size)
        .color(color)
}

pub fn text_semibold(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s)
        .family(family_semibold())
        .size(size)
        .color(color)
}

pub fn text_bold(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s)
        .family(family_bold())
        .size(size)
        .color(color)
}

pub fn text_extrabold(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s)
        .family(family_extrabold())
        .size(size)
        .color(color)
}

pub fn text_mono(s: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(s).monospace().size(size).color(color)
}

/// Installs the embedded Saira font family (Regular, SemiBold, Bold, ExtraBold)
/// matching `@mriqbox/ui-kit`, keeping egui's built-in fallback fonts for Unicode glyphs.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "saira-regular".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Saira-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "saira-semibold".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Saira-SemiBold.ttf")).into(),
    );
    fonts.font_data.insert(
        "saira-bold".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Saira-Bold.ttf")).into(),
    );
    fonts.font_data.insert(
        "saira-extrabold".to_owned(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Saira-ExtraBold.ttf")).into(),
    );

    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    // Proportional default -> Saira Regular + built-in fallback
    let mut prop = vec!["saira-regular".to_owned()];
    prop.extend(fallback.clone());
    fonts.families.insert(FontFamily::Proportional, prop);

    // Explicit weight families (Saira weight -> Saira Regular -> built-in fallback)
    for (family, key) in [
        (family_semibold(), "saira-semibold"),
        (family_bold(), "saira-bold"),
        (family_extrabold(), "saira-extrabold"),
    ] {
        let mut chain = vec![key.to_owned(), "saira-regular".to_owned()];
        chain.extend(fallback.clone());
        fonts.families.insert(family, chain);
    }

    ctx.set_fonts(fonts);
}

/// Applies the centralized CHULIVES dark theme (matching `@mriqbox/ui-kit` `.dark` + `#FF5100`).
pub fn apply_theme(ctx: &egui::Context) {
    install_fonts(ctx);

    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.override_text_color = Some(Palette::FG);
    visuals.panel_fill = Palette::BG;
    visuals.window_fill = Palette::CARD;
    visuals.window_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_XL);
    visuals.window_shadow = Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: Color32::from_black_alpha(180),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(180),
    };
    visuals.extreme_bg_color = Palette::BG;
    visuals.faint_bg_color = Palette::CARD;
    visuals.code_bg_color = Palette::CARD_ELEVATED;

    // Selection & keyboard focus ring in #FF5100
    visuals.selection.bg_fill = Palette::PRIMARY_TINT_20;
    visuals.selection.stroke = Stroke::new(1.5_f32, Palette::PRIMARY);
    visuals.hyperlink_color = Palette::PRIMARY;
    visuals.warn_fg_color = Palette::AMBER;
    visuals.error_fg_color = Palette::DESTRUCTIVE;

    visuals.widgets.noninteractive.bg_fill = Palette::CARD;
    visuals.widgets.noninteractive.weak_bg_fill = Palette::CARD_ELEVATED;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.inactive.bg_fill = Palette::MUTED_BG;
    visuals.widgets.inactive.weak_bg_fill = Palette::CARD_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.hovered.bg_fill = Palette::SECONDARY;
    visuals.widgets.hovered.weak_bg_fill = Palette::SECONDARY;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Palette::BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.active.bg_fill = Palette::PRIMARY_TINT_15;
    visuals.widgets.active.weak_bg_fill = Palette::PRIMARY_TINT_15;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, Palette::PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, Palette::FG);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.open.bg_fill = Palette::CARD_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, Palette::PRIMARY);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Palette::FG);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_MD);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.interact_size.y = 32.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();

    ctx.set_style(style);
}

/// Elevated dark card frame matching `screen-share`'s `rounded-2xl border border-border bg-card shadow-xl`.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Palette::CARD)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(RADIUS_XL))
        .shadow(Shadow {
            offset: [0, 12],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(120),
        })
        .inner_margin(egui::Margin::same(22))
}

/// Inner surface card matching `rounded-xl border border-border/70 bg-card/70`.
pub fn section_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Palette::CARD_ELEVATED)
        .stroke(Stroke::new(1.0_f32, Palette::BORDER))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .inner_margin(egui::Margin::same(14))
}

/// Loads the embedded provisional CHULIVES icon (`assets/icon-256.png`).
pub fn load_embedded_logo_rgba() -> (u32, u32, Vec<u8>) {
    const BYTES: &[u8] = include_bytes!("../../../assets/icon-256.png");
    let img = image::load_from_memory(BYTES)
        .expect("embedded CHULIVES icon PNG must decode")
        .to_rgba8();
    let (w, h) = img.dimensions();
    (w, h, img.into_raw())
}
