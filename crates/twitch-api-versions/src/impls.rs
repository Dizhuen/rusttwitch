use crate::latest::auth::{DeviceCodeResponse, OAuthTokenResponse, StoredSessionV1};
use crate::latest::seventv_config::{
    CLIENT_ONLY_BYPASS_CHAR_KEY, HighlightDef, SerializedSettingEntry, SerializedSettings,
    SevenTvConfigV1, UPSTREAM_NS_KEYS_V1,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub const REFRESH_TOKEN_IDLE_EXPIRY_SECS: u64 = 2_592_000; // 30 days

pub(crate) fn default_bypass_char() -> String {
    "cgj_034f".to_owned()
}

impl Default for StoredSessionV1 {
    fn default() -> Self {
        Self {
            schema_version: 1,
            client_id: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            expires_at_unix: 0,
            refresh_token_issued_at_unix: 0,
            scopes: Vec::new(),
            user_id: String::new(),
            login: String::new(),
        }
    }
}

impl StoredSessionV1 {
    pub fn is_access_token_expiring_within(&self, now_unix: u64, margin_secs: u64) -> bool {
        now_unix.saturating_add(margin_secs) >= self.expires_at_unix
    }

    pub fn is_refresh_token_expired(&self, now_unix: u64) -> bool {
        self.refresh_token.is_empty()
            || now_unix.saturating_sub(self.refresh_token_issued_at_unix)
                >= REFRESH_TOKEN_IDLE_EXPIRY_SECS
    }

    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }
}

impl fmt::Debug for StoredSessionV1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredSessionV1")
            .field("schema_version", &self.schema_version)
            .field("client_id", &self.client_id)
            .field("access_token", &"[REDACTED]")
            .field("refresh_token", &"[REDACTED]")
            .field("expires_at_unix", &self.expires_at_unix)
            .field(
                "refresh_token_issued_at_unix",
                &self.refresh_token_issued_at_unix,
            )
            .field("scopes", &self.scopes)
            .field("user_id", &self.user_id)
            .field("login", &self.login)
            .finish()
    }
}

impl fmt::Debug for DeviceCodeResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCodeResponse")
            .field("device_code", &"[REDACTED]")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish()
    }
}

impl fmt::Debug for OAuthTokenResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthTokenResponse")
            .field("access_token", &"[REDACTED]")
            .field("refresh_token", &"[REDACTED]")
            .field("expires_in", &self.expires_in)
            .field("scope", &self.scope)
            .field("token_type", &self.token_type)
            .finish()
    }
}

