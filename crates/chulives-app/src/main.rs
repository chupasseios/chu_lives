#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod icons;
mod theme;
mod ui_kit;
mod views;

use chulives_capture::enable_per_monitor_dpi_awareness;
use chulives_core::logging::init_logging;
use chulives_core::APP_NAME;

use crate::app::ChulivesApp;
use crate::theme::load_embedded_logo_rgba;

fn main() -> eframe::Result<()> {
    // Enable Per-Monitor DPI Awareness V2 BEFORE creating any window or enumerating monitors.
    enable_per_monitor_dpi_awareness();
    let _log_guard = init_logging();

    tracing::info!(
        version = chulives_core::APP_VERSION,
        os = %chulives_core::winver::detect_windows_version().display_name(),
        "starting CHULIVES desktop application"
    );

    let (w, h, rgba) = load_embedded_logo_rgba();
    let icon = egui::IconData {
        rgba,
        width: w,
        height: h,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{APP_NAME} · Transmissão ao Vivo"))
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 580.0])
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(ChulivesApp::new(cc)))),
    )
}
