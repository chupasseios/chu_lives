//! WebRTC Media Engine powered by `webrtc-rs`, supporting:
//! - Mode `mesh`: 1 `RTCPeerConnection` per peer in the same sub-channel with Perfect Negotiation
//!   (`polite = self_id > peer_id`), capped ICE restart backoff, on-demand `watch`, RTCP PLI
//!   keyframe forwarding, and incoming H.264/Opus stream decoding & playback.
//! - Mode `sfu`: Cloudflare Realtime SFU publishing (`POST /api/sfu/sessions`, `/tracks`,
//!   `PUT /tracks-close` orderly shutdown) and subscribing (`PUT /renegotiate`).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chulives_audio::{EncodedAudioPacket, OpusAudioDecoder, WasapiPlayer};
use chulives_core::protocol::{
    IceCandidateInit, IceServerConfig, MediaMode, Participant, SessionDescriptionInit,
    SfuPublication, ShareKind, SignalPayload,
};
use chulives_encode::{DecodedVideoFrame, EncodedVideoPacket, H264VideoDecoder};
use parking_lot::Mutex;
use tokio::sync::{mpsc, Notify};
use webrtc::api::interceptor_registry::register_default_interceptors;
use webrtc::api::media_engine::{MediaEngine, MIME_TYPE_H264, MIME_TYPE_OPUS};
use webrtc::api::APIBuilder;
use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::interceptor::registry::Registry;
use webrtc::media::Sample;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::rtcp::payload_feedbacks::full_intra_request::FullIntraRequest;
use webrtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use webrtc::rtp::codecs::h264::H264Packet;
use webrtc::rtp_transceiver::rtp_codec::{
    RTCRtpCodecCapability, RTCRtpCodecParameters, RTPCodecType,
};
use webrtc::rtp_transceiver::rtp_transceiver_direction::RTCRtpTransceiverDirection;
use webrtc::rtp_transceiver::RTCRtpTransceiverInit;
use webrtc::track::track_local::track_local_static_sample::TrackLocalStaticSample;
use webrtc::track::track_local::TrackLocal;

use crate::sfu_client::{
    SfuHttpClient, SfuLocalTrackRequest, SfuRemoteTrackRequest, SfuTrackCloseRef,
};
use crate::TransportError;

#[derive(Debug, Clone)]
pub struct RemoteVideoUpdate {
    pub peer_id: String,
    pub stream_id: String,
    pub frame: DecodedVideoFrame,
}

#[derive(Debug, Clone)]
pub enum WebRtcEvent {
    SendSignal {
        to: String,
        data: SignalPayload,
    },
    SfuPublished {
        kind: ShareKind,
        publication: SfuPublication,
    },
    KeyframeRequested,
    PeerStateChanged {
        peer_id: String,
        state: String,
    },
    RemoteVideo(RemoteVideoUpdate),
    Error(String),
}

struct MeshPeer {
    pc: Arc<RTCPeerConnection>,
    polite: bool,
    making_offer: Arc<AtomicBool>,
    has_local_tracks: bool,
    watching_screen: bool,
    ice_restarts: u32,
}

struct SfuActivePub {
    pc: Arc<RTCPeerConnection>,
    session_id: String,
    track_refs: Vec<SfuTrackCloseRef>,
}

struct SfuActiveSub {
    pc: Arc<RTCPeerConnection>,
    session_id: String,
    mids: Vec<String>,
    source_key: String,
}

pub struct WebRtcEngine {
    api: Arc<webrtc::api::API>,
    rtc_config: RTCConfiguration,
    mode: MediaMode,
    self_id: String,
    screen_stream_id: String,
    video_track: Arc<TrackLocalStaticSample>,
    audio_track: Arc<TrackLocalStaticSample>,
    event_tx: mpsc::Sender<WebRtcEvent>,
    sfu_http: Option<SfuHttpClient>,
    sfu_pub: Option<SfuActivePub>,
    sfu_subs: HashMap<String, SfuActiveSub>,
    mesh_peers: HashMap<String, MeshPeer>,
    watched_keys: HashSet<String>,
    sharing_screen: bool,
    sharing_audio: bool,
    deafened: Arc<AtomicBool>,
    audio_player: Arc<Mutex<Option<WasapiPlayer>>>,
    bytes_sent: Arc<AtomicU64>,
    packets_dropped: Arc<AtomicU64>,
    keyframe_notify: Arc<Notify>,
}