impl Default for SevenTvConfigV1 {
    fn default() -> Self {
        Self {
            schema_version: 1,
            app_version: None,
            auth_token: String::new(),
            emote_favorites: BTreeSet::new(),
            emote_usage: BTreeMap::new(),
            collapsed_sets: BTreeSet::new(),
            transparent_bg: true,
            april_fools_2025: true,
            april_fools_2025_dismissed: false,
            april_fools_2026: true,
            april_fools_2026_dismissed: false,
            alt_chat_bg: false,
            alt_chat_bg_color: "#808080".to_owned(),
            blur_unlisted_emotes: false,
            emote_margin_rem: -0.5,
            emote_scale: 1.0,
            emote_menu_default_tab: "7TV".to_owned(),
            emote_menu_most_used: true,
            nametag_paints: true,
            seventv_badges: true,
            paints_drop_shadows: 1,
            autoclaim_points: false,
            animated_avatars: true,
            chat_vods: true,
            song_cmd_audd_key: String::new(),
            emote_menu_search: false,
            emote_menu_btn_pos: "regular".to_owned(),
            mod_logs_enabled: true,
            mod_logs_ack_risks: false,
            skip_content_warning: false,
            video_stats_osd: false,
            player_onclick_action: 0,
            sidebar_previews: false,
            sidebar_hover_expand: false,
            ac_colon: 1,
            ac_colon_emoji: false,
            ac_colon_mode: 1,
            ac_carousel: true,
            ac_carousel_arrows: true,
            ac_carousel_mode: 0,
            ac_chatters: true,
            spam_bypass_dup: false,
            spam_rapid_fire: true,
            nuke_enabled: false,
            nuke_action: "timeout".to_owned(),
            nuke_before: "30s".to_owned(),
            nuke_after: "120s".to_owned(),
            nuke_reason: "Nuked!".to_owned(),
            nuke_duration: "30s".to_owned(),
            show_emote_modifiers: false,
            mod_slider: true,
            mod_messages: false,
            ignore_clear_chat: true,
            slash_me_style: 2,
            msg_batch_ms: 250,
            smooth_scroll_ms: 0,
            chat_line_limit: 150,
            compact_tooltips: false,
            chat_padding: 1,
            chat_font_size_px: 13,
            colored_mentions: 1,
            deleted_msg_style: 1,
            ts_with_seconds: false,
            ts_format: "infer".to_owned(),
            user_card_enabled: true,
            copy_icon_toggle: true,
            hl_mention: true,
            hl_mention_sound: false,
            hl_title_flash: true,
            hl_low_trust_mon: true,
            hl_low_trust_res: true,
            hl_returning: false,
            hl_raider: true,
            hl_first_time: true,
            hl_self: false,
            highlights_custom: BTreeMap::new(),
            hl_sound_volume: 75,
            hl_display_style: 0,
            hl_opacity_pct: 10,
            hide_bits_balance: false,
            hide_shared_chat: false,
            hide_leaderboard: false,
            hide_chat_input: false,
            hide_send_btn: false,
            hide_chatbox_footer: false,
            hide_chat_header: false,
            hide_community_hl: false,
            hide_challenges: false,
            hide_pinned_hype: false,
            hide_vod_ts: false,
            hide_bits_btn: false,
            hide_hype_btn: false,
            hide_sub_btn: false,
            hide_prime_offers: false,
            hide_unfollow_btn: false,
            hide_combos_btn: false,
            hide_notify_btn: false,
            hide_points_btn: false,
            hide_recommended: false,
            hide_live_channels: false,
            hide_also_watch: false,
            hide_stream_topbar: false,
            hide_player_ctrl: bool::default(),
            hide_extensions: false,
            hide_celebrations: false,
            hide_whispers_mode: 0,
            hide_stories: false,
            spam_bypass_char: default_bypass_char(),
            extra: BTreeMap::new(),
        }
    }
}

impl fmt::Debug for SevenTvConfigV1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let auth_disp = if self.auth_token.is_empty() {
            ""
        } else {
            "[REDACTED]"
        };
        let song_disp = if self.song_cmd_audd_key.is_empty() {
            ""
        } else {
            "[REDACTED]"
        };
        f.debug_struct("SevenTvConfigV1")
            .field("schema_version", &self.schema_version)
            .field("app_version", &self.app_version)
            .field("auth_token", &auth_disp)
            .field("song_cmd_audd_key", &song_disp)
            .field("emote_favorites_len", &self.emote_favorites.len())
            .field("highlights_custom_len", &self.highlights_custom.len())
            .field("spam_bypass_char", &self.spam_bypass_char)
            .field("extra_keys", &self.extra.len())
            .finish()
    }
}

fn is_exported_key(key: &str) -> bool {
    key != "app.version"
        && key != "commands.song.oauth"
        && key != CLIENT_ONLY_BYPASS_CHAR_KEY
        && !UPSTREAM_NS_KEYS_V1.contains(&key)
}

fn entry(
    key: &str,
    ty: &str,
    value: Value,
    timestamp: u64,
    constructor_name: Option<&str>,
) -> SerializedSettingEntry {
    SerializedSettingEntry {
        key: key.to_owned(),
        ty: ty.to_owned(),
        value,
        timestamp,
        constructor_name: constructor_name.map(str::to_owned),
    }
}

