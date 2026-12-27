pub mod config;
pub mod logging;
pub mod metrics;
pub mod protocol;
pub mod secrets;
pub mod winver;

/// Official application display name.
pub const APP_NAME: &str = "CHULIVES";

/// Centralized primary brand color (#FF5100 replacing the original site's green).
pub const BRAND_ACCENT_HEX: &str = "#FF5100";
pub const BRAND_ACCENT_RGB: (u8, u8, u8) = (0xFF, 0x51, 0x00);

/// Default CHULIVES signaling server URL (configurable in Settings).
pub const DEFAULT_SERVER_URL: &str = "https://live.chupasseios.com";

/// Application version synchronized with workspace Cargo.toml.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
