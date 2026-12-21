use crate::events::ChannelEvent;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::watch;
use twitch_types::{ChannelLogin, WireChatMessage};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Monotonic session identifier preventing stale callbacks/packets from leaking across switches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamSessionId(pub u64);

impl StreamSessionId {
    pub fn next() -> Self {
        Self(NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl fmt::Display for StreamSessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnonReason {
    NeverSignedIn,
    SignedOut,
    SessionExpired,
    SessionRotatedLost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthStatus {
    Anonymous(AnonReason),
    AwaitingDeviceCode {
        user_code: String,
        verification_uri: String,
        expires_at_unix: u64,
    },
    SignedIn,
    Expired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthSnapshot {
    pub status: AuthStatus,
    pub login: Option<String>,
    pub user_id: Option<String>,
    pub scopes: Vec<String>,
    pub offline_retained: bool,
}

impl Default for AuthSnapshot {
    fn default() -> Self {
        Self {
            status: AuthStatus::Anonymous(AnonReason::NeverSignedIn),
            login: None,
            user_id: None,
            scopes: Vec::new(),
            offline_retained: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthCmd {
    StartDeviceFlow,
    CancelDeviceFlow,
    ForceValidate,
    EnsureFreshToken,
    SignOut,
    StepUpModScopes,
}

/// 12-state player lifecycle matching RFD 0002 P2-C6.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaState {
    #[default]
    Idle,
    Resolving,
    Loading,
    Buffering,
    Playing,
    Paused,
    Seeking,
    SwitchingTrack,
    Rebuffering,
    Recovering,
    Offline,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaSnapshot {
    pub session_id: StreamSessionId,
    pub generation_id: u64,
    pub pts_ms: u64,
    pub buffered_ms: u64,
    pub duration_ms: Option<u64>,
    pub is_live: bool,
    pub is_audio_only: bool,
    pub is_paused: bool,
    pub ad_active: bool,
    pub active_quality: String,
    pub state: MediaState,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            session_id: StreamSessionId(0),
            generation_id: 0,
            pts_ms: 0,
            buffered_ms: 0,
            duration_ms: None,
            is_live: false,
            is_audio_only: false,
            is_paused: false,
            ad_active: false,
            active_quality: String::new(),
            state: MediaState::Idle,
        }
    }
}

/// Sync, cancel-safe authentication boundary (no `tokio::sync::Mutex` across `.await`).
pub trait AuthBoundary: Send + Sync {
    fn send_cmd(&self, cmd: AuthCmd) -> bool;
    fn subscribe(&self) -> watch::Receiver<AuthSnapshot>;
    fn snapshot(&self) -> AuthSnapshot {
        self.subscribe().borrow().clone()
    }
}

/// Sync, cancel-safe network/channel-event boundary.
pub trait NetBoundary: Send + Sync {
    fn request_channel(&self, login: ChannelLogin) -> bool;
    fn request_browse(&self) -> bool;
    fn request_search(&self, query: String) -> bool;
    fn try_recv_event(&self) -> Option<ChannelEvent>;
}

/// Sync, cancel-safe chat transport boundary (IRC WSS + Helix send fallback + 7TV).
pub trait ChatBoundary: Send + Sync {
    fn join_channel(&self, login: ChannelLogin) -> bool;
    fn part_channel(&self) -> bool;
    fn send_message(&self, text: String, reply_parent_id: Option<String>) -> bool;
    fn try_recv_message(&self) -> Option<WireChatMessage>;
}

/// Sync, cancel-safe media playback boundary (single-owner feeder + `watch<MediaSnapshot>`).
pub trait MediaBoundary: Send + Sync {
    fn load(&self, session_id: StreamSessionId, url: String) -> bool;
    fn set_paused(&self, paused: bool) -> bool;
    fn set_quality(&self, name: String) -> bool;
    fn seek_ms(&self, target_ms: u64) -> bool;
    fn stop(&self) -> bool;
    fn subscribe(&self) -> watch::Receiver<MediaSnapshot>;
    fn snapshot(&self) -> MediaSnapshot {
        self.subscribe().borrow().clone()
    }
}
