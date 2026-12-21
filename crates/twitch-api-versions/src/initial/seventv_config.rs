use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightDef {
    pub pattern: String,
    pub color: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub sound: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SerializedSettings {
    pub settings: Vec<SerializedSettingEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SerializedSettingEntry {
    pub key: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub value: Value,
    pub timestamp: u64,
    #[serde(rename = "constructorName", skip_serializing_if = "Option::is_none")]
    pub constructor_name: Option<String>,
}

/// Complete 106-key `SevenTV/Extension@4b82e4df` configuration schema (RFD 0003 P3-C6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SevenTvConfigV1 {
    pub schema_version: u32,
    pub app_version: Option<String>,
    #[serde(skip_serializing)]
    pub auth_token: String,
    pub emote_favorites: BTreeSet<String>,
    #[serde(skip_serializing)]
    pub emote_usage: BTreeMap<String, u64>,
    #[serde(skip_serializing)]
    pub collapsed_sets: BTreeSet<String>,
    pub transparent_bg: bool,
    pub april_fools_2025: bool,
    #[serde(skip_serializing)]
    pub april_fools_2025_dismissed: bool,
    pub april_fools_2026: bool,
    #[serde(skip_serializing)]
    pub april_fools_2026_dismissed: bool,
    pub alt_chat_bg: bool,
    pub alt_chat_bg_color: String,
    pub blur_unlisted_emotes: bool,
    pub emote_margin_rem: f32,
    pub emote_scale: f32,
    pub emote_menu_default_tab: String,
    pub emote_menu_most_used: bool,
    pub nametag_paints: bool,
    pub seventv_badges: bool,
    pub paints_drop_shadows: u8,
    pub autoclaim_points: bool,
    pub animated_avatars: bool,
    pub chat_vods: bool,
    #[serde(skip_serializing)]
    pub song_cmd_audd_key: String,
    pub emote_menu_search: bool,
    pub emote_menu_btn_pos: String,
    pub mod_logs_enabled: bool,
    pub mod_logs_ack_risks: bool,
    pub skip_content_warning: bool,
    pub video_stats_osd: bool,
    pub player_onclick_action: u8,
    pub sidebar_previews: bool,
    pub sidebar_hover_expand: bool,
    pub ac_colon: u8,
    pub ac_colon_emoji: bool,
    pub ac_colon_mode: u8,
    pub ac_carousel: bool,
    pub ac_carousel_arrows: bool,
    pub ac_carousel_mode: u8,
    pub ac_chatters: bool,
    pub spam_bypass_dup: bool,
    pub spam_rapid_fire: bool,
    pub nuke_enabled: bool,
    pub nuke_action: String,
    pub nuke_before: String,
    pub nuke_after: String,
    pub nuke_reason: String,
    pub nuke_duration: String,
    pub show_emote_modifiers: bool,
    pub mod_slider: bool,
    pub mod_messages: bool,
    pub ignore_clear_chat: bool,
    pub slash_me_style: u8,
    pub msg_batch_ms: u32,
    pub smooth_scroll_ms: u32,
    pub chat_line_limit: u32,
    pub compact_tooltips: bool,
    pub chat_padding: u8,
    pub chat_font_size_px: u8,
    pub colored_mentions: u8,
    pub deleted_msg_style: u8,
    pub ts_with_seconds: bool,
    pub ts_format: String,
    pub user_card_enabled: bool,
    pub copy_icon_toggle: bool,
    pub hl_mention: bool,
    pub hl_mention_sound: bool,
    pub hl_title_flash: bool,
    pub hl_low_trust_mon: bool,
    pub hl_low_trust_res: bool,
    pub hl_returning: bool,
    pub hl_raider: bool,
    pub hl_first_time: bool,
    pub hl_self: bool,
    pub highlights_custom: BTreeMap<String, HighlightDef>,
    pub hl_sound_volume: u8,
    pub hl_display_style: u8,
    pub hl_opacity_pct: u8,
    pub hide_bits_balance: bool,
    pub hide_shared_chat: bool,
    pub hide_leaderboard: bool,
    pub hide_chat_input: bool,
    pub hide_send_btn: bool,
    pub hide_chatbox_footer: bool,
    pub hide_chat_header: bool,
    pub hide_community_hl: bool,
    pub hide_challenges: bool,
    pub hide_pinned_hype: bool,
    pub hide_vod_ts: bool,
    pub hide_bits_btn: bool,
    pub hide_hype_btn: bool,
    pub hide_sub_btn: bool,
    pub hide_prime_offers: bool,
    pub hide_unfollow_btn: bool,
    pub hide_combos_btn: bool,
    pub hide_notify_btn: bool,
    pub hide_points_btn: bool,
    pub hide_recommended: bool,
    pub hide_live_channels: bool,
    pub hide_also_watch: bool,
    pub hide_stream_topbar: bool,
    pub hide_player_ctrl: bool,
    pub hide_extensions: bool,
    pub hide_celebrations: bool,
    pub hide_whispers_mode: u8,
    pub hide_stories: bool,
    #[serde(skip_serializing)]
    pub spam_bypass_char: String,
    #[serde(default)]
    pub extra: BTreeMap<String, Value>,
}
