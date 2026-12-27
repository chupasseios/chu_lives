//! Signaling client, Cloudflare SFU HTTP client, WebRTC Mesh + SFU media transport,
//! congestion controller, and unified session orchestrator compatible with `screen-share`.

pub mod congestion;
pub mod session;
pub mod sfu_client;
pub mod signaling;
pub mod thumbnail;
pub mod webrtc_engine;

use thiserror::Error;

pub use congestion::{CongestionSample, CongestionState};
pub use session::{
    RemoteTileFrame, RoomSessionHandle, SessionCommand, SessionEvent, SessionSnapshot,
};
pub use signaling::{fetch_public_config, fetch_room_info, SignalingStatus};

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("invalid server URL: {0}")]
    InvalidUrl(String),
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("WebSocket error: {0}")]
    WebSocket(String),
    #[error("WebRTC error: {0}")]
    WebRtc(String),
    #[error("SFU API error ({status}): {message}")]
    Sfu { status: u16, message: String },
    #[error("session closed")]
    Closed,
}