impl WebRtcEngine {
    pub fn new(
        mode: MediaMode,
        self_id: String,
        ice_servers: Vec<IceServerConfig>,
        sfu_http: Option<SfuHttpClient>,
        event_tx: mpsc::Sender<WebRtcEvent>,
        deafened: Arc<AtomicBool>,
    ) -> Result<Self, TransportError> {
        let mut media_engine = MediaEngine::default();

        // Register H.264 (Baseline 42e01f + 42001f packetization-mode=1) for universal browser & Cloudflare SFU compatibility.
        for (pt, fmtp) in [
            (
                102,
                "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f",
            ),
            (
                106,
                "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f",
            ),
        ] {
            media_engine
                .register_codec(
                    RTCRtpCodecParameters {
                        capability: RTCRtpCodecCapability {
                            mime_type: MIME_TYPE_H264.to_owned(),
                            clock_rate: 90_000,
                            channels: 0,
                            sdp_fmtp_line: fmtp.to_owned(),
                            rtcp_feedback: vec![],
                        },
                        payload_type: pt,
                        ..Default::default()
                    },
                    RTPCodecType::Video,
                )
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
        }

        // Register Opus 48 kHz stereo (music-grade stereo flags matching screen-share).
        media_engine
            .register_codec(
                RTCRtpCodecParameters {
                    capability: RTCRtpCodecCapability {
                        mime_type: MIME_TYPE_OPUS.to_owned(),
                        clock_rate: 48_000,
                        channels: 2,
                        sdp_fmtp_line: "minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1"
                            .to_owned(),
                        rtcp_feedback: vec![],
                    },
                    payload_type: 111,
                    ..Default::default()
                },
                RTPCodecType::Audio,
            )
            .map_err(|e| TransportError::WebRtc(e.to_string()))?;

        let mut registry = Registry::new();
        registry = register_default_interceptors(registry, &mut media_engine)
            .map_err(|e| TransportError::WebRtc(e.to_string()))?;

        let api = Arc::new(
            APIBuilder::new()
                .with_media_engine(media_engine)
                .with_interceptor_registry(registry)
                .build(),
        );

        let rtc_ice: Vec<RTCIceServer> = ice_servers
            .into_iter()
            .map(|srv| RTCIceServer {
                urls: srv.urls.into_vec(),
                username: srv.username.unwrap_or_default(),
                credential: srv.credential.unwrap_or_default(),
            })
            .collect();

        let rtc_config = RTCConfiguration {
            ice_servers: rtc_ice,
            ..Default::default()
        };

        let screen_stream_id = format!("chulives-screen-{}", uuid::Uuid::new_v4());

        let video_track = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_H264.to_owned(),
                clock_rate: 90_000,
                channels: 0,
                sdp_fmtp_line:
                    "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
                        .to_owned(),
                rtcp_feedback: vec![],
            },
            "screen-video".to_owned(),
            screen_stream_id.clone(),
        ));

        let audio_track = Arc::new(TrackLocalStaticSample::new(
            RTCRtpCodecCapability {
                mime_type: MIME_TYPE_OPUS.to_owned(),
                clock_rate: 48_000,
                channels: 2,
                sdp_fmtp_line: "minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1".to_owned(),
                rtcp_feedback: vec![],
            },
            "screen-audio".to_owned(),
            screen_stream_id.clone(),
        ));

        Ok(Self {
            api,
            rtc_config,
            mode,
            self_id,
            screen_stream_id,
            video_track,
            audio_track,
            event_tx,
            sfu_http,
            sfu_pub: None,
            sfu_subs: HashMap::new(),
            mesh_peers: HashMap::new(),
            watched_keys: HashSet::new(),
            sharing_screen: false,
            sharing_audio: true,
            deafened,
            audio_player: Arc::new(Mutex::new(None)),
            bytes_sent: Arc::new(AtomicU64::new(0)),
            packets_dropped: Arc::new(AtomicU64::new(0)),
            keyframe_notify: Arc::new(Notify::new()),
        })
    }

    pub fn screen_stream_id(&self) -> &str {
        &self.screen_stream_id
    }

    pub fn mode(&self) -> MediaMode {
        self.mode
    }

    pub fn bytes_sent(&self) -> u64 {
        self.bytes_sent.load(Ordering::Relaxed)
    }

    pub fn packets_dropped(&self) -> u64 {
        self.packets_dropped.load(Ordering::Relaxed)
    }

    /// Writes an encoded H.264 Annex-B video frame into the shared WebRTC video track.
    pub async fn write_video(&self, pkt: EncodedVideoPacket) {
        if !self.sharing_screen {
            return;
        }
        let len = pkt.data.len() as u64;
        let sample = Sample {
            data: pkt.data,
            duration: pkt.duration,
            ..Default::default()
        };
        if self.video_track.write_sample(&sample).await.is_ok() {
            self.bytes_sent.fetch_add(len, Ordering::Relaxed);
        } else {
            self.packets_dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Writes an encoded 20 ms Opus packet into the shared WebRTC audio track.
    pub async fn write_audio(&self, pkt: EncodedAudioPacket) {
        if !self.sharing_screen || !self.sharing_audio {
            return;
        }
        let len = pkt.data.len() as u64;
        let sample = Sample {
            data: pkt.data,
            duration: Duration::from_millis(pkt.duration_ms as u64),
            ..Default::default()
        };
        if self.audio_track.write_sample(&sample).await.is_ok() {
            self.bytes_sent.fetch_add(len, Ordering::Relaxed);
        } else {
            self.packets_dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub async fn set_sharing(
        &mut self,
        sharing: bool,
        include_audio: bool,
    ) -> Result<Option<SfuPublication>, TransportError> {
        self.sharing_screen = sharing;
        self.sharing_audio = include_audio;

        match self.mode {
            MediaMode::Mesh => {
                let ids: Vec<String> = self.mesh_peers.keys().cloned().collect();
                for peer_id in ids {
                    let _ = self.sync_mesh_peer_tracks(&peer_id).await;
                }
                Ok(None)
            }
            MediaMode::Sfu => {
                if !sharing {
                    self.unpublish_sfu().await;
                    Ok(None)
                } else {
                    if self.sfu_pub.is_some() {
                        self.unpublish_sfu().await;
                    }
                    let pub_info = self.publish_sfu(include_audio).await?;
                    let _ = self
                        .event_tx
                        .send(WebRtcEvent::SfuPublished {
                            kind: ShareKind::Screen,
                            publication: pub_info.clone(),
                        })
                        .await;
                    Ok(Some(pub_info))
                }
            }
        }
    }

    pub async fn set_watched(&mut self, keys: HashSet<String>, peers: &[Participant]) {
        let added: Vec<String> = keys.difference(&self.watched_keys).cloned().collect();
        let removed: Vec<String> = self.watched_keys.difference(&keys).cloned().collect();
        self.watched_keys = keys;

        for key in added {
            if let Some((peer_id, kind)) = parse_watch_key(&key) {
                let _ = self
                    .event_tx
                    .send(WebRtcEvent::SendSignal {
                        to: peer_id,
                        data: SignalPayload::Watch {
                            share: kind,
                            watching: true,
                            constrained: None,
                        },
                    })
                    .await;
            }
        }
        for key in removed {
            if let Some((peer_id, kind)) = parse_watch_key(&key) {
                let _ = self
                    .event_tx
                    .send(WebRtcEvent::SendSignal {
                        to: peer_id,
                        data: SignalPayload::Watch {
                            share: kind,
                            watching: false,
                            constrained: None,
                        },
                    })
                    .await;
            }
        }

        if self.mode == MediaMode::Sfu {
            self.sync_sfu_subscriptions(peers).await;
        }
    }

    /// Synchronizes peers in the same sub-channel (excluding self).
    pub async fn sync_peers(&mut self, peers: &[Participant]) {
        match self.mode {
            MediaMode::Mesh => {
                let wanted: HashSet<String> = peers.iter().map(|p| p.id.clone()).collect();
                let to_remove: Vec<String> = self
                    .mesh_peers
                    .keys()
                    .filter(|id| !wanted.contains(*id))
                    .cloned()
                    .collect();
                for id in to_remove {
                    if let Some(peer) = self.mesh_peers.remove(&id) {
                        let _ = peer.pc.close().await;
                    }
                }
                for peer in peers {
                    if !self.mesh_peers.contains_key(&peer.id) {
                        if let Err(err) = self.create_mesh_peer(&peer.id).await {
                            tracing::warn!(peer = %peer.id, error = %err, "create mesh peer failed");
                        }
                    }
                }
            }
            MediaMode::Sfu => {
                self.sync_sfu_subscriptions(peers).await;
            }
        }
    }

    pub async fn handle_signal(&mut self, from: &str, payload: SignalPayload) {
        match payload {
            SignalPayload::Watch {
                share: ShareKind::Screen,
                watching,
                ..
            } => {
                if self.mode == MediaMode::Mesh {
                    if let Some(peer) = self.mesh_peers.get_mut(from) {
                        if peer.watching_screen != watching {
                            peer.watching_screen = watching;
                            let _ = self.sync_mesh_peer_tracks(from).await;
                            if watching {
                                let _ = self.event_tx.try_send(WebRtcEvent::KeyframeRequested);
                            }
                        }
                    }
                } else if watching {
                    let _ = self.event_tx.try_send(WebRtcEvent::KeyframeRequested);
                }
            }
            SignalPayload::Description { description } => {
                if self.mode != MediaMode::Mesh {
                    return;
                }
                if !self.mesh_peers.contains_key(from) {
                    let _ = self.create_mesh_peer(from).await;
                }
                if let Err(err) = self.handle_mesh_description(from, description).await {
                    tracing::warn!(peer = %from, error = %err, "failed to apply remote SDP");
                }
            }
            SignalPayload::Candidate { candidate } => {
                if self.mode != MediaMode::Mesh {
                    return;
                }
                if let Some(cand) = candidate {
                    if let Some(peer) = self.mesh_peers.get(from) {
                        let init = RTCIceCandidateInit {
                            candidate: cand.candidate,
                            sdp_mid: cand.sdp_mid,
                            sdp_mline_index: cand.sdp_m_line_index,
                            username_fragment: cand.username_fragment,
                        };
                        let _ = peer.pc.add_ice_candidate(init).await;
                    }
                }
            }
            SignalPayload::PublishLost { .. } => {
                let _ = self.event_tx.try_send(WebRtcEvent::KeyframeRequested);
            }
            _ => {}
        }
    }

    async fn create_mesh_peer(&mut self, peer_id: &str) -> Result<(), TransportError> {
        let pc = Arc::new(
            self.api
                .new_peer_connection(self.rtc_config.clone())
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?,
        );
        let polite = self.self_id.as_str() > peer_id;
        let making_offer = Arc::new(AtomicBool::new(false));

        // Forward ICE candidates via signaling.
        {
            let ev_tx = self.event_tx.clone();
            let to = peer_id.to_string();
            pc.on_ice_candidate(Box::new(move |cand| {
                let ev_tx = ev_tx.clone();
                let to = to.clone();
                Box::pin(async move {
                    if let Some(c) = cand {
                        if let Ok(json) = c.to_json() {
                            let _ = ev_tx
                                .send(WebRtcEvent::SendSignal {
                                    to,
                                    data: SignalPayload::Candidate {
                                        candidate: Some(IceCandidateInit {
                                            candidate: json.candidate,
                                            sdp_mid: json.sdp_mid,
                                            sdp_m_line_index: json.sdp_mline_index,
                                            username_fragment: json.username_fragment,
                                        }),
                                    },
                                })
                                .await;
                        }
                    }
                })
            }));
        }

        // Report connection state and request keyframe on connect.
        {
            let ev_tx = self.event_tx.clone();
            let pid = peer_id.to_string();
            pc.on_peer_connection_state_change(Box::new(move |state| {
                let ev_tx = ev_tx.clone();
                let pid = pid.clone();
                Box::pin(async move {
                    let label = format!("{state:?}").to_lowercase();
                    let _ = ev_tx
                        .send(WebRtcEvent::PeerStateChanged {
                            peer_id: pid,
                            state: label,
                        })
                        .await;
                    if state == RTCPeerConnectionState::Connected {
                        let _ = ev_tx.try_send(WebRtcEvent::KeyframeRequested);
                    }
                })
            }));
        }

        self.attach_remote_track_handler(&pc, peer_id.to_string(), None);

        let entry = MeshPeer {
            pc,
            polite,
            making_offer,
            has_local_tracks: false,
            watching_screen: false,
            ice_restarts: 0,
        };
        self.mesh_peers.insert(peer_id.to_string(), entry);
        Ok(())
    }

    async fn sync_mesh_peer_tracks(&mut self, peer_id: &str) -> Result<(), TransportError> {
        let should_send = self.sharing_screen
            && self
                .mesh_peers
                .get(peer_id)
                .map(|p| p.watching_screen)
                .unwrap_or(false);

        let Some(peer) = self.mesh_peers.get_mut(peer_id) else {
            return Ok(());
        };

        if should_send && !peer.has_local_tracks {
            let v_sender = peer
                .pc
                .add_track(Arc::clone(&self.video_track) as Arc<dyn TrackLocal + Send + Sync>)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            spawn_rtcp_pli_reader(v_sender, self.event_tx.clone());

            if self.sharing_audio {
                let a_sender = peer
                    .pc
                    .add_track(Arc::clone(&self.audio_track) as Arc<dyn TrackLocal + Send + Sync>)
                    .await
                    .map_err(|e| TransportError::WebRtc(e.to_string()))?;
                spawn_rtcp_drain(a_sender);
            }
            peer.has_local_tracks = true;
            self.send_mesh_offer(peer_id).await?;
        } else if !should_send && peer.has_local_tracks {
            let senders = peer.pc.get_senders().await;
            for sender in senders {
                let _ = peer.pc.remove_track(&sender).await;
            }
            peer.has_local_tracks = false;
            self.send_mesh_offer(peer_id).await?;
        }
        Ok(())
    }

    async fn send_mesh_offer(&mut self, peer_id: &str) -> Result<(), TransportError> {
        let Some(peer) = self.mesh_peers.get(peer_id) else {
            return Ok(());
        };
        peer.making_offer.store(true, Ordering::SeqCst);
        let offer_res = async {
            let offer = peer
                .pc
                .create_offer(None)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            peer.pc
                .set_local_description(offer.clone())
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            let _ = self
                .event_tx
                .send(WebRtcEvent::SendSignal {
                    to: peer_id.to_string(),
                    data: SignalPayload::Description {
                        description: SessionDescriptionInit {
                            sdp_type: "offer".into(),
                            sdp: offer.sdp,
                        },
                    },
                })
                .await;
            Ok(())
        }
        .await;
        peer.making_offer.store(false, Ordering::SeqCst);
        offer_res
    }

    async fn handle_mesh_description(
        &mut self,
        peer_id: &str,
        desc: SessionDescriptionInit,
    ) -> Result<(), TransportError> {
        let Some(peer) = self.mesh_peers.get_mut(peer_id) else {
            return Ok(());
        };
        let is_offer = desc.sdp_type.eq_ignore_ascii_case("offer");
        let rtc_desc = if is_offer {
            RTCSessionDescription::offer(desc.sdp)
                .map_err(|e| TransportError::WebRtc(e.to_string()))?
        } else {
            RTCSessionDescription::answer(desc.sdp)
                .map_err(|e| TransportError::WebRtc(e.to_string()))?
        };

        // Perfect Negotiation collision check (mirrors screen-share/web/src/lib/mesh.ts).
        let signaling_state = peer.pc.signaling_state();
        let offer_collision = is_offer
            && (peer.making_offer.load(Ordering::SeqCst)
                || signaling_state
                    != webrtc::peer_connection::signaling_state::RTCSignalingState::Stable);

        if offer_collision && !peer.polite {
            tracing::debug!(peer = %peer_id, "impolite peer ignoring colliding offer");
            return Ok(());
        }

        peer.pc
            .set_remote_description(rtc_desc)
            .await
            .map_err(|e| TransportError::WebRtc(e.to_string()))?;

        if is_offer {
            let answer = peer
                .pc
                .create_answer(None)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            peer.pc
                .set_local_description(answer.clone())
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            let _ = self
                .event_tx
                .send(WebRtcEvent::SendSignal {
                    to: peer_id.to_string(),
                    data: SignalPayload::Description {
                        description: SessionDescriptionInit {
                            sdp_type: "answer".into(),
                            sdp: answer.sdp,
                        },
                    },
                })
                .await;
        }
        peer.ice_restarts = 0;
        Ok(())
    }

    async fn publish_sfu(&mut self, include_audio: bool) -> Result<SfuPublication, TransportError> {
        let sfu = self
            .sfu_http
            .as_ref()
            .ok_or_else(|| TransportError::WebRtc("SFU HTTP client not initialized".into()))?;

        let sess = sfu.create_session().await?;
        let mut cfg = self.rtc_config.clone();
        if let Some(extra) = sess.ice_servers {
            cfg.ice_servers = extra
                .into_iter()
                .map(|s| RTCIceServer {
                    urls: s.urls.into_vec(),
                    username: s.username.unwrap_or_default(),
                    credential: s.credential.unwrap_or_default(),
                })
                .collect();
        }

        let pc = Arc::new(
            self.api
                .new_peer_connection(cfg)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?,
        );

        let v_tr = pc
            .add_transceiver_from_track(
                Arc::clone(&self.video_track) as Arc<dyn TrackLocal + Send + Sync>,
                Some(RTCRtpTransceiverInit {
                    direction: RTCRtpTransceiverDirection::Sendonly,
                    send_encodings: vec![],
                }),
            )
            .await
            .map_err(|e| TransportError::WebRtc(e.to_string()))?;
        spawn_rtcp_pli_reader(v_tr.sender().await, self.event_tx.clone());

        let mut a_tr_opt = None;
        if include_audio {
            let a_tr = pc
                .add_transceiver_from_track(
                    Arc::clone(&self.audio_track) as Arc<dyn TrackLocal + Send + Sync>,
                    Some(RTCRtpTransceiverInit {
                        direction: RTCRtpTransceiverDirection::Sendonly,
                        send_encodings: vec![],
                    }),
                )
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            spawn_rtcp_drain(a_tr.sender().await);
            a_tr_opt = Some(a_tr);
        }

        let offer = pc
            .create_offer(None)
            .await
            .map_err(|e| TransportError::WebRtc(e.to_string()))?;
        pc.set_local_description(offer.clone())
            .await
            .map_err(|e| TransportError::WebRtc(e.to_string()))?;

        let mut reqs = vec![SfuLocalTrackRequest {
            location: "local",
            mid: v_tr
                .mid()
                .map(|m| m.to_string())
                .unwrap_or_else(|| "0".into()),
            track_name: "screen-video".into(),
        }];
        if let Some(a_tr) = a_tr_opt {
            reqs.push(SfuLocalTrackRequest {
                location: "local",
                mid: a_tr
                    .mid()
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "1".into()),
                track_name: "screen-audio".into(),
            });
        }

        let resp = match sfu
            .publish_tracks(&sess.session_id, &offer.sdp, &reqs)
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let refs: Vec<SfuTrackCloseRef> = reqs
                    .iter()
                    .map(|r| SfuTrackCloseRef {
                        mid: r.mid.clone(),
                        track_name: Some(r.track_name.clone()),
                    })
                    .collect();
                let _ = sfu.close_tracks(&sess.session_id, &refs).await;
                let _ = pc.close().await;
                return Err(err);
            }
        };

        if let Some(sd) = resp.session_description {
            let answer = RTCSessionDescription::answer(sd.sdp)
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            pc.set_remote_description(answer)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
        }

        let tracks: Vec<String> = reqs.iter().map(|r| r.track_name.clone()).collect();
        let track_refs: Vec<SfuTrackCloseRef> = reqs
            .iter()
            .map(|r| SfuTrackCloseRef {
                mid: r.mid.clone(),
                track_name: Some(r.track_name.clone()),
            })
            .collect();

        self.sfu_pub = Some(SfuActivePub {
            pc,
            session_id: sess.session_id.clone(),
            track_refs,
        });

        Ok(SfuPublication {
            session_id: sess.session_id,
            tracks,
        })
    }

    async fn unpublish_sfu(&mut self) {
        if let Some(active) = self.sfu_pub.take() {
            if let Some(ref sfu) = self.sfu_http {
                let _ = sfu
                    .close_tracks(&active.session_id, &active.track_refs)
                    .await;
            }
            let _ = active.pc.close().await;
        }
    }

    async fn sync_sfu_subscriptions(&mut self, peers: &[Participant]) {
        let Some(sfu) = self.sfu_http.clone() else {
            return;
        };

        let mut wanted = HashMap::<String, (&Participant, String, &SfuPublication)>::new();
        for peer in peers {
            for pub_item in &peer.publications {
                let key = format!("{}:{}", peer.id, pub_item.kind.as_str());
                let want = pub_item.kind == ShareKind::Voice || self.watched_keys.contains(&key);
                if want {
                    if let Some(ref sfu_pub) = pub_item.sfu {
                        let stream_id = pub_item.stream_id.clone().unwrap_or_else(|| key.clone());
                        wanted.insert(key, (peer, stream_id, sfu_pub));
                    }
                }
            }
        }

        let to_drop: Vec<String> = self
            .sfu_subs
            .keys()
            .filter(|k| match wanted.get(*k) {
                None => true,
                Some((_, _, sfu_pub)) => {
                    let src = format!("{}:{}", sfu_pub.session_id, sfu_pub.tracks.join(","));
                    self.sfu_subs
                        .get(*k)
                        .map(|s| s.source_key != src)
                        .unwrap_or(true)
                }
            })
            .cloned()
            .collect();

        for key in to_drop {
            if let Some(sub) = self.sfu_subs.remove(&key) {
                let refs: Vec<SfuTrackCloseRef> = sub
                    .mids
                    .iter()
                    .map(|m| SfuTrackCloseRef {
                        mid: m.clone(),
                        track_name: None,
                    })
                    .collect();
                let _ = sfu.close_tracks(&sub.session_id, &refs).await;
                let _ = sub.pc.close().await;
            }
        }

        for (key, (peer, stream_id, sfu_pub)) in wanted {
            if self.sfu_subs.contains_key(&key) {
                continue;
            }
            if let Ok(sub) = self
                .subscribe_sfu_one(&sfu, &peer.id, stream_id, sfu_pub)
                .await
            {
                self.sfu_subs.insert(key, sub);
            }
        }
    }

    async fn subscribe_sfu_one(
        &self,
        sfu: &SfuHttpClient,
        peer_id: &str,
        stream_id: String,
        pub_info: &SfuPublication,
    ) -> Result<SfuActiveSub, TransportError> {
        let sess = sfu.create_session().await?;
        let pc = Arc::new(
            self.api
                .new_peer_connection(self.rtc_config.clone())
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?,
        );
        self.attach_remote_track_handler(&pc, peer_id.to_string(), Some(stream_id));

        let reqs: Vec<SfuRemoteTrackRequest> = pub_info
            .tracks
            .iter()
            .map(|t| SfuRemoteTrackRequest {
                location: "remote",
                session_id: pub_info.session_id.clone(),
                track_name: t.clone(),
            })
            .collect();

        let resp = sfu.subscribe_tracks(&sess.session_id, &reqs).await?;
        let mids: Vec<String> = resp
            .tracks
            .unwrap_or_default()
            .into_iter()
            .filter_map(|t| t.mid)
            .collect();

        if let Some(sd) = resp.session_description {
            let offer = RTCSessionDescription::offer(sd.sdp)
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            pc.set_remote_description(offer)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            let answer = pc
                .create_answer(None)
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            pc.set_local_description(answer.clone())
                .await
                .map_err(|e| TransportError::WebRtc(e.to_string()))?;
            sfu.renegotiate(&sess.session_id, &answer.sdp).await?;
        }

        let source_key = format!("{}:{}", pub_info.session_id, pub_info.tracks.join(","));
        Ok(SfuActiveSub {
            pc,
            session_id: sess.session_id,
            mids,
            source_key,
        })
    }

    /// Attaches incoming remote H.264 video decoding and Opus audio playback handlers.
    fn attach_remote_track_handler(
        &self,
        pc: &Arc<RTCPeerConnection>,
        peer_id: String,
        override_stream_id: Option<String>,
    ) {
        let ev_tx = self.event_tx.clone();
        let deafened = Arc::clone(&self.deafened);
        let player_holder = Arc::clone(&self.audio_player);
        let pc_weak = Arc::downgrade(pc);

        pc.on_track(Box::new(move |track, _receiver, _transceiver| {
            let ev_tx = ev_tx.clone();
            let peer_id = peer_id.clone();
            let deafened = Arc::clone(&deafened);
            let player_holder = Arc::clone(&player_holder);
            let stream_id = override_stream_id
                .clone()
                .unwrap_or_else(|| track.stream_id().to_string());
            let pc_weak = pc_weak.clone();

            Box::pin(async move {
                let codec = track.codec();
                let mime = codec.capability.mime_type.to_ascii_lowercase();

                if mime.contains("h264") {
                    let ssrc = track.ssrc();
                    // Ask remote publisher for an immediate IDR keyframe via RTCP PLI.
                    if let Some(pc_ref) = pc_weak.upgrade() {
                        let _ = pc_ref
                            .write_rtcp(&[Box::new(PictureLossIndication {
                                sender_ssrc: 0,
                                media_ssrc: ssrc,
                            })])
                            .await;
                    }
                    tokio::spawn(async move {
                        let Ok(mut decoder) = H264VideoDecoder::new() else {
                            return;
                        };
                        let mut depacketizer = H264Packet::default();
                        let mut au_buf = Vec::<u8>::with_capacity(64 * 1024);
                        let mut last_ts = None;
                        let mut last_pli = Instant::now();

                        while let Ok((rtp_pkt, _)) = track.read_rtp().await {
                            let ts = rtp_pkt.header.timestamp;
                            if last_ts.is_some() && last_ts != Some(ts) && !au_buf.is_empty() {
                                match decoder.decode_annex_b(&au_buf) {
                                    Ok(Some(frame)) => {
                                        let _ = ev_tx.try_send(WebRtcEvent::RemoteVideo(
                                            RemoteVideoUpdate {
                                                peer_id: peer_id.clone(),
                                                stream_id: stream_id.clone(),
                                                frame,
                                            },
                                        ));
                                    }
                                    Err(_) => {
                                        if last_pli.elapsed() >= Duration::from_secs(2) {
                                            last_pli = Instant::now();
                                            if let Some(pc_ref) = pc_weak.upgrade() {
                                                let _ = pc_ref
                                                    .write_rtcp(&[Box::new(
                                                        PictureLossIndication {
                                                            sender_ssrc: 0,
                                                            media_ssrc: ssrc,
                                                        },
                                                    )])
                                                    .await;
                                            }
                                        }
                                    }
                                    Ok(None) => {}
                                }
                                au_buf.clear();
                            }
                            last_ts = Some(ts);

                            if let Ok(nal) = webrtc::rtp::packetizer::Depacketizer::depacketize(
                                &mut depacketizer,
                                &rtp_pkt.payload,
                            ) {
                                if !nal.is_empty() {
                                    // Ensure Annex-B start code prefix for OpenH264 decoder.
                                    if !(nal.len() >= 4
                                        && nal[0] == 0
                                        && nal[1] == 0
                                        && (nal[2] == 1 || (nal[2] == 0 && nal[3] == 1)))
                                    {
                                        au_buf.extend_from_slice(&[0, 0, 0, 1]);
                                    }
                                    au_buf.extend_from_slice(&nal);
                                }
                            }
                        }
                    });
                } else if mime.contains("opus") {
                    tokio::spawn(async move {
                        let Ok(mut decoder) = OpusAudioDecoder::new() else {
                            return;
                        };
                        {
                            let mut guard = player_holder.lock();
                            if guard.is_none() {
                                *guard = WasapiPlayer::start(None).ok();
                            }
                        }
                        let mut pcm = Vec::<f32>::with_capacity(4096);
                        while let Ok((rtp_pkt, _)) = track.read_rtp().await {
                            if deafened.load(Ordering::Relaxed) || rtp_pkt.payload.is_empty() {
                                continue;
                            }
                            if decoder.decode_packet(&rtp_pkt.payload, &mut pcm).is_ok() {
                                if let Some(ref player) = *player_holder.lock() {
                                    player.push_stereo_48k(&pcm);
                                }
                            }
                        }
                    });
                }
            })
        }));
    }

    pub async fn close_all(&mut self) {
        self.sharing_screen = false;
        self.unpublish_sfu().await;
        if let Some(ref sfu) = self.sfu_http {
            for (_, sub) in self.sfu_subs.drain() {
                let refs: Vec<SfuTrackCloseRef> = sub
                    .mids
                    .iter()
                    .map(|m| SfuTrackCloseRef {
                        mid: m.clone(),
                        track_name: None,
                    })
                    .collect();
                let _ = sfu.close_tracks(&sub.session_id, &refs).await;
                let _ = sub.pc.close().await;
            }
        }
        for (_, peer) in self.mesh_peers.drain() {
            let _ = peer.pc.close().await;
        }
        if let Some(mut player) = self.audio_player.lock().take() {
            player.stop();
        }
        self.keyframe_notify.notify_waiters();
    }
}

