//! WebSocket signaling client & REST config/room info helpers compatible with `screen-share`.

use std::time::Duration;

use chulives_core::protocol::{
    ClientMessage, PublicConfig, RoomInfoResponse, ServerMessage, CLOSE_REPLACED,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

use crate::TransportError;

const PING_INTERVAL: Duration = Duration::from_secs(25);
const BACKOFF_MS: [u64; 5] = [500, 1000, 2000, 4000, 8000];
const MAX_RECONNECT_ATTEMPTS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalingStatus {
    Closed,
    Connecting,
    Open,
    Reconnecting,
    Replaced,
}

#[derive(Debug, Clone)]
pub enum SignalingEvent {
    Status(SignalingStatus),
    Message(ServerMessage),
    Error(String),
}

pub fn derive_ws_and_origin(server_url: &str) -> Result<(String, String), TransportError> {
    let parsed = Url::parse(server_url.trim())
        .map_err(|e| TransportError::InvalidUrl(format!("{server_url}: {e}")))?;
    let origin = parsed.origin().ascii_serialization();
    let ws_scheme = match parsed.scheme() {
        "https" | "wss" => "wss",
        "http" | "ws" => "ws",
        other => {
            return Err(TransportError::InvalidUrl(format!(
                "unsupported scheme: {other}"
            )));
        }
    };
    let host = parsed
        .host_str()
        .ok_or_else(|| TransportError::InvalidUrl("missing host".into()))?;
    let port_part = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    let ws_url = format!("{ws_scheme}://{host}{port_part}/ws");
    Ok((ws_url, origin))
}

/// Fetches `GET /api/config` (ICE servers, media mode `mesh`/`sfu`, max participants, brand).
pub async fn fetch_public_config(server_url: &str) -> Result<PublicConfig, TransportError> {
    let base = server_url.trim().trim_end_matches('/');
    let url = format!("{base}/api/config");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .user_agent(format!("CHULIVES/{}", chulives_core::APP_VERSION))
        .build()
        .map_err(|e| TransportError::Http(e.to_string()))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| TransportError::Http(e.to_string()))?;

    if !resp.status().is_success() {
        return Err(TransportError::Http(format!("HTTP {}", resp.status())));
    }
    resp.json::<PublicConfig>()
        .await
        .map_err(|e| TransportError::Http(e.to_string()))
}

/// Checks `GET /api/rooms/:code` before joining.
pub async fn fetch_room_info(
    server_url: &str,
    code: &str,
) -> Result<Option<RoomInfoResponse>, TransportError> {
    let base = server_url.trim().trim_end_matches('/');
    let url = format!("{base}/api/rooms/{code}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent(format!("CHULIVES/{}", chulives_core::APP_VERSION))
        .build()
        .map_err(|e| TransportError::Http(e.to_string()))?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| TransportError::Http(e.to_string()))?;

    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(TransportError::Http(format!("HTTP {}", resp.status())));
    }
    let info = resp
        .json::<RoomInfoResponse>()
        .await
        .map_err(|e| TransportError::Http(e.to_string()))?;
    Ok(Some(info))
}

pub struct SignalingConnection {
    out_tx: mpsc::Sender<ClientMessage>,
    shutdown_tx: tokio::sync::watch::Sender<bool>,
}

impl SignalingConnection {
    pub fn spawn(
        server_url: String,
        event_tx: mpsc::Sender<SignalingEvent>,
    ) -> Result<Self, TransportError> {
        let (ws_url, origin) = derive_ws_and_origin(&server_url)?;
        // Bounded outbound signaling queue prevents unbounded memory growth if offline.
        let (out_tx, mut out_rx) = mpsc::channel::<ClientMessage>(256);
        let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);

