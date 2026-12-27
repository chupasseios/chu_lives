//! Crisp Lucide-inspired vector icons painted directly on `egui::Painter`.
//!
//! Renders resolution-independent 1.5–1.8 px geometric outlines at any DPI
//! without shipping external icon fonts or raster sprites.

use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Monitor,
    MonitorPlay,
    MonitorX,
    MonitorUp,
    Mic,
    MicOff,
    Headphones,
    HeadphonesOff,
    Volume2,
    VolumeX,
    Sliders,
    Settings,
    PhoneOff,
    LogOut,
    Wifi,
    Lock,
    Unlock,
    Users,
    Grid2x2,
    Square,
    Link2,
    Copy,
    Check,
    MessageSquare,
    PanelRightClose,
    PanelRightOpen,
    Send,
    Zap,
    ShieldCheck,
    Cpu,
    Crown,
    Shield,
    Radio,
    Plus,
    ArrowRight,
    Pencil,
    Trash2,
    KeyRound,
    RefreshCw,
    X,
    Play,
    Eye,
    EyeOff,
    Download,
    Maximize2,
    Minimize2,
    UserMinus,
    Home,
    AppWindow,
}

/// Paints `icon` centered at `center` within a `size × size` square.
pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let sw = (size * 0.115).clamp(1.35, 2.2);
    let st = Stroke::new(sw, color);
    // Helper: normalized [-1, 1] -> screen coordinates (0.5 * size = half-extent)
    let r = size * 0.44;
    let p = |x: f32, y: f32| pos2(center.x + x * r, center.y + y * r);

    match icon {
        Icon::Monitor => {
            let screen = Rect::from_min_max(p(-0.92, -0.78), p(0.92, 0.38));
            painter.rect_stroke(screen, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.38), p(0.0, 0.80)], st);
            painter.line_segment([p(-0.46, 0.80), p(0.46, 0.80)], st);
        }
        Icon::MonitorPlay => {
            let screen = Rect::from_min_max(p(-0.92, -0.78), p(0.92, 0.38));
            painter.rect_stroke(screen, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.38), p(0.0, 0.80)], st);
            painter.line_segment([p(-0.46, 0.80), p(0.46, 0.80)], st);
            painter.add(Shape::convex_polygon(
                vec![p(-0.18, -0.44), p(0.32, -0.20), p(-0.18, 0.04)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::MonitorX => {
            let screen = Rect::from_min_max(p(-0.92, -0.78), p(0.92, 0.38));
            painter.rect_stroke(screen, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.38), p(0.0, 0.80)], st);
            painter.line_segment([p(-0.46, 0.80), p(0.46, 0.80)], st);
            painter.line_segment([p(-0.24, -0.42), p(0.24, 0.02)], st);
            painter.line_segment([p(0.24, -0.42), p(-0.24, 0.02)], st);
        }
        Icon::MonitorUp => {
            let screen = Rect::from_min_max(p(-0.92, -0.78), p(0.92, 0.38));
            painter.rect_stroke(screen, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.38), p(0.0, 0.80)], st);
            painter.line_segment([p(-0.46, 0.80), p(0.46, 0.80)], st);
            painter.line_segment([p(0.0, 0.08), p(0.0, -0.48)], st);
            painter.add(Shape::line(
                vec![p(-0.26, -0.22), p(0.0, -0.48), p(0.26, -0.22)],
                st,
            ));
        }
        Icon::Mic => {
            let cap = Rect::from_min_max(p(-0.30, -0.88), p(0.30, 0.14));
            let cr = (cap.width() * 0.5).round().clamp(2.0, 12.0) as u8;
            painter.rect_stroke(cap, CornerRadius::same(cr), st, egui::StrokeKind::Middle);
            // U-arc cradle
            let mut pts = Vec::with_capacity(9);
            for i in 0..=8 {
                let a = std::f32::consts::PI * (i as f32 / 8.0);
                pts.push(p(-0.62 * a.cos(), -0.05 + 0.55 * a.sin()));
            }
            painter.add(Shape::line(pts, st));
            painter.line_segment([p(0.0, 0.50), p(0.0, 0.88)], st);
            painter.line_segment([p(-0.36, 0.88), p(0.36, 0.88)], st);
        }
        Icon::MicOff => {
            let cap = Rect::from_min_max(p(-0.30, -0.86), p(0.30, 0.12));
            let cr = (cap.width() * 0.5).round().clamp(2.0, 12.0) as u8;
            painter.rect_stroke(cap, CornerRadius::same(cr), st, egui::StrokeKind::Middle);
            let mut pts = Vec::with_capacity(9);
            for i in 0..=8 {
                let a = std::f32::consts::PI * (i as f32 / 8.0);
                pts.push(p(-0.60 * a.cos(), -0.05 + 0.52 * a.sin()));
            }
            painter.add(Shape::line(pts, st));
            painter.line_segment([p(0.0, 0.47), p(0.0, 0.86)], st);
            painter.line_segment([p(-0.88, -0.88), p(0.88, 0.88)], st);
        }
        Icon::Headphones | Icon::HeadphonesOff => {
            let mut arc = Vec::with_capacity(11);
            for i in 0..=10 {
                let a = std::f32::consts::PI + std::f32::consts::PI * (i as f32 / 10.0);
                arc.push(p(0.82 * a.cos(), 0.05 + 0.82 * a.sin()));
            }
            painter.add(Shape::line(arc, st));
            let left_cup = Rect::from_min_max(p(-0.88, 0.02), p(-0.46, 0.78));
            let right_cup = Rect::from_min_max(p(0.46, 0.02), p(0.88, 0.78));
            painter.rect_stroke(
                left_cup,
                CornerRadius::same(2),
                st,
                egui::StrokeKind::Middle,
            );
            painter.rect_stroke(
                right_cup,
                CornerRadius::same(2),
                st,
                egui::StrokeKind::Middle,
            );
            if icon == Icon::HeadphonesOff {
                painter.line_segment([p(-0.88, -0.88), p(0.88, 0.88)], st);
            }
        }
        Icon::Volume2 | Icon::VolumeX => {
            painter.add(Shape::closed_line(
                vec![
                    p(-0.86, -0.26),
                    p(-0.46, -0.26),
                    p(0.02, -0.72),
                    p(0.02, 0.72),
                    p(-0.46, 0.26),
                    p(-0.86, 0.26),
                ],
                st,
            ));
            if icon == Icon::Volume2 {
                for &(rad, span) in &[(0.38_f32, 0.65_f32), (0.72_f32, 0.82_f32)] {
                    let mut wave = Vec::with_capacity(7);
                    for i in 0..=6 {
                        let a = -span + (2.0 * span) * (i as f32 / 6.0);
                        wave.push(p(0.14 + rad * a.cos(), rad * a.sin()));
                    }
                    painter.add(Shape::line(wave, st));
                }
            } else {
                painter.line_segment([p(0.32, -0.28), p(0.86, 0.28)], st);
                painter.line_segment([p(0.86, -0.28), p(0.32, 0.28)], st);
            }
        }
        Icon::Sliders => {
            for &(y, knob_x) in &[(-0.56_f32, -0.28_f32), (0.0, 0.34), (0.56, -0.10)] {
                painter.line_segment([p(-0.88, y), p(knob_x - 0.18, y)], st);
                painter.line_segment([p(knob_x + 0.18, y), p(0.88, y)], st);
                painter.circle_stroke(p(knob_x, y), r * 0.20, st);
            }
        }
        Icon::Settings => {
            painter.circle_stroke(center, r * 0.34, st);
            painter.circle_stroke(center, r * 0.72, Stroke::new(sw * 0.85, color));
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                painter.line_segment(
                    [
                        p(0.68 * a.cos(), 0.68 * a.sin()),
                        p(0.95 * a.cos(), 0.95 * a.sin()),
                    ],
                    st,
                );
            }
        }
        Icon::PhoneOff => {
            // Downward handset arc + slash
            let mut arc = Vec::with_capacity(9);
            for i in 0..=8 {
                let a =
                    std::f32::consts::PI * 1.15 + std::f32::consts::PI * 0.70 * (i as f32 / 8.0);
                arc.push(p(0.92 * a.cos(), 0.38 + 0.72 * a.sin()));
            }
            painter.add(Shape::line(arc, Stroke::new(sw * 1.15, color)));
            painter.line_segment([p(-0.85, 0.04), p(-0.52, 0.26)], st);
            painter.line_segment([p(0.85, 0.04), p(0.52, 0.26)], st);
            painter.line_segment([p(-0.76, -0.76), p(0.76, 0.76)], st);
        }
        Icon::LogOut => {
            painter.add(Shape::line(
                vec![
                    p(-0.18, -0.82),
                    p(-0.80, -0.82),
                    p(-0.80, 0.82),
                    p(-0.18, 0.82),
                ],
                st,
            ));
            painter.line_segment([p(-0.22, 0.0), p(0.84, 0.0)], st);
            painter.add(Shape::line(
                vec![p(0.46, -0.38), p(0.84, 0.0), p(0.46, 0.38)],
                st,
            ));
        }
        Icon::Wifi => {
            for &(rad, y_off) in &[
                (0.96_f32, 0.62_f32),
                (0.62_f32, 0.62_f32),
                (0.30_f32, 0.62_f32),
            ] {
                let mut arc = Vec::with_capacity(9);
                for i in 0..=8 {
                    let a = -std::f32::consts::FRAC_PI_2 - 0.72 + 1.44 * (i as f32 / 8.0);
                    arc.push(p(rad * a.cos(), y_off + rad * a.sin()));
                }
                painter.add(Shape::line(arc, st));
            }
            painter.circle_filled(p(0.0, 0.68), (sw * 0.75).max(1.4), color);
        }
        Icon::Lock | Icon::Unlock => {
            let body = Rect::from_min_max(p(-0.68, -0.04), p(0.68, 0.86));
            painter.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            let mut shackle = Vec::with_capacity(9);
            let end = if icon == Icon::Lock { 8 } else { 5 };
            for i in 0..=end {
                let a = std::f32::consts::PI + std::f32::consts::PI * (i as f32 / 8.0);
                shackle.push(p(0.42 * a.cos(), -0.34 + 0.48 * a.sin()));
            }
            painter.add(Shape::line(shackle, st));
            painter.line_segment([p(-0.42, -0.34), p(-0.42, -0.04)], st);
            if icon == Icon::Lock {
                painter.line_segment([p(0.42, -0.34), p(0.42, -0.04)], st);
            }
        }
        Icon::Users => {
            painter.circle_stroke(p(-0.22, -0.44), r * 0.32, st);
            let mut body1 = Vec::with_capacity(7);
            for i in 0..=6 {
                let a = std::f32::consts::PI + std::f32::consts::PI * (i as f32 / 6.0);
                body1.push(p(-0.22 + 0.56 * a.cos(), 0.78 + 0.46 * a.sin()));
            }
            painter.add(Shape::line(body1, st));
            painter.circle_stroke(p(0.46, -0.36), r * 0.24, st);
            painter.add(Shape::line(
                vec![p(0.46, 0.24), p(0.84, 0.46), p(0.88, 0.78)],
                st,
            ));
        }
        Icon::Grid2x2 => {
            for &(x0, y0) in &[(-0.82, -0.82), (0.12, -0.82), (-0.82, 0.12), (0.12, 0.12)] {
                let cell = Rect::from_min_max(p(x0, y0), p(x0 + 0.70, y0 + 0.70));
                painter.rect_stroke(cell, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            }
        }
        Icon::Square => {
            let box_r = Rect::from_min_max(p(-0.76, -0.76), p(0.76, 0.76));
            painter.rect_stroke(box_r, CornerRadius::same(3), st, egui::StrokeKind::Middle);
        }
        Icon::Link2 => {
            painter.add(Shape::line(
                vec![
                    p(-0.18, -0.44),
                    p(-0.56, -0.44),
                    p(-0.86, -0.14),
                    p(-0.86, 0.14),
                    p(-0.56, 0.44),
                    p(-0.18, 0.44),
                ],
                st,
            ));
            painter.add(Shape::line(
                vec![
                    p(0.18, -0.44),
                    p(0.56, -0.44),
                    p(0.86, -0.14),
                    p(0.86, 0.14),
                    p(0.56, 0.44),
                    p(0.18, 0.44),
                ],
                st,
            ));
            painter.line_segment([p(-0.34, 0.0), p(0.34, 0.0)], st);
        }
        Icon::Copy => {
            let front = Rect::from_min_max(p(-0.22, -0.22), p(0.82, 0.82));
            painter.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.add(Shape::line(
                vec![
                    p(-0.22, 0.26),
                    p(-0.78, 0.26),
                    p(-0.78, -0.78),
                    p(0.26, -0.78),
                    p(0.26, -0.22),
                ],
                st,
            ));
        }
        Icon::Check => {
            painter.add(Shape::line(
                vec![p(-0.72, 0.04), p(-0.18, 0.58), p(0.78, -0.56)],
                Stroke::new(sw * 1.1, color),
            ));
        }
        Icon::MessageSquare => {
            painter.add(Shape::closed_line(
                vec![
                    p(-0.82, -0.76),
                    p(0.82, -0.76),
                    p(0.82, 0.44),
                    p(-0.24, 0.44),
                    p(-0.82, 0.86),
                ],
                st,
            ));
        }
        Icon::PanelRightClose | Icon::PanelRightOpen => {
            let frame = Rect::from_min_max(p(-0.82, -0.76), p(0.82, 0.76));
            painter.rect_stroke(frame, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.line_segment([p(0.24, -0.76), p(0.24, 0.76)], st);
            if icon == Icon::PanelRightClose {
                painter.add(Shape::line(
                    vec![p(-0.36, -0.26), p(-0.08, 0.0), p(-0.36, 0.26)],
                    st,
                ));
            } else {
                painter.add(Shape::line(
                    vec![p(-0.08, -0.26), p(-0.36, 0.0), p(-0.08, 0.26)],
                    st,
                ));
            }
        }
        Icon::Send => {
            painter.add(Shape::closed_line(
                vec![
                    p(-0.82, -0.18),
                    p(0.86, -0.82),
                    p(0.20, 0.86),
                    p(-0.10, 0.14),
                ],
                st,
            ));
            painter.line_segment([p(-0.10, 0.14), p(0.86, -0.82)], st);
        }
        Icon::Zap => {
            painter.add(Shape::closed_line(
                vec![
                    p(0.12, -0.90),
                    p(-0.74, 0.12),
                    p(-0.02, 0.12),
                    p(-0.14, 0.90),
                    p(0.74, -0.12),
                    p(0.02, -0.12),
                ],
                st,
            ));
        }
        Icon::ShieldCheck | Icon::Shield => {
            painter.add(Shape::closed_line(
                vec![
                    p(0.0, -0.88),
                    p(0.76, -0.56),
                    p(0.72, 0.12),
                    p(0.0, 0.88),
                    p(-0.72, 0.12),
                    p(-0.76, -0.56),
                ],
                st,
            ));
            if icon == Icon::ShieldCheck {
                painter.add(Shape::line(
                    vec![p(-0.32, 0.02), p(-0.06, 0.28), p(0.38, -0.24)],
                    st,
                ));
            }
        }
        Icon::Cpu => {
            let core = Rect::from_min_max(p(-0.54, -0.54), p(0.54, 0.54));
            painter.rect_stroke(core, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            let inner = Rect::from_min_max(p(-0.22, -0.22), p(0.22, 0.22));
            painter.rect_filled(inner, CornerRadius::same(1), color);
            for &d in &[-0.26_f32, 0.26_f32] {
                painter.line_segment([p(d, -0.88), p(d, -0.54)], st);
                painter.line_segment([p(d, 0.54), p(d, 0.88)], st);
                painter.line_segment([p(-0.88, d), p(-0.54, d)], st);
                painter.line_segment([p(0.54, d), p(0.88, d)], st);
            }
        }
        Icon::Crown => {
            painter.add(Shape::closed_line(
                vec![
                    p(-0.84, 0.58),
                    p(-0.90, -0.34),
                    p(-0.34, 0.12),
                    p(0.0, -0.62),
                    p(0.34, 0.12),
                    p(0.90, -0.34),
                    p(0.84, 0.58),
                ],
                st,
            ));
        }
        Icon::Radio => {
            painter.circle_filled(center, r * 0.26, color);
            for &rad in &[0.62_f32, 0.94_f32] {
                for &base in &[0.0_f32, std::f32::consts::PI] {
                    let mut arc = Vec::with_capacity(5);
                    for i in 0..=4 {
                        let a = base - 0.58 + 1.16 * (i as f32 / 4.0);
                        arc.push(p(rad * a.cos(), rad * a.sin()));
                    }
                    painter.add(Shape::line(arc, Stroke::new(sw * 0.88, color)));
                }
            }
        }
        Icon::Plus => {
            painter.line_segment([p(-0.72, 0.0), p(0.72, 0.0)], st);
            painter.line_segment([p(0.0, -0.72), p(0.0, 0.72)], st);
        }
        Icon::ArrowRight => {
            painter.line_segment([p(-0.76, 0.0), p(0.76, 0.0)], st);
            painter.add(Shape::line(
                vec![p(0.24, -0.52), p(0.76, 0.0), p(0.24, 0.52)],
                st,
            ));
        }
        Icon::Pencil => {
            painter.add(Shape::closed_line(
                vec![
                    p(-0.76, 0.76),
                    p(-0.62, 0.20),
                    p(0.38, -0.80),
                    p(0.80, -0.38),
                    p(-0.20, 0.62),
                ],
                st,
            ));
        }
        Icon::Trash2 => {
            painter.line_segment([p(-0.82, -0.52), p(0.82, -0.52)], st);
            painter.add(Shape::line(
                vec![
                    p(-0.30, -0.52),
                    p(-0.30, -0.82),
                    p(0.30, -0.82),
                    p(0.30, -0.52),
                ],
                st,
            ));
            painter.add(Shape::line(
                vec![
                    p(-0.62, -0.52),
                    p(-0.52, 0.84),
                    p(0.52, 0.84),
                    p(0.62, -0.52),
                ],
                st,
            ));
            painter.line_segment([p(-0.18, -0.18), p(-0.18, 0.48)], st);
            painter.line_segment([p(0.18, -0.18), p(0.18, 0.48)], st);
        }
        Icon::KeyRound => {
            painter.circle_stroke(p(-0.38, 0.24), r * 0.42, st);
            painter.line_segment([p(-0.08, -0.06), p(0.78, -0.84)], st);
            painter.line_segment([p(0.46, -0.54), p(0.70, -0.30)], st);
            painter.line_segment([p(0.68, -0.74), p(0.88, -0.54)], st);
        }
        Icon::RefreshCw => {
            let mut arc = Vec::with_capacity(13);
            for i in 0..=12 {
                let a = -0.3 + 5.1 * (i as f32 / 12.0);
                arc.push(p(0.72 * a.cos(), 0.72 * a.sin()));
            }
            painter.add(Shape::line(arc, st));
            painter.add(Shape::line(
                vec![p(0.42, -0.62), p(0.78, -0.26), p(0.34, -0.16)],
                st,
            ));
        }
        Icon::X => {
            painter.line_segment([p(-0.64, -0.64), p(0.64, 0.64)], st);
            painter.line_segment([p(0.64, -0.64), p(-0.64, 0.64)], st);
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![p(-0.46, -0.72), p(0.72, 0.0), p(-0.46, 0.72)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Eye | Icon::EyeOff => {
            let mut top = Vec::with_capacity(9);
            let mut bot = Vec::with_capacity(9);
            for i in 0..=8 {
                let t = -1.0 + 2.0 * (i as f32 / 8.0);
                let y = 0.56 * (1.0 - t * t);
                top.push(p(0.90 * t, -y));
                bot.push(p(0.90 * t, y));
            }
            painter.add(Shape::line(top, st));
            painter.add(Shape::line(bot, st));
            painter.circle_stroke(center, r * 0.26, st);
            if icon == Icon::EyeOff {
                painter.line_segment([p(-0.82, -0.82), p(0.82, 0.82)], st);
            }
        }
        Icon::Download => {
            painter.line_segment([p(0.0, -0.80), p(0.0, 0.36)], st);
            painter.add(Shape::line(
                vec![p(-0.42, -0.04), p(0.0, 0.38), p(0.42, -0.04)],
                st,
            ));
            painter.add(Shape::line(
                vec![p(-0.80, 0.44), p(-0.80, 0.82), p(0.80, 0.82), p(0.80, 0.44)],
                st,
            ));
        }
        Icon::Maximize2 => {
            painter.add(Shape::line(
                vec![p(0.18, -0.78), p(0.78, -0.78), p(0.78, -0.18)],
                st,
            ));
            painter.line_segment([p(0.78, -0.78), p(0.14, -0.14)], st);
            painter.add(Shape::line(
                vec![p(-0.18, 0.78), p(-0.78, 0.78), p(-0.78, 0.18)],
                st,
            ));
            painter.line_segment([p(-0.78, 0.78), p(-0.14, 0.14)], st);
        }
        Icon::Minimize2 => {
            painter.add(Shape::line(
                vec![p(0.14, -0.72), p(0.14, -0.14), p(0.72, -0.14)],
                st,
            ));
            painter.line_segment([p(0.14, -0.14), p(0.82, -0.82)], st);
            painter.add(Shape::line(
                vec![p(-0.14, 0.72), p(-0.14, 0.14), p(-0.72, 0.14)],
                st,
            ));
            painter.line_segment([p(-0.14, 0.14), p(-0.82, 0.82)], st);
        }
        Icon::UserMinus => {
            painter.circle_stroke(p(-0.26, -0.44), r * 0.32, st);
            let mut body = Vec::with_capacity(7);
            for i in 0..=6 {
                let a = std::f32::consts::PI + std::f32::consts::PI * (i as f32 / 6.0);
                body.push(p(-0.26 + 0.56 * a.cos(), 0.78 + 0.44 * a.sin()));
            }
            painter.add(Shape::line(body, st));
            painter.line_segment([p(0.36, 0.0), p(0.92, 0.0)], st);
        }
        Icon::Home => {
            painter.add(Shape::line(
                vec![p(-0.86, 0.02), p(0.0, -0.80), p(0.86, 0.02)],
                st,
            ));
            painter.add(Shape::line(
                vec![
                    p(-0.62, -0.18),
                    p(-0.62, 0.78),
                    p(0.62, 0.78),
                    p(0.62, -0.18),
                ],
                st,
            ));
        }
        Icon::AppWindow => {
            let frame = Rect::from_min_max(p(-0.86, -0.74), p(0.86, 0.74));
            painter.rect_stroke(frame, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            painter.line_segment([p(-0.86, -0.26), p(0.86, -0.26)], st);
            painter.circle_filled(p(-0.56, -0.50), (sw * 0.6).max(1.1), color);
            painter.circle_filled(p(-0.26, -0.50), (sw * 0.6).max(1.1), color);
        }
    }
}

/// Allocates a fixed-size icon slot in `ui` and paints `icon`.
pub fn draw_icon(ui: &mut egui::Ui, size: f32, icon: Icon, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    paint_icon(ui.painter(), rect.center(), size, icon, color);
}
