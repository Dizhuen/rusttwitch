use serde_json::json;
use std::collections::BTreeSet;
use twitch_api_versions::latest::auth::{
    DeviceCodeResponse, OAuthErrorResponse, OAuthTokenResponse, StoredSessionV1,
    TokenValidateResponse,
};
use twitch_api_versions::latest::chat::{
    WireChatBadge, WireChatMessage, WireEmoteRange, WireRoomState, WireUserNoticeKind,
};
use twitch_api_versions::latest::gql::{
    ClipAccessTokenData, ClipVideoQuality, GqlCategoryInfo, GqlChannelInfo, GqlRequest,
    GqlResponse, GqlSearchResult, GqlStreamCard, PersistedQueryExtensions, PersistedQueryMeta,
    PersistedQueryRequest, PlaybackAccessToken, PlaybackTokenValue, VodTokenLimits,
};
use twitch_api_versions::latest::helix::{
    AnnouncementRequest, BanUserRequest, BanUserRequestData, BanUserResponse, ChannelLogin,
    ChannelModerator, ChannelVip, ChatDropReason, HelixChannelInfo, HelixGame, HelixPage,
    HelixSearchChannel, HelixUser, SendChatMessageData, SendChatMessageRequest,
    SendChatMessageResponse, StreamEntry, WarnUserData, WarnUserRequest, WarnUserRequestData,
    WireEventSubFrame, WireEventSubMetadata, WireEventSubSubscription, WireEventSubTransport,
    WireEventSubWelcomeSession, WireSubscriptionPayload,
};
use twitch_api_versions::latest::seventv_config::{
    CLIENT_ONLY_BYPASS_CHAR_KEY, HighlightDef, SEVENTV_CONFIG_KEYS_V1, SerializedSettingEntry,
    SerializedSettings, SevenTvConfigV1, UPSTREAM_NS_KEYS_V1,
};
use twitch_api_versions::latest::seventv_rest::{
    WireBttvUserResponse, WireEgVaultSubscription, WireEmoteDataV3, WireEmoteFileV3,
    WireEmoteHostV3, WireEmoteSetV3, WireEmoteV3, WireFfzRoomResponse, WirePresenceReqV3,
    WireUserLookupV3,
};
use twitch_api_versions::latest::seventv_ws::{
    EventApiFrame, WireChangeField, WireChangeMap, WireEventApiAck, WireEventApiDispatch,
    WireEventApiError, WireEventApiHello, WireEventApiSubscribe,
};
use twitch_api_versions::latest::usher::{
    HlsDateRange, HlsDateRangeClass, HlsPlaylistParams, HlsVideoRendition, PlaybackSnapshot,
    TwitchHlsInfo, UsherLiveParams, UsherVodParams,
};

#[test]
fn seventv_config_has_exact_106_unique_keys_with_exact_casing() {
    assert_eq!(SEVENTV_CONFIG_KEYS_V1.len(), 106);
    let unique: BTreeSet<&str> = SEVENTV_CONFIG_KEYS_V1.iter().copied().collect();
    assert_eq!(unique.len(), 106);
    assert!(unique.contains("vanity.7tv_Badges"));
    assert!(!unique.contains("vanity.7tv_badges"));
    assert!(!unique.contains(CLIENT_ONLY_BYPASS_CHAR_KEY));
    assert!(unique.contains("app.version"));
    assert!(unique.contains("commands.song.oauth"));
    for ns in UPSTREAM_NS_KEYS_V1 {
        assert!(unique.contains(ns), "missing upstream ns key {ns}");
    }
}