impl SevenTvConfigV1 {
    /// Exports this config into the `SerializedSettings` backup format compatible with 7TV.
    ///
    /// Excludes `app.version`, the 5 upstream `serialize: false` keys, `commands.song.oauth`
    /// (security hardening — stored in `WebOsSealedFiles`), and the client-only
    /// `rusttwitch.spam.bypass_char` key. Preserves unknown keys from `extra`.
    pub fn to_serialized_settings(&self, timestamp: u64) -> SerializedSettings {
        let mut settings = Vec::with_capacity(100 + self.extra.len());
        let mut push = |key: &str, ty: &str, value: Value, ctor: Option<&str>| {
            if is_exported_key(key) {
                settings.push(entry(key, ty, value, timestamp, ctor));
            }
        };

        let favs: Vec<String> = self.emote_favorites.iter().cloned().collect();
        push(
            "ui.emote_menu.favorites",
            "object",
            json!(favs),
            Some("Set"),
        );
        push(
            "ui.transparent_backgrounds",
            "boolean",
            json!(self.transparent_bg),
            None,
        );
        push(
            "chat.font-april-fools",
            "boolean",
            json!(self.april_fools_2025),
            None,
        );
        push(
            "chat.font-april-fools-2026",
            "boolean",
            json!(self.april_fools_2026),
            None,
        );
        push(
            "chat.alternating_background",
            "boolean",
            json!(self.alt_chat_bg),
            None,
        );
        push(
            "chat.alternating_background_color",
            "string",
            json!(self.alt_chat_bg_color),
            None,
        );
        push(
            "general.blur_unlisted_emotes",
            "boolean",
            json!(self.blur_unlisted_emotes),
            None,
        );
        push(
            "chat.emote_margin",
            "number",
            json!(self.emote_margin_rem),
            None,
        );
        push("chat.emote_scale", "number", json!(self.emote_scale), None);
        push(
            "ui.emote_menu.default_tab",
            "string",
            json!(self.emote_menu_default_tab),
            None,
        );
        push(
            "ui.emote_menu.most_used",
            "boolean",
            json!(self.emote_menu_most_used),
            None,
        );
        push(
            "vanity.nametag_paints",
            "boolean",
            json!(self.nametag_paints),
            None,
        );
        push(
            "vanity.7tv_Badges",
            "boolean",
            json!(self.seventv_badges),
            None,
        );
        push(
            "vanity.paints_drop_shadows",
            "number",
            json!(self.paints_drop_shadows),
            None,
        );

        push(
            "general.autoclaim.channel_points",
            "boolean",
            json!(self.autoclaim_points),
            None,
        );
        push(
            "avatars.animation",
            "boolean",
            json!(self.animated_avatars),
            None,
        );
        push("chat.vods", "boolean", json!(self.chat_vods), None);
        push(
            "ui.emote_menu_search",
            "boolean",
            json!(self.emote_menu_search),
            None,
        );
        push(
            "ui.emote_menu.button_placement",
            "string",
            json!(self.emote_menu_btn_pos),
            None,
        );
        push(
            "chat.mod_logs.enabled",
            "boolean",
            json!(self.mod_logs_enabled),
            None,
        );
        push(
            "chat.mod_logs.ack_risks",
            "boolean",
            json!(self.mod_logs_ack_risks),
            None,
        );
        push(
            "player.skip_content_restriction",
            "boolean",
            json!(self.skip_content_warning),
            None,
        );
        push(
            "player.video_stats",
            "boolean",
            json!(self.video_stats_osd),
            None,
        );
        push(
            "player.action_onclick",
            "number",
            json!(self.player_onclick_action),
            None,
        );
        push(
            "ui.sidebar_previews",
            "boolean",
            json!(self.sidebar_previews),
            None,
        );
        push(
            "ui.sidebar_hover_expand",
            "boolean",
            json!(self.sidebar_hover_expand),
            None,
        );

        push(
            "chat_input.autocomplete.colon",
            "number",
            json!(self.ac_colon),
            None,
        );
        push(
            "chat_input.autocomplete.colon.emoji",
            "boolean",
            json!(self.ac_colon_emoji),
            None,
        );
        push(
            "chat_input.autocomplete.colon.mode",
            "number",
            json!(self.ac_colon_mode),
            None,
        );
        push(
            "chat_input.autocomplete.carousel",
            "boolean",
            json!(self.ac_carousel),
            None,
        );
        push(
            "chat_input.autocomplete.carousel_arrow_keys",
            "boolean",
            json!(self.ac_carousel_arrows),
            None,
        );
        push(
            "chat_input.autocomplete.carousel.mode",
            "number",
            json!(self.ac_carousel_mode),
            None,
        );
        push(
            "chat_input.autocomplete.chatters",
            "boolean",
            json!(self.ac_chatters),
            None,
        );
        push(
            "chat_input.spam.bypass_duplicate",
            "boolean",
            json!(self.spam_bypass_dup),
            None,
        );
        push(
            "chat_input.spam.rapid_fire_send",
            "boolean",
            json!(self.spam_rapid_fire),
            None,
        );

        push(
            "cmd.nuke.enabled",
            "boolean",
            json!(self.nuke_enabled),
            None,
        );
        push("cmd.nuke.action", "string", json!(self.nuke_action), None);
        push("cmd.nuke.before", "string", json!(self.nuke_before), None);
        push("cmd.nuke.after", "string", json!(self.nuke_after), None);
        push("cmd.nuke.reason", "string", json!(self.nuke_reason), None);
        push(
            "cmd.nuke.action.duration",
            "string",
            json!(self.nuke_duration),
            None,
        );

        push(
            "chat.show_emote_modifiers",
            "boolean",
            json!(self.show_emote_modifiers),
            None,
        );
        push("chat.mod_slider", "boolean", json!(self.mod_slider), None);
        push(
            "chat.mod_messages",
            "boolean",
            json!(self.mod_messages),
            None,
        );
        push(
            "chat.ignore_clear_chat",
            "boolean",
            json!(self.ignore_clear_chat),
            None,
        );
        push(
            "chat.slash_me_style",
            "number",
            json!(self.slash_me_style),
            None,
        );
        push(
            "chat.message_batch_duration",
            "number",
            json!(self.msg_batch_ms),
            None,
        );
        push(
            "chat.smooth_scroll_duration",
            "number",
            json!(self.smooth_scroll_ms),
            None,
        );
        push(
            "chat.line_limit",
            "number",
            json!(self.chat_line_limit),
            None,
        );
        push(
            "ui.compact_tooltips",
            "boolean",
            json!(self.compact_tooltips),
            None,
        );
        push("chat.padding", "number", json!(self.chat_padding), None);
        push(
            "chat.font_size",
            "number",
            json!(self.chat_font_size_px),
            None,
        );
        push(
            "chat.colored_mentions",
            "number",
            json!(self.colored_mentions),
            None,
        );
        push(
            "chat.deleted_messages",
            "number",
            json!(self.deleted_msg_style),
            None,
        );
        push(
            "chat.timestamp_with_seconds",
            "boolean",
            json!(self.ts_with_seconds),
            None,
        );
        push(
            "chat.timestamp_format",
            "string",
            json!(self.ts_format),
            None,
        );
        push(
            "chat.user_card",
            "boolean",
            json!(self.user_card_enabled),
            None,
        );
        push(
            "chat.copy_icon_toggle",
            "boolean",
            json!(self.copy_icon_toggle),
            None,
        );
        push(
            "highlights.basic.mention",
            "boolean",
            json!(self.hl_mention),
            None,
        );
        push(
            "highlights.basic.mention_sound",
            "boolean",
            json!(self.hl_mention_sound),
            None,
        );
        push(
            "highlights.basic.mention_title_flash",
            "boolean",
            json!(self.hl_title_flash),
            None,
        );
        push(
            "highlights.basic.monitored_low_trust_user",
            "boolean",
            json!(self.hl_low_trust_mon),
            None,
        );
        push(
            "highlights.basic.restricted_low_trust_user",
            "boolean",
            json!(self.hl_low_trust_res),
            None,
        );
        push(
            "highlights.basic.returning_chatter",
            "boolean",
            json!(self.hl_returning),
            None,
        );
        push(
            "highlights.basic.raider",
            "boolean",
            json!(self.hl_raider),
            None,
        );
        push(
            "highlights.basic.first_time_chatter",
            "boolean",
            json!(self.hl_first_time),
            None,
        );
        push(
            "highlights.basic.self",
            "boolean",
            json!(self.hl_self),
            None,
        );
        let hl_entries: Vec<(String, &HighlightDef)> = self
            .highlights_custom
            .iter()
            .map(|(k, v)| (k.clone(), v))
            .collect();
        push(
            "highlights.custom",
            "object",
            json!(hl_entries),
            Some("Map"),
        );
        push(
            "highlights.sound_volume",
            "number",
            json!(self.hl_sound_volume),
            None,
        );
        push(
            "highlights.display_style",
            "number",
            json!(self.hl_display_style),
            None,
        );
        push(
            "highlights.opacity",
            "number",
            json!(self.hl_opacity_pct),
            None,
        );
        push(
            "chat.hide_bits_balance",
            "boolean",
            json!(self.hide_bits_balance),
            None,
        );
        push(
            "chat.hide_shared_chat",
            "boolean",
            json!(self.hide_shared_chat),
            None,
        );

        push(
            "layout.hide_channel_leaderboard",
            "boolean",
            json!(self.hide_leaderboard),
            None,
        );
        push(
            "layout.hide_chat_input_box",
            "boolean",
            json!(self.hide_chat_input),
            None,
        );
        push(
            "layout.hide_chat_input_send_button",
            "boolean",
            json!(self.hide_send_btn),
            None,
        );
        push(
            "layout.hide_buttons_below_chatbox",
            "boolean",
            json!(self.hide_chatbox_footer),
            None,
        );
        push(
            "layout.hide_stream_chat_bar",
            "boolean",
            json!(self.hide_chat_header),
            None,
        );
        push(
            "layout.hide_community_highlights",
            "boolean",
            json!(self.hide_community_hl),
            None,
        );
        push(
            "layout.hide_community_challenge_contributions",
            "boolean",
            json!(self.hide_challenges),
            None,
        );
        push(
            "layout.hide_pinned_hype_chats",
            "boolean",
            json!(self.hide_pinned_hype),
            None,
        );
        push(
            "chat.hide_timestamps_vods",
            "boolean",
            json!(self.hide_vod_ts),
            None,
        );
        push(
            "layout.hide_bits_buttons",
            "boolean",
            json!(self.hide_bits_btn),
            None,
        );
        push(
            "layout.hide_hype_chat_button",
            "boolean",
            json!(self.hide_hype_btn),
            None,
        );
        push(
            "layout.hide_subscribe_button",
            "boolean",
            json!(self.hide_sub_btn),
            None,
        );
        push(
            "layout.hide_prime_offers",
            "boolean",
            json!(self.hide_prime_offers),
            None,
        );
        push(
            "layout.hide_unfollow_button",
            "boolean",
            json!(self.hide_unfollow_btn),
            None,
        );
        push(
            "layout.hide_combos_button",
            "boolean",
            json!(self.hide_combos_btn),
            None,
        );
        push(
            "layout.hide_live_notification_button",
            "boolean",
            json!(self.hide_notify_btn),
            None,
        );
        push(
            "layout.hide_channel_point_balance_button",
            "boolean",
            json!(self.hide_points_btn),
            None,
        );
        push(
            "layout.hide_recommended_channels",
            "boolean",
            json!(self.hide_recommended),
            None,
        );
        push(
            "layout.hide_live_channels",
            "boolean",
            json!(self.hide_live_channels),
            None,
        );
        push(
            "layout.hide_viewers_also_watch",
            "boolean",
            json!(self.hide_also_watch),
            None,
        );
        push(
            "layout.hide_top_bar_of_stream",
            "boolean",
            json!(self.hide_stream_topbar),
            None,
        );
        push(
            "layout.hide_player_controls",
            "boolean",
            json!(self.hide_player_ctrl),
            None,
        );
        push(
            "player.hide_player_extensions",
            "boolean",
            json!(self.hide_extensions),
            None,
        );
        push(
            "player.hide_onscreen_celebrations",
            "boolean",
            json!(self.hide_celebrations),
            None,
        );
        push(
            "layout.hide_whispers",
            "number",
            json!(self.hide_whispers_mode),
            None,
        );
        push(
            "layout.hide_stories",
            "boolean",
            json!(self.hide_stories),
            None,
        );

        for (k, v) in &self.extra {
            if is_exported_key(k) {
                let ty = match v {
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    _ => "unknown",
                };
                settings.push(entry(k, ty, v.clone(), timestamp, None));
            }
        }

        SerializedSettings { settings }
    }

