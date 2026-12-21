use crate::i18n::Lang;
use std::sync::Arc;
use twitch_types::{ChannelLogin, WireChatMessage, WireEmoteV3};

/// Domain events emitted by EventSub WS, IRC WSS, and channel discovery actors.
#[derive(Clone, Debug)]
pub enum ChannelEvent {
    StreamOnline {
        login: ChannelLogin,
    },
    StreamOffline {
        login: ChannelLogin,
    },
    ChannelUpdated {
        login: ChannelLogin,
        title: String,
        category: String,
    },
    ChatMessage(WireChatMessage),
    EmotesUpdated {
        login: ChannelLogin,
        emotes: Arc<[WireEmoteV3]>,
    },
    RaidIncoming {
        from_broadcaster_id: String,
        from_login: String,
        viewer_count: u64,
    },
    RaidOutgoing {
        to_login: ChannelLogin,
        countdown_secs: u64,
    },
    PointsBonusClaimable {
        claim_id: String,
        points: u64,
    },
    PollUpdated {
        poll_id: String,
        title: String,
        status: String,
    },
    PredictionUpdated {
        prediction_id: String,
        title: String,
        status: String,
    },
    IntegrityReadOnly {
        cooldown_secs: u64,
    },
    ModerationNotice {
        message: String,
    },
}

/// Interactive overlay state attached to the active channel (RFD 0002 P2-C5).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelOverlayState {
    pub active_poll_id: Option<String>,
    pub active_prediction_id: Option<String>,
    pub bonus_claim_id: Option<String>,
    pub incoming_raid_from: Option<String>,
    pub incoming_raid_viewers: u64,
    pub outgoing_raid_target: Option<ChannelLogin>,
    pub outgoing_raid_secs_left: u64,
    pub integrity_read_only: bool,
}

/// Non-cancellable channel mutation owned by `MutationActor` (RFD 400 / P2-C5 §5).
///
/// # Cancel safety
/// Once handed to `MutationActor` and dispatched, `execute` consumes `self` by value and
/// runs to completion within the actor's 3 s shutdown grace-drain window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelMutationOp {
    ClaimBonusPoints {
        channel_id: String,
        claim_id: String,
    },
    RedeemCustomReward {
        channel_id: String,
        reward_id: String,
        user_input: Option<String>,
    },
    VotePoll {
        poll_id: String,
        choice_id: String,
    },
    MakePrediction {
        prediction_id: String,
        outcome_id: String,
        points: u64,
    },
    FollowChannel {
        channel_id: String,
    },
    UnfollowChannel {
        channel_id: String,
    },
    BanUser {
        broadcaster_id: String,
        user_id: String,
        duration_secs: Option<u32>,
        reason: Option<String>,
    },
    UnbanUser {
        broadcaster_id: String,
        user_id: String,
    },
    WarnUser {
        broadcaster_id: String,
        user_id: String,
        reason: String,
    },
    DeleteMessage {
        broadcaster_id: String,
        message_id: String,
    },
}

impl ChannelMutationOp {
    /// Consumes this mutation and invokes `runner`, enforcing single-execution ownership.
    pub async fn execute<F, Fut, R>(self, runner: F) -> R
    where
        F: FnOnce(Self) -> Fut,
        Fut: std::future::Future<Output = R>,
    {
        runner(self).await
    }
}

/// Top-level commands sent from UI / remote / raid countdown to the app coordinator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppCmd {
    SwitchChannel(ChannelLogin),
    OpenVod(String),
    OpenClip(String),
    ToggleChat,
    SetQuality(String),
    SetLanguage(Lang),
    CancelRaid,
    Quit,
}