fn spawn_rtcp_pli_reader(
    sender: Arc<webrtc::rtp_transceiver::rtp_sender::RTCRtpSender>,
    event_tx: mpsc::Sender<WebRtcEvent>,
) {
    tokio::spawn(async move {
        while let Ok((rtcp_packets, _)) = sender.read_rtcp().await {
            for pkt in rtcp_packets {
                let is_pli = pkt
                    .as_any()
                    .downcast_ref::<PictureLossIndication>()
                    .is_some();
                let is_fir = pkt.as_any().downcast_ref::<FullIntraRequest>().is_some();
                if is_pli || is_fir {
                    let _ = event_tx.try_send(WebRtcEvent::KeyframeRequested);
                }
            }
        }
    });
}

fn spawn_rtcp_drain(sender: Arc<webrtc::rtp_transceiver::rtp_sender::RTCRtpSender>) {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 1500];
        while sender.read(&mut buf).await.is_ok() {}
    });
}

fn parse_watch_key(key: &str) -> Option<(String, ShareKind)> {
    let (peer_id, kind_str) = key.rsplit_once(':')?;
    let kind = match kind_str {
        "screen" => ShareKind::Screen,
        "camera" => ShareKind::Camera,
        "voice" => ShareKind::Voice,
        _ => return None,
    };
    Some((peer_id.to_string(), kind))
}