#[test]
fn seventv_config_direct_serde_roundtrip_omits_7_fields_and_restores_defaults() {
    let mut cfg = SevenTvConfigV1 {
        auth_token: "super-secret-7tv-jwt".to_owned(),
        song_cmd_audd_key: "0123456789abcdef0123456789abcdef".to_owned(),
        ..SevenTvConfigV1::default()
    };
    cfg.emote_usage.insert("emote1".to_owned(), 42);
    cfg.collapsed_sets.insert("global".to_owned());
    cfg.april_fools_2025_dismissed = true;
    cfg.april_fools_2026_dismissed = true;
    cfg.spam_bypass_char = "tag_e0000".to_owned();
    cfg.emote_favorites.insert("fav_emote_1".to_owned());
    cfg.extra
        .insert("future.browser_flag".to_owned(), json!({"enabled": true}));

    let raw = serde_json::to_string(&cfg).expect("serialize SevenTvConfigV1");
    assert!(!raw.contains("super-secret-7tv-jwt"));
    assert!(!raw.contains("0123456789abcdef0123456789abcdef"));
    assert!(!raw.contains("auth_token"));
    assert!(!raw.contains("song_cmd_audd_key"));
    assert!(!raw.contains("emote_usage"));
    assert!(!raw.contains("collapsed_sets"));
    assert!(!raw.contains("april_fools_2025_dismissed"));
    assert!(!raw.contains("april_fools_2026_dismissed"));
    assert!(!raw.contains("spam_bypass_char"));

    let dbg = format!("{cfg:?}");
    assert!(!dbg.contains("super-secret-7tv-jwt"));
    assert!(!dbg.contains("0123456789abcdef0123456789abcdef"));
    assert!(dbg.contains("[REDACTED]"));

    let back: SevenTvConfigV1 = serde_json::from_str(&raw).expect("deserialize SevenTvConfigV1");
    assert_eq!(back.auth_token, "");
    assert_eq!(back.song_cmd_audd_key, "");
    assert!(back.emote_usage.is_empty());
    assert!(back.collapsed_sets.is_empty());
    assert!(!back.april_fools_2025_dismissed);
    assert!(!back.april_fools_2026_dismissed);
    assert_eq!(back.spam_bypass_char, "cgj_034f");
    assert!(back.emote_favorites.contains("fav_emote_1"));
    assert_eq!(
        back.extra.get("future.browser_flag"),
        Some(&json!({"enabled": true}))
    );
}

#[test]
fn seventv_serialized_settings_exports_99_keys_and_roundtrips_with_extra() {
    let mut cfg = SevenTvConfigV1 {
        app_version: Some("3.1.0".to_owned()),
        auth_token: "secret-jwt".to_owned(),
        song_cmd_audd_key: "audd-secret-key-0123456789abcdef".to_owned(),
        seventv_badges: false,
        emote_scale: 1.5,
        chat_line_limit: 220,
        hide_stories: true,
        hide_whispers_mode: 2,
        spam_bypass_char: "tag_e0000".to_owned(),
        ..SevenTvConfigV1::default()
    };
    cfg.emote_favorites.insert("pepe".to_owned());
    cfg.highlights_custom.insert(
        "rust".to_owned(),
        HighlightDef {
            pattern: "rust".to_owned(),
            color: "#9146FF".to_owned(),
            regex: false,
            case_sensitive: false,
            sound: true,
        },
    );
    cfg.extra
        .insert("extension.unknown_future_key".to_owned(), json!(123));

    let exported: SerializedSettings = cfg.to_serialized_settings(1_700_000_000);
    // 106 total - 1 app.version - 5 upstream ns - 1 hardened commands.song.oauth = 99 + 1 extra
    assert_eq!(exported.settings.len(), 100);

    let keys: BTreeSet<&str> = exported.settings.iter().map(|s| s.key.as_str()).collect();
    assert!(keys.contains("vanity.7tv_Badges"));
    assert!(keys.contains("extension.unknown_future_key"));
    assert!(!keys.contains("app.version"));
    assert!(!keys.contains("commands.song.oauth"));
    assert!(!keys.contains(CLIENT_ONLY_BYPASS_CHAR_KEY));
    for ns in UPSTREAM_NS_KEYS_V1 {
        assert!(!keys.contains(ns));
    }

    let exported_json = serde_json::to_string(&exported).unwrap();
    assert!(!exported_json.contains("secret-jwt"));
    assert!(!exported_json.contains("audd-secret-key-0123456789abcdef"));

    let fav = exported
        .settings
        .iter()
        .find(|s| s.key == "ui.emote_menu.favorites")
        .unwrap();
    assert_eq!(fav.constructor_name.as_deref(), Some("Set"));

    let hl = exported
        .settings
        .iter()
        .find(|s| s.key == "highlights.custom")
        .unwrap();
    assert_eq!(hl.constructor_name.as_deref(), Some("Map"));

    let mut target = SevenTvConfigV1::default();
    let mut with_injected_secret = exported;
    with_injected_secret.settings.push(SerializedSettingEntry {
        key: "commands.song.oauth".to_owned(),
        ty: "string".to_owned(),
        value: json!("should-not-stick"),
        timestamp: 1,
        constructor_name: None,
    });
    target.apply_serialized_settings(&with_injected_secret);
    assert!(!target.seventv_badges);
    assert!((target.emote_scale - 1.5).abs() < f32::EPSILON);
    assert_eq!(target.chat_line_limit, 220);
    assert!(target.hide_stories);
    assert_eq!(target.hide_whispers_mode, 2);
    assert!(target.emote_favorites.contains("pepe"));
    assert!(target.highlights_custom.contains_key("rust"));
    assert_eq!(
        target.extra.get("extension.unknown_future_key"),
        Some(&json!(123))
    );
    assert_eq!(target.song_cmd_audd_key, "");
}

