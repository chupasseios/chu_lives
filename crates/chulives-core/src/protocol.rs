//! Signaling protocol types and validation helpers, 100% wire-compatible with
//! `screen-share/shared/protocol.ts`.

use serde::{Deserialize, Serialize};

/// Alphabet without ambiguous characters (`0/O`, `1/I/L`) used for room codes.
pub const CODE_ALPHABET: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const CODE_BLOCK: usize = 4;
pub const CODE_BLOCKS: usize = 2;
pub const CODE_LENGTH: usize = CODE_BLOCK * CODE_BLOCKS;

pub const MAX_PUBLICATIONS: usize = 3;
pub const MAX_CHANNELS: usize = 12;
pub const MAX_CHANNEL_NAME: usize = 32;
pub const MIN_SLUG: usize = 3;
pub const MAX_SLUG: usize = 32;
pub const MAX_CHAT_LENGTH: usize = 500;
pub const CHAT_HISTORY: usize = 50;
pub const MAX_NICKNAME: usize = 24;

/// WebSocket close code when another tab/client replaces this session.
pub const CLOSE_REPLACED: u16 = 4005;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareKind {
    Screen,
    Camera,
    Voice,
}

impl ShareKind {
    pub fn is_video(self) -> bool {
        matches!(self, ShareKind::Screen | ShareKind::Camera)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ShareKind::Screen => "screen",
            ShareKind::Camera => "camera",
            ShareKind::Voice => "voice",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SfuPublication {
    pub session_id: String,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Publication {
    pub kind: ShareKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sfu: Option<SfuPublication>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub nickname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub host: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<bool>,
    #[serde(default)]
    pub publications: Vec<Publication>,
    pub joined_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deafened: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

impl Participant {
    pub fn can_moderate(&self) -> bool {
        self.host || self.admin.unwrap_or(false)
    }

    pub fn is_sharing(&self) -> bool {
        self.publications.iter().any(|p| p.kind.is_video())
    }

    pub fn is_in_voice(&self) -> bool {
        self.publications.iter().any(|p| p.kind == ShareKind::Voice)
    }
}

pub fn same_channel(a: Option<&str>, b: Option<&str>) -> bool {
    a == b
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub locked: bool,
    pub participants: Vec<Participant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<Channel>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BanEntry {
    pub id: String,
    pub nickname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub banned_at: i64,
    pub by_nickname: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    #[serde(default)]
    pub from: String,
    pub nickname: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDescriptionInit {
    #[serde(rename = "type")]
    pub sdp_type: String,
    pub sdp: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IceCandidateInit {
    pub candidate: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_m_line_index: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username_fragment: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveLimitPayload {
    pub max_short_side: u32,
    pub max_fps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayChildPlan {
    pub id: String,
    pub stream_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SignalPayload {
    Description {
        description: SessionDescriptionInit,
    },
    Candidate {
        candidate: Option<IceCandidateInit>,
    },
    #[serde(rename = "receive-limit")]
    ReceiveLimit {
        #[serde(rename = "streamId")]
        stream_id: String,
        limit: Option<ReceiveLimitPayload>,
    },
    #[serde(rename = "relay-capacity")]
    RelayCapacity {
        #[serde(rename = "relayOk")]
        relay_ok: bool,
        cores: u32,
    },
    Watch {
        share: ShareKind,
        watching: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        constrained: Option<bool>,
    },
    Thumbnail {
        share: ShareKind,
        image: String,
    },
    #[serde(rename = "publish-lost")]
    PublishLost {
        share: ShareKind,
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undecodable: Option<bool>,
    },
    #[serde(rename = "relay-plan")]
    RelayPlan {
        children: Vec<RelayChildPlan>,
    },
    #[serde(rename = "relay-route")]
    RelayRoute {
        via: Option<String>,
        #[serde(rename = "streamIds")]
        stream_ids: Vec<String>,
    },
    #[serde(rename = "relay-ack")]
    RelayAck {
        via: Option<String>,
    },
    #[serde(rename = "relay-ok")]
    RelayOk {
        #[serde(rename = "streamIds")]
        stream_ids: Vec<String>,
    },
    #[serde(rename = "relay-lost")]
    RelayLost {},
}

/// Client -> Server WebSocket messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum ClientMessage {
    Create {
        nickname: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        avatar: Option<String>,
    },
    Join {
        code: String,
        nickname: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pin: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        resume: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        avatar: Option<String>,
    },
    Rename {
        nickname: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        avatar: Option<String>,
    },
    Avatar {
        #[serde(skip_serializing_if = "Option::is_none")]
        avatar: Option<String>,
    },
    Lock {
        locked: bool,
    },
    Publish {
        publications: Vec<Publication>,
    },
    AudioState {
        #[serde(skip_serializing_if = "Option::is_none")]
        muted: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        deafened: Option<bool>,
    },
    Chat {
        text: String,
    },
    Kick {
        id: String,
    },
    Promote {
        id: String,
        admin: bool,
    },
    Unban {
        id: String,
    },
    Signal {
        to: String,
        data: SignalPayload,
    },
    ChannelCreate {
        name: String,
    },
    ChannelDelete {
        id: String,
    },
    ChannelJoin {
        id: Option<String>,
    },
    Leave,
    Bye,
    Ping,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    RoomNotFound,
    RoomLocked,
    PinRequired,
    InvalidPin,
    RoomFull,
    InvalidNickname,
    InvalidCode,
    NotInRoom,
    NotHost,
    NotModerator,
    CannotKick,
    Kicked,
    Banned,
    RoomClosed,
    NotPermanent,
    ChannelNotFound,
    InvalidChannelName,
    TooManyChannels,
    RateLimited,
    ServerBusy,
    BadMessage,
    #[serde(other)]
    Unknown,
}

impl ErrorCode {
    pub fn terminates_room(&self) -> bool {
        matches!(self, ErrorCode::Kicked | ErrorCode::RoomClosed)
    }
}

/// Server -> Client WebSocket messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum ServerMessage {
    Joined {
        #[serde(rename = "selfId")]
        self_id: String,
        token: String,
        room: RoomState,
    },
    PeerJoin {
        peer: Participant,
    },
    PeerLeave {
        id: String,
    },
    PeerUpdate {
        peer: Participant,
    },
    PeerAudio {
        id: String,
        muted: bool,
        deafened: bool,
    },
    RoomUpdate {
        locked: bool,
        #[serde(default)]
        name: Option<String>,
    },
    Bans {
        entries: Vec<BanEntry>,
    },
    Chat {
        message: ChatMessage,
    },
    ChatHistory {
        messages: Vec<ChatMessage>,
    },
    Channels {
        channels: Vec<Channel>,
    },
    Signal {
        from: String,
        data: SignalPayload,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
    Pong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MediaMode {
    #[default]
    Mesh,
    Sfu,
}

/// Matches browser `RTCIceServer` where `urls` can be a single string or a Vec<String>.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IceUrls {
    Single(String),
    Multiple(Vec<String>),
}

impl IceUrls {
    pub fn into_vec(self) -> Vec<String> {
        match self {
            IceUrls::Single(s) => vec![s],
            IceUrls::Multiple(v) => v,
        }
    }

    pub fn as_vec(&self) -> Vec<String> {
        match self {
            IceUrls::Single(s) => vec![s.clone()],
            IceUrls::Multiple(v) => v.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IceServerConfig {
    pub urls: IceUrls,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicConfig {
    pub ice_servers: Vec<IceServerConfig>,
    pub max_participants: usize,
    pub brand: String,
    pub mode: MediaMode,
    #[serde(default = "default_true")]
    pub stream_stats: bool,
    #[serde(default)]
    pub ads: bool,
}

fn default_true() -> bool {
    true
}

impl Default for PublicConfig {
    fn default() -> Self {
        Self {
            ice_servers: vec![IceServerConfig {
                urls: IceUrls::Multiple(vec![
                    "stun:stun.l.google.com:19302".into(),
                    "stun:stun1.l.google.com:19302".into(),
                    "stun:stun2.l.google.com:19302".into(),
                    "stun:stun.cloudflare.com:3478".into(),
                ]),
                username: None,
                credential: None,
            }],
            max_participants: 12,
            brand: crate::APP_NAME.into(),
            mode: MediaMode::Mesh,
            stream_stats: true,
            ads: false,
        }
    }
}

/// Room existence preview from `GET /api/rooms/:code`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomInfoResponse {
    pub exists: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub participants: usize,
    #[serde(default)]
    pub sharing: usize,
    #[serde(default)]
    pub permanent: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub requires_pin: Option<bool>,
}

/// Checks if a string looks like a generated `XXXX-XXXX` code.
pub fn looks_like_room_code(value: &str) -> bool {
    let clean: String = value
        .chars()
        .filter(|&c| c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    clean.len() == CODE_LENGTH && clean.chars().all(|c| CODE_ALPHABET.contains(c))
}

/// Validates a permanent room slug.
pub fn is_room_slug(value: &str) -> bool {
    if value.len() < MIN_SLUG || value.len() > MAX_SLUG {
        return false;
    }
    if value.starts_with('-') || value.ends_with('-') || value.contains("--") {
        return false;
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return false;
    }
    !looks_like_room_code(value)
}

/// Extracts and formats a room code or slug from raw input or pasted invite URL.
pub fn format_room_code(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(pos) = trimmed.find("/sala/") {
        let rest = &trimmed[pos + 6..];
        let part = rest.split(['/', '?', '#']).next().unwrap_or("").trim();
        if !part.is_empty() {
            return format_room_code(part);
        }
    }
    if let Some(pos) = trimmed.find("code=") {
        let rest = &trimmed[pos + 5..];
        let part = rest.split(['&', '#']).next().unwrap_or("").trim();
        if !part.is_empty() {
            return format_room_code(part);
        }
    }

    let alnum: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if alnum.len() == CODE_LENGTH && looks_like_room_code(&alnum) {
        let upper = alnum.to_ascii_uppercase();
        return format!("{}-{}", &upper[..CODE_BLOCK], &upper[CODE_BLOCK..]);
    }

    trimmed.chars().take(40).collect()
}

/// Returns true if the entered string is a complete room code or valid permanent room slug.
pub fn is_complete_room_code(code: &str) -> bool {
    let trimmed = code.trim();
    let alnum: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if alnum.len() == CODE_LENGTH && looks_like_room_code(&alnum) {
        return true;
    }
    is_room_slug(&trimmed.to_ascii_lowercase())
}

/// Computes 1-2 uppercase initials for a nickname avatar.
pub fn initials_of(nickname: &str) -> String {
    let words: Vec<&str> = nickname.split_whitespace().collect();
    match words.as_slice() {
        [] => "??".into(),
        [single] => single.chars().take(2).collect::<String>().to_uppercase(),
        [first, second, ..] => {
            let a = first.chars().next().unwrap_or('?');
            let b = second.chars().next().unwrap_or('?');
            format!("{a}{b}").to_uppercase()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_messages_serialize_to_screen_share_wire_format() {
        let create = ClientMessage::Create {
            nickname: "Alice".into(),
            avatar: None,
        };
        assert_eq!(
            serde_json::to_string(&create).unwrap(),
            r#"{"t":"create","nickname":"Alice"}"#
        );

        let join = ClientMessage::Join {
            code: "KJ7P-2M4Q".into(),
            nickname: "Bob".into(),
            pin: Some("1234".into()),
            resume: None,
            avatar: None,
        };
        assert_eq!(
            serde_json::to_string(&join).unwrap(),
            r#"{"t":"join","code":"KJ7P-2M4Q","nickname":"Bob","pin":"1234"}"#
        );

        let watch = ClientMessage::Signal {
            to: "peer-2".into(),
            data: SignalPayload::Watch {
                share: ShareKind::Screen,
                watching: true,
                constrained: None,
            },
        };
        assert_eq!(
            serde_json::to_string(&watch).unwrap(),
            r#"{"t":"signal","to":"peer-2","data":{"kind":"watch","share":"screen","watching":true}}"#
        );

        let ping = ClientMessage::Ping;
        assert_eq!(serde_json::to_string(&ping).unwrap(), r#"{"t":"ping"}"#);
    }

    #[test]
    fn server_messages_deserialize_from_screen_share_wire_format() {
        let joined_json = r#"{
            "t": "joined",
            "selfId": "abc123",
            "token": "tok-xyz",
            "room": {
                "code": "KJ7P-2M4Q",
                "locked": false,
                "participants": [{
                    "id": "abc123",
                    "nickname": "Alice",
                    "host": true,
                    "publications": [{"kind": "screen", "streamId": "stream-1"}],
                    "joinedAt": 1700000000000
                }]
            }
        }"#;
        let msg: ServerMessage = serde_json::from_str(joined_json).unwrap();
        match msg {
            ServerMessage::Joined {
                self_id,
                token,
                room,
            } => {
                assert_eq!(self_id, "abc123");
                assert_eq!(token, "tok-xyz");
                assert_eq!(room.code, "KJ7P-2M4Q");
                assert_eq!(room.participants.len(), 1);
                assert!(room.participants[0].is_sharing());
            }
            other => panic!("unexpected: {other:?}"),
        }

        let err_json = r#"{"t":"error","code":"pin_required","message":"PIN obrigatorio"}"#;
        let err: ServerMessage = serde_json::from_str(err_json).unwrap();
        assert!(matches!(
            err,
            ServerMessage::Error {
                code: ErrorCode::PinRequired,
                ..
            }
        ));
    }

    #[test]
    fn room_code_and_slug_formatting() {
        assert_eq!(format_room_code("kj7p2m4q"), "KJ7P-2M4Q");
        assert_eq!(
            format_room_code("https://live.chupasseios.com/sala/KJ7P-2M4Q"),
            "KJ7P-2M4Q"
        );
        assert_eq!(
            format_room_code("https://live.chupasseios.com/sala/daily-dos-devs"),
            "daily-dos-devs"
        );
        assert!(is_complete_room_code("KJ7P-2M4Q"));
        assert!(is_complete_room_code("daily-dos-devs"));
        assert!(!is_complete_room_code("ab"));
        assert!(!is_room_slug("kj7p2m4q")); // looks like random code
    }
}
