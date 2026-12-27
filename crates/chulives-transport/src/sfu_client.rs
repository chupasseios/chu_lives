//! HTTP proxy client for `/api/sfu/*` (Cloudflare Realtime SFU), matching
//! `screen-share/web/src/lib/sfuClient.ts` and `server/src/http.ts`.

use std::time::Duration;

use chulives_core::protocol::{IceServerConfig, SessionDescriptionInit};
use serde::{Deserialize, Serialize};

use crate::TransportError;

const SFU_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuSessionResponse {
    pub session_id: String,
    #[serde(default)]
    pub ice_servers: Option<Vec<IceServerConfig>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuLocalTrackRequest {
    pub location: &'static str,
    pub mid: String,
    pub track_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuRemoteTrackRequest {
    pub location: &'static str,
    pub session_id: String,
    pub track_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuTrackErrorItem {
    #[serde(default)]
    pub mid: Option<String>,
    #[serde(default)]
    pub track_name: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuTracksResponse {
    #[serde(default)]
    pub requires_immediate_renegotiation: Option<bool>,
    #[serde(default)]
    pub session_description: Option<SessionDescriptionInit>,
    #[serde(default)]
    pub tracks: Option<Vec<SfuTrackErrorItem>>,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuTrackCloseRef {
    pub mid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_name: Option<String>,
}

#[derive(Clone)]
pub struct SfuHttpClient {
    http: reqwest::Client,
    base_url: String,
    token: String,
}

impl SfuHttpClient {
    pub fn new(base_url: &str, token: String) -> Result<Self, TransportError> {
        let http = reqwest::Client::builder()
            .timeout(SFU_TIMEOUT)
            .user_agent(format!("CHULIVES/{}", chulives_core::APP_VERSION))
            .build()
            .map_err(|e| TransportError::Http(e.to_string()))?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            token,
        })
    }

    pub async fn create_session(&self) -> Result<SfuSessionResponse, TransportError> {
        let url = format!("{}/api/sfu/sessions", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("x-session-token", &self.token)
            .send()
            .await
            .map_err(|e| TransportError::Http(e.to_string()))?;

        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status >= 300 {
            return Err(TransportError::Sfu {
                status,
                message: text,
            });
        }
        serde_json::from_str(&text).map_err(|e| TransportError::Http(e.to_string()))
    }

    pub async fn publish_tracks(
        &self,
        session_id: &str,
        offer_sdp: &str,
        tracks: &[SfuLocalTrackRequest],
    ) -> Result<SfuTracksResponse, TransportError> {
        let url = format!("{}/api/sfu/sessions/{session_id}/tracks", self.base_url);
        let body = serde_json::json!({
            "sessionDescription": { "type": "offer", "sdp": offer_sdp },
            "tracks": tracks,
        });
        let resp = self
            .http
            .post(&url)
            .header("x-session-token", &self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| TransportError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status >= 300 {
            return Err(TransportError::Sfu {
                status,
                message: text,
            });
        }
        serde_json::from_str(&text).map_err(|e| TransportError::Http(e.to_string()))
    }

    pub async fn subscribe_tracks(
        &self,
        session_id: &str,
        tracks: &[SfuRemoteTrackRequest],
    ) -> Result<SfuTracksResponse, TransportError> {
        let url = format!("{}/api/sfu/sessions/{session_id}/tracks", self.base_url);
        let body = serde_json::json!({ "tracks": tracks });
        let resp = self
            .http
            .post(&url)
            .header("x-session-token", &self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| TransportError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if status >= 300 {
            return Err(TransportError::Sfu {
                status,
                message: text,
            });
        }
        serde_json::from_str(&text).map_err(|e| TransportError::Http(e.to_string()))
    }

    pub async fn renegotiate(
        &self,
        session_id: &str,
        answer_sdp: &str,
    ) -> Result<(), TransportError> {
        let url = format!(
            "{}/api/sfu/sessions/{session_id}/renegotiate",
            self.base_url
        );
        let body = serde_json::json!({
            "sessionDescription": { "type": "answer", "sdp": answer_sdp }
        });
        let resp = self
            .http
            .put(&url)
            .header("x-session-token", &self.token)
            .json(&body)
            .send()
            .await
            .map_err(|e| TransportError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        if status >= 300 {
            let text = resp.text().await.unwrap_or_default();
            return Err(TransportError::Sfu {
                status,
                message: text,
            });
        }
        Ok(())
    }

    /// Closes tracks cleanly BEFORE tearing down the PeerConnection (prevents Cloudflare 410 leaks).
    pub async fn close_tracks(
        &self,
        session_id: &str,
        tracks: &[SfuTrackCloseRef],
    ) -> Result<(), TransportError> {
        let url = format!(
            "{}/api/sfu/sessions/{session_id}/tracks-close",
            self.base_url
        );
        let body = serde_json::json!({
            "tracks": tracks,
            "force": true,
        });
        let _ = self
            .http
            .put(&url)
            .header("x-session-token", &self.token)
            .json(&body)
            .timeout(Duration::from_millis(1500))
            .send()
            .await;
        Ok(())
    }
}