#[test]
fn auth_dtos_roundtrip_and_redact_debug() {
    let sess = StoredSessionV1 {
        schema_version: 1,
        client_id: "pub_client".to_owned(),
        access_token: "tok_access_secret".to_owned(),
        refresh_token: "tok_refresh_secret".to_owned(),
        expires_at_unix: 2000,
        refresh_token_issued_at_unix: 1000,
        scopes: vec!["chat:read".to_owned()],
        user_id: "42".to_owned(),
        login: "tester".to_owned(),
    };
    let dbg = format!("{sess:?}");
    assert!(!dbg.contains("tok_access_secret"));
    assert!(!dbg.contains("tok_refresh_secret"));
    assert!(dbg.contains("[REDACTED]"));
    assert!(!sess.is_access_token_expiring_within(1500, 300));
    assert!(sess.is_access_token_expiring_within(1750, 300));
    assert!(!sess.is_refresh_token_expired(1000 + 86400));
    assert!(sess.is_refresh_token_expired(1000 + 2_592_000));
    assert!(sess.has_scope("chat:read"));
    let back: StoredSessionV1 =
        serde_json::from_str(&serde_json::to_string(&sess).unwrap()).unwrap();
    assert_eq!(sess, back);

    let dc = DeviceCodeResponse {
        device_code: "secret_device_code".to_owned(),
        user_code: "ABCD1234".to_owned(),
        verification_uri: "https://www.twitch.tv/activate?public=true&device-code=ABCD1234"
            .to_owned(),
        expires_in: 1800,
        interval: 5,
    };
    assert!(!format!("{dc:?}").contains("secret_device_code"));
    let dc_back: DeviceCodeResponse =
        serde_json::from_str(&serde_json::to_string(&dc).unwrap()).unwrap();
    assert_eq!(dc, dc_back);

    let tok = OAuthTokenResponse {
        access_token: "acc_sec".to_owned(),
        refresh_token: "ref_sec".to_owned(),
        expires_in: 14000,
        scope: vec!["user:read:follows".to_owned()],
        token_type: "bearer".to_owned(),
    };
    assert!(!format!("{tok:?}").contains("acc_sec"));
    assert!(!format!("{tok:?}").contains("ref_sec"));
    let tok_back: OAuthTokenResponse =
        serde_json::from_str(&serde_json::to_string(&tok).unwrap()).unwrap();
    assert_eq!(tok, tok_back);

    let val = TokenValidateResponse {
        client_id: "pub_client".to_owned(),
        login: "tester".to_owned(),
        scopes: vec!["chat:read".to_owned()],
        user_id: "42".to_owned(),
        expires_in: 12000,
    };
    let val_back: TokenValidateResponse =
        serde_json::from_str(&serde_json::to_string(&val).unwrap()).unwrap();
    assert_eq!(val, val_back);

    let err = OAuthErrorResponse {
        status: Some(400),
        message: Some("authorization_pending".to_owned()),
        error: None,
    };
    assert_eq!(
        serde_json::from_str::<OAuthErrorResponse>(&serde_json::to_string(&err).unwrap()).unwrap(),
        err
    );
}