        tokio::spawn(async move {
            let mut attempt = 0usize;

            loop {
                if *shutdown_rx.borrow() {
                    break;
                }

                let status = if attempt == 0 {
                    SignalingStatus::Connecting
                } else {
                    SignalingStatus::Reconnecting
                };
                let _ = event_tx.send(SignalingEvent::Status(status)).await;

                let mut req = match ws_url.as_str().into_client_request() {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = event_tx
                            .send(SignalingEvent::Error(format!("WS request invalid: {e}")))
                            .await;
                        break;
                    }
                };
                if let Ok(val) = HeaderValue::from_str(&origin) {
                    req.headers_mut().insert("Origin", val);
                }

                let connect_res = tokio::time::timeout(
                    Duration::from_secs(10),
                    tokio_tungstenite::connect_async(req),
                )
                .await;

                let ws_stream = match connect_res {
                    Ok(Ok((stream, _))) => {
                        attempt = 0;
                        let _ = event_tx
                            .send(SignalingEvent::Status(SignalingStatus::Open))
                            .await;
                        stream
                    }
                    Ok(Err(e)) => {
                        tracing::warn!(error = %e, attempt, "signaling WS connect failed");
                        attempt += 1;
                        if attempt > MAX_RECONNECT_ATTEMPTS {
                            let _ = event_tx
                                .send(SignalingEvent::Error(format!(
                                    "Falha ao conectar ao servidor após {MAX_RECONNECT_ATTEMPTS} tentativas: {e}"
                                )))
                                .await;
                            let _ = event_tx
                                .send(SignalingEvent::Status(SignalingStatus::Closed))
                                .await;
                            break;
                        }
                        let delay_ms = BACKOFF_MS[(attempt - 1).min(BACKOFF_MS.len() - 1)];
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => continue,
                            _ = shutdown_rx.changed() => break,
                        }
                    }
                    Err(_) => {
                        tracing::warn!(attempt, "signaling WS connect timed out");
                        attempt += 1;
                        if attempt > MAX_RECONNECT_ATTEMPTS {
                            let _ = event_tx
                                .send(SignalingEvent::Error(
                                    "Tempo limite de conexão esgotado.".into(),
                                ))
                                .await;
                            let _ = event_tx
                                .send(SignalingEvent::Status(SignalingStatus::Closed))
                                .await;
                            break;
                        }
                        let delay_ms = BACKOFF_MS[(attempt - 1).min(BACKOFF_MS.len() - 1)];
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => continue,
                            _ = shutdown_rx.changed() => break,
                        }
                    }
                };

                let (mut ws_sink, mut ws_source) = ws_stream.split();
                let mut ping_interval = tokio::time::interval(PING_INTERVAL);
                ping_interval.tick().await; // consume immediate first tick

                let mut replaced = false;

                loop {
                    tokio::select! {
                        _ = shutdown_rx.changed() => {
                            if *shutdown_rx.borrow() {
                                let _ = ws_sink.close().await;
                                let _ = event_tx.send(SignalingEvent::Status(SignalingStatus::Closed)).await;
                                return;
                            }
                        }
                        _ = ping_interval.tick() => {
                            if let Ok(json) = serde_json::to_string(&ClientMessage::Ping) {
                                if ws_sink.send(Message::Text(json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        maybe_msg = out_rx.recv() => {
                            let Some(msg) = maybe_msg else {
                                let _ = ws_sink.close().await;
                                return;
                            };
                            if let Ok(json) = serde_json::to_string(&msg) {
                                if ws_sink.send(Message::Text(json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        incoming = ws_source.next() => {
                            match incoming {
                                Some(Ok(Message::Text(txt))) => {
                                    match serde_json::from_str::<ServerMessage>(txt.as_str()) {
                                        Ok(parsed) => {
                                            let _ = event_tx.send(SignalingEvent::Message(parsed)).await;
                                        }
                                        Err(err) => {
                                            tracing::debug!(error = %err, "ignoring unknown signaling payload");
                                        }
                                    }
                                }
                                Some(Ok(Message::Ping(data))) => {
                                    let _ = ws_sink.send(Message::Pong(data)).await;
                                }
                                Some(Ok(Message::Close(frame))) => {
                                    if let Some(cf) = frame {
                                        if u16::from(cf.code) == CLOSE_REPLACED {
                                            replaced = true;
                                        }
                                    }
                                    break;
                                }
                                Some(Ok(_)) => {}
                                Some(Err(e)) => {
                                    tracing::warn!(error = %e, "signaling WS read error");
                                    break;
                                }
                                None => break,
                            }
                        }
                    }
                }

                if replaced {
                    let _ = event_tx
                        .send(SignalingEvent::Status(SignalingStatus::Replaced))
                        .await;
                    break;
                }

                if *shutdown_rx.borrow() {
                    let _ = event_tx
                        .send(SignalingEvent::Status(SignalingStatus::Closed))
                        .await;
                    break;
                }

                attempt += 1;
                let delay_ms = BACKOFF_MS[(attempt - 1).min(BACKOFF_MS.len() - 1)];
                let _ = event_tx
                    .send(SignalingEvent::Status(SignalingStatus::Reconnecting))
                    .await;
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                    _ = shutdown_rx.changed() => break,
                }
            }
        });

        Ok(Self {
            out_tx,
            shutdown_tx,
        })
    }

    pub async fn send(&self, msg: ClientMessage) -> Result<(), TransportError> {
        self.out_tx
            .send(msg)
            .await
            .map_err(|_| TransportError::Closed)
    }

    pub fn try_send(&self, msg: ClientMessage) {
        let _ = self.out_tx.try_send(msg);
    }

    pub fn close(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_ws_and_origin_correctly() {
        let (ws, origin) = derive_ws_and_origin("https://live.chupasseios.com").unwrap();
        assert_eq!(ws, "wss://live.chupasseios.com/ws");
        assert_eq!(origin, "https://live.chupasseios.com");

        let (ws2, origin2) = derive_ws_and_origin("http://127.0.0.1:8787").unwrap();
        assert_eq!(ws2, "ws://127.0.0.1:8787/ws");
        assert_eq!(origin2, "http://127.0.0.1:8787");
    }
}
