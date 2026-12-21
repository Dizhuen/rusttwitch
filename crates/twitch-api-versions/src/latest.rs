pub mod auth {
    pub use crate::v1::auth::{
        DeviceCodeResponse, OAuthErrorResponse, OAuthTokenResponse, StoredSessionV1,
        TokenValidateResponse,
    };
}

pub mod gql {
    pub use crate::v1::gql::{
        ClipAccessTokenData, ClipVideoQuality, GqlCategoryInfo, GqlChannelInfo, GqlError,
        GqlRequest, GqlResponse, GqlSearchResult, GqlStreamCard, PlaybackAccessToken,
        PlaybackAuthorization, PlaybackChansub, PlaybackPrivate, PlaybackTokenValue,
    };
    pub use crate::v2::gql::{
        PersistedQueryExtensions, PersistedQueryMeta, PersistedQueryRequest, VodTokenLimits,
    };
}

pub mod helix {
    pub use crate::v1::helix::{
        AnnouncementRequest, BanUserData, BanUserRequest, BanUserRequestData, BanUserResponse,
        ChannelLogin, ChannelModerator, ChannelVip, ChatDropReason, HelixChannelInfo, HelixGame,
        HelixPage, HelixPagination, HelixSearchChannel, HelixUser, SendChatMessageData,
        SendChatMessageRequest, SendChatMessageResponse, StreamEntry, WarnUserData,
        WarnUserRequest, WarnUserRequestData, WireEventSubFrame, WireEventSubMetadata,
        WireEventSubSubscription, WireEventSubTransport, WireEventSubWelcomeSession,
        WireSubscriptionPayload,
    };
}

pub mod usher {
    pub use crate::v1::usher::{
        HlsDateRange, HlsDateRangeClass, HlsPlaylistParams, HlsVideoRendition, PlaybackSnapshot,
        TwitchHlsInfo, UsherLiveParams, UsherVodParams,
    };
}

pub mod chat {
    pub use crate::v1::chat::{
        WireChatBadge, WireChatMessage, WireEmoteRange, WireRoomState, WireUserNoticeKind,
    };
}

pub mod seventv_rest {
    pub use crate::v1::seventv_rest::{
        WireBttvEmote, WireBttvUserResponse, WireEgVaultSubscription, WireEmoteDataV3,
        WireEmoteFileV3, WireEmoteHostV3, WireEmoteSetV3, WireEmoteV3, WireFfzEmote,
        WireFfzRoomResponse, WireFfzSet, WirePresenceReqV3, WireSevenTvUserConnection,
        WireUserLookupV3,
    };
}

pub mod seventv_ws {
    pub use crate::v1::seventv_ws::{
        EventApiFrame, WireChangeField, WireChangeMap, WireEventApiAck, WireEventApiDispatch,
        WireEventApiError, WireEventApiHello, WireEventApiSubscribe,
    };
}

pub mod seventv_config {
    pub use crate::v1::seventv_config::{
        CLIENT_ONLY_BYPASS_CHAR_KEY, HighlightDef, SEVENTV_CONFIG_KEYS_V1, SerializedSettingEntry,
        SerializedSettings, SevenTvConfigV1, UPSTREAM_NS_KEYS_V1,
    };
}