    /// Applies a validated `SerializedSettings` payload onto `self`, preserving unknown keys in
    /// `extra` and never accepting plaintext secrets into serialized config exports.
    pub fn apply_serialized_settings(&mut self, payload: &SerializedSettings) {
        for item in &payload.settings {
            let v = &item.value;
            match item.key.as_str() {
                "app.version" => {
                    if let Some(s) = v.as_str() {
                        self.app_version = Some(s.to_owned());
                    }
                }
                // Hardened / non-serializable keys are ignored on import into SevenTvConfigV1 JSON.
                "app.7tv.token"
                | "commands.song.oauth"
                | "ui.emote_menu.usage"
                | "ui.emote_menu.collapsed_sets"
                | "chat.font-april-fools-dismissed"
                | "chat.font-april-fools-2026-dismissed"
                | CLIENT_ONLY_BYPASS_CHAR_KEY => {}
                "ui.emote_menu.favorites" => {
                    if let Some(arr) = v.as_array() {
                        self.emote_favorites = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect();
                    }
                }
                "ui.transparent_backgrounds" => {
                    if let Some(b) = v.as_bool() {
                        self.transparent_bg = b;
                    }
                }
                "chat.font-april-fools" => {
                    if let Some(b) = v.as_bool() {
                        self.april_fools_2025 = b;
                    }
                }
                "chat.font-april-fools-2026" => {
                    if let Some(b) = v.as_bool() {
                        self.april_fools_2026 = b;
                    }
                }
                "chat.alternating_background" => {
                    if let Some(b) = v.as_bool() {
                        self.alt_chat_bg = b;
                    }
                }
                "chat.alternating_background_color" => {
                    if let Some(s) = v.as_str() {
                        self.alt_chat_bg_color = s.to_owned();
                    }
                }
                "general.blur_unlisted_emotes" => {
                    if let Some(b) = v.as_bool() {
                        self.blur_unlisted_emotes = b;
                    }
                }
                "chat.emote_margin" => {
                    if let Some(n) = v.as_f64() {
                        let f = n as f32;
                        if f.is_finite() {
                            self.emote_margin_rem = f;
                        }
                    }
                }
                "chat.emote_scale" => {
                    if let Some(n) = v.as_f64() {
                        let f = n as f32;
                        if f.is_finite() {
                            self.emote_scale = f;
                        }
                    }
                }
                "ui.emote_menu.default_tab" => {
                    if let Some(s) = v.as_str() {
                        self.emote_menu_default_tab = s.to_owned();
                    }
                }
                "ui.emote_menu.most_used" => {
                    if let Some(b) = v.as_bool() {
                        self.emote_menu_most_used = b;
                    }
                }
                "vanity.nametag_paints" => {
                    if let Some(b) = v.as_bool() {
                        self.nametag_paints = b;
                    }
                }
                "vanity.7tv_Badges" => {
                    if let Some(b) = v.as_bool() {
                        self.seventv_badges = b;
                    }
                }
                "vanity.paints_drop_shadows" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.paints_drop_shadows = val;
                    }
                }
                "general.autoclaim.channel_points" => {
                    if let Some(b) = v.as_bool() {
                        self.autoclaim_points = b;
                    }
                }
                "avatars.animation" => {
                    if let Some(b) = v.as_bool() {
                        self.animated_avatars = b;
                    }
                }
                "chat.vods" => {
                    if let Some(b) = v.as_bool() {
                        self.chat_vods = b;
                    }
                }
                "ui.emote_menu_search" => {
                    if let Some(b) = v.as_bool() {
                        self.emote_menu_search = b;
                    }
                }
                "ui.emote_menu.button_placement" => {
                    if let Some(s) = v.as_str() {
                        self.emote_menu_btn_pos = s.to_owned();
                    }
                }
                "chat.mod_logs.enabled" => {
                    if let Some(b) = v.as_bool() {
                        self.mod_logs_enabled = b;
                    }
                }
                "chat.mod_logs.ack_risks" => {
                    if let Some(b) = v.as_bool() {
                        self.mod_logs_ack_risks = b;
                    }
                }
                "player.skip_content_restriction" => {
                    if let Some(b) = v.as_bool() {
                        self.skip_content_warning = b;
                    }
                }
                "player.video_stats" => {
                    if let Some(b) = v.as_bool() {
                        self.video_stats_osd = b;
                    }
                }
                "player.action_onclick" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.player_onclick_action = val;
                    }
                }
                "ui.sidebar_previews" => {
                    if let Some(b) = v.as_bool() {
                        self.sidebar_previews = b;
                    }
                }
                "ui.sidebar_hover_expand" => {
                    if let Some(b) = v.as_bool() {
                        self.sidebar_hover_expand = b;
                    }
                }
                "chat_input.autocomplete.colon" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.ac_colon = val;
                    } else if let Some(b) = v.as_bool() {
                        self.ac_colon = u8::from(b);
                    }
                }
                "chat_input.autocomplete.colon.emoji" => {
                    if let Some(b) = v.as_bool() {
                        self.ac_colon_emoji = b;
                    }
                }
                "chat_input.autocomplete.colon.mode" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.ac_colon_mode = val;
                    }
                }
                "chat_input.autocomplete.carousel" => {
                    if let Some(b) = v.as_bool() {
                        self.ac_carousel = b;
                    }
                }
                "chat_input.autocomplete.carousel_arrow_keys" => {
                    if let Some(b) = v.as_bool() {
                        self.ac_carousel_arrows = b;
                    }
                }
                "chat_input.autocomplete.carousel.mode" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.ac_carousel_mode = val;
                    }
                }
                "chat_input.autocomplete.chatters" => {
                    if let Some(b) = v.as_bool() {
                        self.ac_chatters = b;
                    }
                }
                "chat_input.spam.bypass_duplicate" => {
                    if let Some(b) = v.as_bool() {
                        self.spam_bypass_dup = b;
                    }
                }
                "chat_input.spam.rapid_fire_send" => {
                    if let Some(b) = v.as_bool() {
                        self.spam_rapid_fire = b;
                    }
                }
                "cmd.nuke.enabled" => {
                    if let Some(b) = v.as_bool() {
                        self.nuke_enabled = b;
                    }
                }
                "cmd.nuke.action" => {
                    if let Some(s) = v.as_str() {
                        self.nuke_action = s.to_owned();
                    }
                }
                "cmd.nuke.before" => {
                    if let Some(s) = v.as_str() {
                        self.nuke_before = s.to_owned();
                    }
                }
                "cmd.nuke.after" => {
                    if let Some(s) = v.as_str() {
                        self.nuke_after = s.to_owned();
                    }
                }
                "cmd.nuke.reason" => {
                    if let Some(s) = v.as_str() {
                        self.nuke_reason = s.to_owned();
                    }
                }
                "cmd.nuke.action.duration" => {
                    if let Some(s) = v.as_str() {
                        self.nuke_duration = s.to_owned();
                    }
                }
                "chat.show_emote_modifiers" => {
                    if let Some(b) = v.as_bool() {
                        self.show_emote_modifiers = b;
                    }
                }
                "chat.mod_slider" => {
                    if let Some(b) = v.as_bool() {
                        self.mod_slider = b;
                    }
                }
                "chat.mod_messages" => {
                    if let Some(b) = v.as_bool() {
                        self.mod_messages = b;
                    }
                }
                "chat.ignore_clear_chat" => {
                    if let Some(b) = v.as_bool() {
                        self.ignore_clear_chat = b;
                    }
                }
                "chat.slash_me_style" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.slash_me_style = val;
                    }
                }
                "chat.message_batch_duration" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u32::try_from(n)
                    {
                        self.msg_batch_ms = val;
                    }
                }
                "chat.smooth_scroll_duration" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u32::try_from(n)
                    {
                        self.smooth_scroll_ms = val;
                    }
                }
                "chat.line_limit" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u32::try_from(n)
                    {
                        self.chat_line_limit = val;
                    }
                }
                "ui.compact_tooltips" => {
                    if let Some(b) = v.as_bool() {
                        self.compact_tooltips = b;
                    }
                }
                "chat.padding" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.chat_padding = val;
                    }
                }
                "chat.font_size" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.chat_font_size_px = val;
                    }
                }
                "chat.colored_mentions" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.colored_mentions = val;
                    }
                }
                "chat.deleted_messages" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.deleted_msg_style = val;
                    }
                }
                "chat.timestamp_with_seconds" => {
                    if let Some(b) = v.as_bool() {
                        self.ts_with_seconds = b;
                    }
                }
                "chat.timestamp_format" => {
                    if let Some(s) = v.as_str() {
                        self.ts_format = s.to_owned();
                    }
                }
                "chat.user_card" => {
                    if let Some(b) = v.as_bool() {
                        self.user_card_enabled = b;
                    }
                }
                "chat.copy_icon_toggle" => {
                    if let Some(b) = v.as_bool() {
                        self.copy_icon_toggle = b;
                    }
                }
                "highlights.basic.mention" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_mention = b;
                    }
                }
                "highlights.basic.mention_sound" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_mention_sound = b;
                    }
                }
                "highlights.basic.mention_title_flash" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_title_flash = b;
                    }
                }
                "highlights.basic.monitored_low_trust_user" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_low_trust_mon = b;
                    }
                }
                "highlights.basic.restricted_low_trust_user" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_low_trust_res = b;
                    }
                }
                "highlights.basic.returning_chatter" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_returning = b;
                    }
                }
                "highlights.basic.raider" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_raider = b;
                    }
                }
                "highlights.basic.first_time_chatter" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_first_time = b;
                    }
                }
                "highlights.basic.self" => {
                    if let Some(b) = v.as_bool() {
                        self.hl_self = b;
                    }
                }
                "highlights.custom" => {
                    if let Some(arr) = v.as_array() {
                        let mut map = BTreeMap::new();
                        for pair in arr {
                            if let Some(pair_arr) = pair.as_array()
                                && pair_arr.len() == 2
                                && let Some(k) = pair_arr[0].as_str()
                                && let Ok(def) =
                                    serde_json::from_value::<HighlightDef>(pair_arr[1].clone())
                            {
                                map.insert(k.to_owned(), def);
                            }
                        }
                        self.highlights_custom = map;
                    }
                }
                "highlights.sound_volume" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.hl_sound_volume = val;
                    }
                }
                "highlights.display_style" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.hl_display_style = val;
                    }
                }
                "highlights.opacity" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.hl_opacity_pct = val;
                    }
                }
                "chat.hide_bits_balance" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_bits_balance = b;
                    }
                }
                "chat.hide_shared_chat" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_shared_chat = b;
                    }
                }
                "layout.hide_channel_leaderboard" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_leaderboard = b;
                    }
                }
                "layout.hide_chat_input_box" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_chat_input = b;
                    }
                }
                "layout.hide_chat_input_send_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_send_btn = b;
                    }
                }
                "layout.hide_buttons_below_chatbox" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_chatbox_footer = b;
                    }
                }
                "layout.hide_stream_chat_bar" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_chat_header = b;
                    }
                }
                "layout.hide_community_highlights" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_community_hl = b;
                    }
                }
                "layout.hide_community_challenge_contributions" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_challenges = b;
                    }
                }
                "layout.hide_pinned_hype_chats" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_pinned_hype = b;
                    }
                }
                "chat.hide_timestamps_vods" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_vod_ts = b;
                    }
                }
                "layout.hide_bits_buttons" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_bits_btn = b;
                    }
                }
                "layout.hide_hype_chat_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_hype_btn = b;
                    }
                }
                "layout.hide_subscribe_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_sub_btn = b;
                    }
                }
                "layout.hide_prime_offers" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_prime_offers = b;
                    }
                }
                "layout.hide_unfollow_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_unfollow_btn = b;
                    }
                }
                "layout.hide_combos_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_combos_btn = b;
                    }
                }
                "layout.hide_live_notification_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_notify_btn = b;
                    }
                }
                "layout.hide_channel_point_balance_button" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_points_btn = b;
                    }
                }
                "layout.hide_recommended_channels" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_recommended = b;
                    }
                }
                "layout.hide_live_channels" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_live_channels = b;
                    }
                }
                "layout.hide_viewers_also_watch" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_also_watch = b;
                    }
                }
                "layout.hide_top_bar_of_stream" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_stream_topbar = b;
                    }
                }
                "layout.hide_player_controls" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_player_ctrl = b;
                    }
                }
                "player.hide_player_extensions" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_extensions = b;
                    }
                }
                "player.hide_onscreen_celebrations" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_celebrations = b;
                    }
                }
                "layout.hide_whispers" => {
                    if let Some(n) = v.as_u64()
                        && let Ok(val) = u8::try_from(n)
                    {
                        self.hide_whispers_mode = val;
                    }
                }
                "layout.hide_stories" => {
                    if let Some(b) = v.as_bool() {
                        self.hide_stories = b;
                    }
                }
                unknown => {
                    self.extra.insert(unknown.to_owned(), v.clone());
                }
            }
        }
    }
}