#[test]
fn gql_helix_usher_chat_and_seventv_dtos_roundtrip() {
    // GQL v1 & v2
    let pat = PlaybackAccessToken {
        value: r#"{"authorization":{"forbidden":false,"reason":""}}"#.to_owned(),
        signature: "deadbeef".to_owned(),
    };
    assert_eq!(
        serde_json::from_str::<PlaybackAccessToken>(&serde_json::to_string(&pat).unwrap()).unwrap(),
        pat
    );
    let ptv: PlaybackTokenValue = serde_json::from_str(&pat.value).unwrap();
    assert!(!ptv.authorization.forbidden);

    let clip = ClipAccessTokenData {
        id: "clip1".to_owned(),
        playback_access_token: pat,
        video_qualities: vec![ClipVideoQuality {
            quality: "1080".to_owned(),
            frame_rate: 0.0,
            source_url: "https://production.assets.clips.twitchcdn.net/test.mp4".to_owned(),
        }],
    };
    assert_eq!(
        serde_json::from_str::<ClipAccessTokenData>(&serde_json::to_string(&clip).unwrap())
            .unwrap(),
        clip
    );

    let search = GqlSearchResult {
        channels: vec![GqlChannelInfo {
            id: "1".to_owned(),
            login: "streamer".to_owned(),
            display_name: "Streamer".to_owned(),
            profile_image_url: String::new(),
            description: "desc".to_owned(),
            is_live: true,
        }],
        categories: vec![GqlCategoryInfo {
            id: "2".to_owned(),
            name: "Just Chatting".to_owned(),
            display_name: "Just Chatting".to_owned(),
            box_art_url: String::new(),
            viewers_count: 1000,
        }],
        live_streams: vec![GqlStreamCard {
            id: "3".to_owned(),
            broadcaster_id: "1".to_owned(),
            broadcaster_login: "streamer".to_owned(),
            broadcaster_name: "Streamer".to_owned(),
            title: "Hello".to_owned(),
            game_name: "Just Chatting".to_owned(),
            viewers_count: 500,
            preview_image_url: String::new(),
            language: "en".to_owned(),
        }],
    };
    assert_eq!(
        serde_json::from_str::<GqlSearchResult>(&serde_json::to_string(&search).unwrap()).unwrap(),
        search
    );

    let gql_req = GqlRequest {
        operation_name: "Test".to_owned(),
        query: "query { test }".to_owned(),
        variables: json!({}),
    };
    assert_eq!(
        serde_json::from_str::<GqlRequest>(&serde_json::to_string(&gql_req).unwrap()).unwrap(),
        gql_req
    );
    let gql_resp: GqlResponse<GqlSearchResult> = GqlResponse {
        data: Some(search),
        errors: vec![],
    };
    assert_eq!(
        serde_json::from_str::<GqlResponse<GqlSearchResult>>(
            &serde_json::to_string(&gql_resp).unwrap()
        )
        .unwrap(),
        gql_resp
    );

    let pq = PersistedQueryRequest {
        operation_name: "VideoAccessToken_Clip".to_owned(),
        variables: json!({"slug": "abc"}),
        extensions: PersistedQueryExtensions {
            persisted_query: PersistedQueryMeta {
                version: 1,
                sha256_hash: "36b89d2507fce29e5ca551df756d27c1cfe079e2609642b4390aa4c35796eb11"
                    .to_owned(),
            },
        },
    };
    assert_eq!(
        serde_json::from_str::<PersistedQueryRequest>(&serde_json::to_string(&pq).unwrap())
            .unwrap(),
        pq
    );

    let limits = VodTokenLimits {
        maximum_resolution: Some("1080p60".to_owned()),
        maximum_video_bitrate_kbps: Some(8000),
        maximum_resolution_reasons: vec![],
        is_dvr: true,
    };
    assert_eq!(
        serde_json::from_str::<VodTokenLimits>(&serde_json::to_string(&limits).unwrap()).unwrap(),
        limits
    );

    // Helix & EventSub
    let page: HelixPage<HelixUser> = HelixPage {
        data: vec![HelixUser {
            id: "1".to_owned(),
            login: "u".to_owned(),
            display_name: "U".to_owned(),
            user_type: String::new(),
            broadcaster_type: "partner".to_owned(),
            description: String::new(),
            profile_image_url: String::new(),
            offline_image_url: String::new(),
            created_at: String::new(),
        }],
        pagination: None,
    };
    assert_eq!(
        serde_json::from_str::<HelixPage<HelixUser>>(&serde_json::to_string(&page).unwrap())
            .unwrap(),
        page
    );

    let stream = StreamEntry {
        id: "s1".to_owned(),
        user_id: "1".to_owned(),
        user_login: ChannelLogin("u".to_owned()),
        user_name: "U".to_owned(),
        game_name: "Rust".to_owned(),
        title: "Coding".to_owned(),
        viewer_count: 100,
        thumbnail_url: String::new(),
    };
    assert_eq!(
        serde_json::from_str::<StreamEntry>(&serde_json::to_string(&stream).unwrap()).unwrap(),
        stream
    );

    let _ = (
        HelixGame {
            id: "1".to_owned(),
            name: "g".to_owned(),
            box_art_url: String::new(),
            igdb_id: String::new(),
        },
        HelixSearchChannel {
            id: "1".to_owned(),
            broadcaster_login: "b".to_owned(),
            display_name: "B".to_owned(),
            game_id: String::new(),
            game_name: String::new(),
            is_live: true,
            title: String::new(),
            thumbnail_url: String::new(),
            broadcaster_language: "en".to_owned(),
            started_at: String::new(),
        },
        HelixChannelInfo {
            broadcaster_id: "1".to_owned(),
            broadcaster_login: "b".to_owned(),
            broadcaster_name: "B".to_owned(),
            broadcaster_language: "en".to_owned(),
            game_id: String::new(),
            game_name: String::new(),
            title: String::new(),
            delay: 0,
            tags: vec![],
        },
    );

    let send_req = SendChatMessageRequest {
        broadcaster_id: "1".to_owned(),
        sender_id: "2".to_owned(),
        message: "hi".to_owned(),
        reply_parent_message_id: None,
    };
    let send_resp = SendChatMessageResponse {
        data: vec![SendChatMessageData {
            message_id: "m1".to_owned(),
            is_sent: false,
            drop_reason: Some(ChatDropReason {
                code: "msg_slowmode".to_owned(),
                message: "slow mode".to_owned(),
            }),
        }],
    };
    assert_eq!(
        serde_json::from_str::<SendChatMessageRequest>(&serde_json::to_string(&send_req).unwrap())
            .unwrap(),
        send_req
    );
    assert_eq!(
        serde_json::from_str::<SendChatMessageResponse>(
            &serde_json::to_string(&send_resp).unwrap()
        )
        .unwrap(),
        send_resp
    );

    let ban_req = BanUserRequest {
        data: BanUserRequestData {
            user_id: "9".to_owned(),
            duration: Some(600),
            reason: Some("spam".to_owned()),
        },
    };
    let ban_resp = BanUserResponse { data: vec![] };
    let warn_req = WarnUserRequest {
        data: WarnUserRequestData {
            user_id: "9".to_owned(),
            reason: "careful".to_owned(),
        },
    };
    let warn_data = WarnUserData {
        broadcaster_id: "1".to_owned(),
        user_id: "9".to_owned(),
        moderator_id: "2".to_owned(),
        reason: "careful".to_owned(),
    };
    let ann = AnnouncementRequest {
        message: "hello".to_owned(),
        color: Some("purple".to_owned()),
    };
    let mod_u = ChannelModerator {
        user_id: "2".to_owned(),
        user_login: "m".to_owned(),
        user_name: "M".to_owned(),
    };
    let vip_u = ChannelVip {
        user_id: "3".to_owned(),
        user_login: "v".to_owned(),
        user_name: "V".to_owned(),
    };
    assert_eq!(
        serde_json::from_str::<BanUserRequest>(&serde_json::to_string(&ban_req).unwrap()).unwrap(),
        ban_req
    );
    assert_eq!(
        serde_json::from_str::<BanUserResponse>(&serde_json::to_string(&ban_resp).unwrap())
            .unwrap(),
        ban_resp
    );
    assert_eq!(
        serde_json::from_str::<WarnUserRequest>(&serde_json::to_string(&warn_req).unwrap())
            .unwrap(),
        warn_req
    );
    assert_eq!(
        serde_json::from_str::<WarnUserData>(&serde_json::to_string(&warn_data).unwrap()).unwrap(),
        warn_data
    );
    assert_eq!(
        serde_json::from_str::<AnnouncementRequest>(&serde_json::to_string(&ann).unwrap()).unwrap(),
        ann
    );
    assert_eq!(
        serde_json::from_str::<ChannelModerator>(&serde_json::to_string(&mod_u).unwrap()).unwrap(),
        mod_u
    );
    assert_eq!(
        serde_json::from_str::<ChannelVip>(&serde_json::to_string(&vip_u).unwrap()).unwrap(),
        vip_u
    );

    let es = WireEventSubFrame {
        metadata: WireEventSubMetadata {
            message_id: "mid".to_owned(),
            message_type: "session_welcome".to_owned(),
            message_timestamp: "2026-12-21T00:00:00Z".to_owned(),
            subscription_type: None,
            subscription_version: None,
        },
        payload: WireSubscriptionPayload {
            session: Some(WireEventSubWelcomeSession {
                id: "sid".to_owned(),
                status: "connected".to_owned(),
                keepalive_timeout_seconds: Some(30),
                reconnect_url: None,
                connected_at: "2026-12-21T00:00:00Z".to_owned(),
            }),
            subscription: Some(WireEventSubSubscription {
                id: "sub1".to_owned(),
                status: "enabled".to_owned(),
                sub_type: "stream.online".to_owned(),
                version: "1".to_owned(),
                cost: 1,
                condition: json!({"broadcaster_user_id": "1"}),
                transport: WireEventSubTransport {
                    method: "websocket".to_owned(),
                    session_id: Some("sid".to_owned()),
                },
                created_at: "2026-12-21T00:00:00Z".to_owned(),
            }),
            event: None,
        },
    };
    assert_eq!(
        serde_json::from_str::<WireEventSubFrame>(&serde_json::to_string(&es).unwrap()).unwrap(),
        es
    );

    // Usher
    let _ = (
        HlsPlaylistParams {
            channel_login: "u".to_owned(),
            token: "t".to_owned(),
            sig: "s".to_owned(),
            allow_source: true,
            fast_bread: true,
        },
        PlaybackSnapshot {
            width: 1280,
            height: 720,
            fps: 60.0,
            throughput_kbps: 4000,
            buffer_ms: 2500,
            latency_ms: 3000,
            dropped_frames: 0,
            backend: "starfish".to_owned(),
        },
    );
    let ul = UsherLiveParams {
        channel_login: "u".to_owned(),
        raw_token: "{}".to_owned(),
        sig: "sig".to_owned(),
        allow_source: true,
        allow_audio_only: true,
        fast_bread: true,
        playlist_include_framerate: true,
        reassignments_supported: true,
        supported_codecs: "avc1".to_owned(),
        p: 1234567,
        play_session_id: "0123456789abcdef0123456789abcdef".to_owned(),
        transcode_mode: "cbr_v1".to_owned(),
    };
    let uv = UsherVodParams {
        vod_id: "123".to_owned(),
        raw_nauth: "{}".to_owned(),
        nauthsig: "sig".to_owned(),
        allow_source: true,
        playlist_include_framerate: true,
        supported_codecs: "avc1".to_owned(),
        p: 7654321,
        play_session_id: "fedcba9876543210fedcba9876543210".to_owned(),
    };
    let dr = HlsDateRange {
        id: "ad1".to_owned(),
        class: HlsDateRangeClass::TwitchStitchedAd,
        start_date: "2026-12-21T00:00:00Z".to_owned(),
        duration_secs: Some(30.0),
        attributes: Default::default(),
    };
    let info = TwitchHlsInfo::default();
    let rend = HlsVideoRendition {
        group_id: "chunked".to_owned(),
        name: "1080p60".to_owned(),
        autoselect: true,
        is_default: true,
        width: Some(1920),
        height: Some(1080),
        frame_rate_millihz: Some(60000),
        bandwidth_bps: 8_000_000,
        codecs: Some("avc1.64002A,mp4a.40.2".to_owned()),
        uri: None,
    };
    assert_eq!(
        serde_json::from_str::<UsherLiveParams>(&serde_json::to_string(&ul).unwrap()).unwrap(),
        ul
    );
    assert_eq!(
        serde_json::from_str::<UsherVodParams>(&serde_json::to_string(&uv).unwrap()).unwrap(),
        uv
    );
    assert_eq!(
        serde_json::from_str::<HlsDateRange>(&serde_json::to_string(&dr).unwrap()).unwrap(),
        dr
    );
    assert_eq!(
        serde_json::from_str::<TwitchHlsInfo>(&serde_json::to_string(&info).unwrap()).unwrap(),
        info
    );
    assert_eq!(
        serde_json::from_str::<HlsVideoRendition>(&serde_json::to_string(&rend).unwrap()).unwrap(),
        rend
    );

    // Chat & 7TV REST/WS
    let chat_msg = WireChatMessage {
        id: "1".to_owned(),
        channel_id: "2".to_owned(),
        user_id: "3".to_owned(),
        user_login: "u".to_owned(),
        display_name: "U".to_owned(),
        color: Some("#9146FF".to_owned()),
        badges: vec!["moderator/1".to_owned()],
        text: "Привет".to_owned(),
        timestamp_ms: 1,
        is_action: false,
        is_deleted: false,
        reply_parent_msg_id: None,
    };
    assert_eq!(
        serde_json::from_str::<WireChatMessage>(&serde_json::to_string(&chat_msg).unwrap())
            .unwrap(),
        chat_msg
    );
    let _ = (
        WireChatBadge {
            set_id: "mod".to_owned(),
            version: "1".to_owned(),
        },
        WireEmoteRange {
            emote_id: "25".to_owned(),
            start_scalar: 0,
            end_scalar: 4,
        },
        WireRoomState::default(),
        WireUserNoticeKind::Raid,
    );

    let eset = WireEmoteSetV3 {
        id: "global".to_owned(),
        name: "Global".to_owned(),
        flags: 0,
        emotes: vec![WireEmoteV3 {
            id: "e1".to_owned(),
            name: "KEKW".to_owned(),
            active_flags: 0,
            model_flags: 0,
            animated: false,
            listed: true,
            host_url: "//cdn.7tv.app/emote/e1".to_owned(),
        }],
    };
    let edata = WireEmoteDataV3 {
        id: "e1".to_owned(),
        name: "KEKW".to_owned(),
        flags: 256,
        animated: true,
        listed: true,
        host: WireEmoteHostV3 {
            url: "//cdn.7tv.app/emote/e1".to_owned(),
            files: vec![WireEmoteFileV3 {
                name: "1x.webp".to_owned(),
                static_name: Some("1x_static.webp".to_owned()),
                width: 32,
                height: 32,
                frame_count: 10,
                size: 4096,
                format: "WEBP".to_owned(),
            }],
        },
    };
    let bttv = WireBttvUserResponse::default();
    let ffz = WireFfzRoomResponse::default();
    let eg = WireEgVaultSubscription {
        active: true,
        plan: Some("monthly".to_owned()),
        end_at: None,
        renew: true,
        gifter: None,
    };
    let _ = (
        WireUserLookupV3 {
            id: "1".to_owned(),
            platform: "TWITCH".to_owned(),
            username: "u".to_owned(),
            emote_set_id: None,
        },
        WirePresenceReqV3 {
            kind: 1,
            passive: true,
            session_id: None,
            platform: "TWITCH".to_owned(),
            channel_id: "1".to_owned(),
        },
    );
    assert_eq!(
        serde_json::from_str::<WireEmoteSetV3>(&serde_json::to_string(&eset).unwrap()).unwrap(),
        eset
    );
    assert_eq!(
        serde_json::from_str::<WireEmoteDataV3>(&serde_json::to_string(&edata).unwrap()).unwrap(),
        edata
    );
    assert_eq!(
        serde_json::from_str::<WireBttvUserResponse>(&serde_json::to_string(&bttv).unwrap())
            .unwrap(),
        bttv
    );
    assert_eq!(
        serde_json::from_str::<WireFfzRoomResponse>(&serde_json::to_string(&ffz).unwrap()).unwrap(),
        ffz
    );
    assert_eq!(
        serde_json::from_str::<WireEgVaultSubscription>(&serde_json::to_string(&eg).unwrap())
            .unwrap(),
        eg
    );

    let ws_disp = WireEventApiDispatch {
        event_type: "emote_set.update".to_owned(),
        body: WireChangeMap {
            id: "set1".to_owned(),
            kind: 1,
            contextual: false,
            added: vec![],
            updated: vec![],
            removed: vec![],
            pushed: vec![WireChangeField {
                key: "emotes".to_owned(),
                index: Some(0),
                nested: false,
                ty: "object".to_owned(),
                old_value: None,
                value: json!({"id": "e1"}),
            }],
            pulled: vec![],
        },
    };
    let _ = (
        EventApiFrame {
            op: 1,
            d: json!({}),
        },
        WireEventApiHello {
            session_id: "s".to_owned(),
            heartbeat_interval: 45_000,
            subscription_limit: Some(100),
        },
        WireEventApiAck {
            command: "SUBSCRIBE".to_owned(),
            data: json!({}),
        },
        WireEventApiError {
            code: 4000,
            message: "err".to_owned(),
        },
        WireEventApiSubscribe {
            sub_type: "emote_set.*".to_owned(),
            condition: json!({"object_id": "s"}),
        },
    );
    assert_eq!(
        serde_json::from_str::<WireEventApiDispatch>(&serde_json::to_string(&ws_disp).unwrap())
            .unwrap(),
        ws_disp
    );
}

#[test]
fn apply_serialized_settings_rejects_overflow_nonfinite_and_bad_app_version() {
    let mut cfg = SevenTvConfigV1 {
        app_version: Some("3.1.0".to_owned()),
        chat_font_size_px: 13,
        paints_drop_shadows: 1,
        emote_margin_rem: -0.5,
        emote_scale: 1.0,
        chat_line_limit: 150,
        ac_colon: 1,
        ..SevenTvConfigV1::default()
    };

    let payload = SerializedSettings {
        settings: vec![
            SerializedSettingEntry {
                key: "chat.font_size".to_owned(),
                ty: "number".to_owned(),
                value: json!(300),
                timestamp: 1,
                constructor_name: None,
            },
            SerializedSettingEntry {
                key: "vanity.paints_drop_shadows".to_owned(),
                ty: "number".to_owned(),
                value: json!(256),
                timestamp: 1,
                constructor_name: None,
            },
            SerializedSettingEntry {
                key: "chat_input.autocomplete.colon".to_owned(),
                ty: "number".to_owned(),
                value: json!(300),
                timestamp: 1,
                constructor_name: None,
            },
            SerializedSettingEntry {
                key: "chat.emote_margin".to_owned(),
                ty: "number".to_owned(),
                value: json!(1e300),
                timestamp: 1,
                constructor_name: None,
            },
            SerializedSettingEntry {
                key: "chat.emote_scale".to_owned(),
                ty: "number".to_owned(),
                value: json!(1e300),
                timestamp: 1,
                constructor_name: None,
            },
            SerializedSettingEntry {
                key: "chat.line_limit".to_owned(),
                ty: "number".to_owned(),
                value: json!(u64::MAX),
                timestamp: 1,
                constructor_name: None,
            },
            SerializedSettingEntry {
                key: "app.version".to_owned(),
                ty: "string".to_owned(),
                value: json!(42),
                timestamp: 1,
                constructor_name: None,
            },
        ],
    };

    cfg.apply_serialized_settings(&payload);
    assert_eq!(cfg.chat_font_size_px, 13);
    assert_eq!(cfg.paints_drop_shadows, 1);
    assert_eq!(cfg.ac_colon, 1);
    assert!((cfg.emote_margin_rem - (-0.5)).abs() < f32::EPSILON);
    assert!((cfg.emote_scale - 1.0).abs() < f32::EPSILON);
    assert_eq!(cfg.chat_line_limit, 150);
    assert_eq!(cfg.app_version.as_deref(), Some("3.1.0"));
}
