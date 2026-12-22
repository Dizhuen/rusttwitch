//! Platform-agnostic 60 FPS Twitch TV UI (`1280x720` logical canvas).

pub mod font_atlas;
pub mod icon_atlas;
pub mod software;

use rusttwitch_core::config::{AppConfig, ChatMode};
use rusttwitch_core::i18n::{strings, Language};
use rusttwitch_core::models::{
    format_viewers, CategoryInfo, ChatBadge, ChatMessage, ChatSpan, StreamInfo,
};

use crate::font_atlas::measure_text;
use crate::icon_atlas::IconKind;

pub const LOGICAL_W: f32 = 1280.0;
pub const LOGICAL_H: f32 = 720.0;

pub type Color = [u8; 4];

pub mod theme {
    use super::Color;
    pub const BG_TRANSPARENT: Color = [0, 0, 0, 0];
    pub const BG_CANVAS: Color = [14, 14, 16, 255]; // #0E0E10
    pub const BG_RAIL: Color = [20, 20, 24, 255]; // #141418
    pub const BG_SURFACE: Color = [24, 24, 27, 255]; // #18181B
    pub const BG_CARD: Color = [31, 31, 35, 255]; // #1F1F23
    pub const BG_CARD_FOCUS: Color = [42, 42, 50, 255]; // #2A2A32
    pub const ACCENT: Color = [145, 70, 255, 255]; // #9146FF Twitch Purple
    pub const ACCENT_LIGHT: Color = [191, 148, 255, 255]; // #BF94FF
    pub const ACCENT_DIM: Color = [145, 70, 255, 55];
    pub const LIVE_RED: Color = [235, 4, 0, 255]; // #EB0400
    pub const TEXT_PRIMARY: Color = [239, 239, 241, 255]; // #EFEFF1
    pub const TEXT_SECONDARY: Color = [173, 173, 184, 255]; // #ADADB8
    pub const TEXT_MUTED: Color = [118, 118, 132, 255];
    pub const BORDER_SUBTLE: Color = [54, 54, 62, 255];
    pub const WHITE: Color = [255, 255, 255, 255];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    PlayPause,
    Blue,
    Red,
    Green,
    Yellow,
    Info,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveScreen {
    Home,
    Browse,
    CategoryStreams,
    Search,
    Following,
    Player,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusZone {
    Rail,
    Content,
    PlayerOsd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerFocus {
    OsdBar,
    ChatClose,
    SettingsDrawer,
}

#[derive(Debug, Clone)]
pub enum DrawCmd {
    RoundedRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Color,
        stroke: Color,
        stroke_w: f32,
    },
    GradientRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        top: Color,
        bot: Color,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        color: Color,
    },
    Icon {
        kind: IconKind,
        x: f32,
        y: f32,
        size: f32,
        tint: Color,
    },
    Image {
        key: String,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        tint: Color,
    },
    Text {
        text: String,
        x: f32,
        y: f32,
        size: f32,
        color: Color,
        bold: bool,
        max_w: Option<f32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    RailItem(usize),
    StreamCard(usize),
    CategoryCard(usize),
    SearchKey(usize),
    SearchResult(usize),
    SettingsRow(usize),
    PlayerOsdButton(usize),
    PlayerChatToggle,
    PlayerSettingRow(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct HitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub target: HitTarget,
}

#[derive(Default)]
pub struct DrawList {
    pub bg: Color,
    pub cmds: Vec<DrawCmd>,
    pub hit_targets: Vec<HitRect>,
}

impl DrawList {
    pub fn reset(&mut self, bg: Color) {
        self.bg = bg;
        self.cmds.clear();
        self.hit_targets.clear();
    }

    pub fn push_hit(&mut self, x: f32, y: f32, w: f32, h: f32, target: HitTarget) {
        self.hit_targets.push(HitRect { x, y, w, h, target });
    }

    /// Top-most hit-test for Magic Remote pointer hover and clicks.
    pub fn hit_test(&self, px: f32, py: f32) -> Option<HitTarget> {
        for r in self.hit_targets.iter().rev() {
            if px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h {
                return Some(r.target);
            }
        }
        None
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, fill: Color) {
        self.cmds.push(DrawCmd::RoundedRect {
            x,
            y,
            w,
            h,
            radius,
            fill,
            stroke: [0, 0, 0, 0],
            stroke_w: 0.0,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroked_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Color,
        stroke: Color,
        stroke_w: f32,
    ) {
        self.cmds.push(DrawCmd::RoundedRect {
            x,
            y,
            w,
            h,
            radius,
            fill,
            stroke,
            stroke_w,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn gradient(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, top: Color, bot: Color) {
        self.cmds.push(DrawCmd::GradientRect {
            x,
            y,
            w,
            h,
            radius,
            top,
            bot,
        });
    }

    pub fn icon(&mut self, kind: IconKind, x: f32, y: f32, size: f32, tint: Color) {
        self.cmds.push(DrawCmd::Icon {
            kind,
            x,
            y,
            size,
            tint,
        });
    }

    pub fn image(&mut self, key: impl Into<String>, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        self.cmds.push(DrawCmd::Image {
            key: key.into(),
            x,
            y,
            w,
            h,
            radius,
            tint: theme::WHITE,
        });
    }

    pub fn text(&mut self, text: impl Into<String>, x: f32, y: f32, size: f32, color: Color, bold: bool) {
        self.cmds.push(DrawCmd::Text {
            text: text.into(),
            x,
            y,
            size,
            color,
            bold,
            max_w: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_clipped(
        &mut self,
        text: impl Into<String>,
        x: f32,
        y: f32,
        size: f32,
        color: Color,
        bold: bool,
        max_w: f32,
    ) {
        self.cmds.push(DrawCmd::Text {
            text: text.into(),
            x,
            y,
            size,
            color,
            bold,
            max_w: Some(max_w),
        });
    }
}

/// Frame-rate-independent exponential damping (60 FPS smooth transitions).
pub fn exp_damp(cur: f32, target: f32, speed: f32, dt: f32) -> f32 {
    let t = 1.0 - (-speed * dt.clamp(0.0, 0.1)).exp();
    cur + (target - cur) * t
}

#[derive(Debug, Clone)]
pub struct UiAnimState {
    pub rail_w: f32,
    pub scroll_y: f32,
    pub osd_alpha: f32,
    pub focus_pop: f32,
    pub chat_w: f32,
}

impl Default for UiAnimState {
    fn default() -> Self {
        Self {
            rail_w: 76.0,
            scroll_y: 0.0,
            osd_alpha: 1.0,
            focus_pop: 1.0,
            chat_w: 336.0,
        }
    }
}

impl UiAnimState {
    pub fn step(
        &mut self,
        target_rail_w: f32,
        target_scroll_y: f32,
        target_osd: f32,
        target_chat_w: f32,
        dt: f32,
        enabled: bool,
    ) {
        if !enabled {
            self.rail_w = target_rail_w;
            self.scroll_y = target_scroll_y;
            self.osd_alpha = target_osd;
            self.chat_w = target_chat_w;
            self.focus_pop = 1.0;
            return;
        }
        self.rail_w = exp_damp(self.rail_w, target_rail_w, 16.0, dt);
        self.scroll_y = exp_damp(self.scroll_y, target_scroll_y, 14.0, dt);
        self.osd_alpha = exp_damp(self.osd_alpha, target_osd, 12.0, dt);
        self.chat_w = exp_damp(self.chat_w, target_chat_w, 16.0, dt);
        self.focus_pop = exp_damp(self.focus_pop, 1.0, 18.0, dt);
    }

    pub fn is_settled(
        &self,
        target_rail_w: f32,
        target_scroll_y: f32,
        target_osd: f32,
        target_chat_w: f32,
    ) -> bool {
        (self.rail_w - target_rail_w).abs() < 0.4
            && (self.scroll_y - target_scroll_y).abs() < 0.4
            && (self.osd_alpha - target_osd).abs() < 0.01
            && (self.chat_w - target_chat_w).abs() < 0.5
            && (self.focus_pop - 1.0).abs() < 0.01
    }
}

/// Complete UI state rendered into a `DrawList`.
pub struct UiState {
    pub screen: ActiveScreen,
    pub prev_screen: ActiveScreen,
    pub focus: FocusZone,
    pub rail_idx: usize,
    pub grid_idx: usize,
    pub osd_btn_idx: usize,
    pub osd_visible: bool,
    pub osd_timer_secs: f32,
    pub player_focus: PlayerFocus,
    pub player_settings_open: bool,
    pub player_settings_idx: usize,
    pub settings_idx: usize,

    // Data
    pub top_streams: Vec<StreamInfo>,
    pub categories: Vec<CategoryInfo>,
    pub active_category: String,
    pub category_streams: Vec<StreamInfo>,
    pub following_streams: Vec<StreamInfo>,
    pub search_query: String,
    pub search_results: Vec<StreamInfo>,
    pub search_kb_idx: usize,
    pub search_kb_ru: bool,
    pub search_focus_results: bool,
    pub loading_msg: Option<String>,
    pub status_toast: Option<String>,

    // Player & Chat
    pub active_stream: Option<StreamInfo>,
    pub player_status_text: String,
    pub player_paused: bool,
    pub player_quality_label: String,
    pub player_qualities: Vec<String>,
    pub player_quality_idx: usize,
    pub has_desktop_video_frame: bool,
    pub chat_messages: Vec<ChatMessage>,
    pub chat_connected: bool,
    pub seventv_emote_count: usize,

    // DevMode info
    pub devmode_url: String,
    pub devmode_pin: String,

    pub anim: UiAnimState,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            screen: ActiveScreen::Home,
            prev_screen: ActiveScreen::Home,
            focus: FocusZone::Content,
            rail_idx: 0,
            grid_idx: 0,
            osd_btn_idx: 0,
            osd_visible: true,
            osd_timer_secs: 5.0,
            player_focus: PlayerFocus::OsdBar,
            player_settings_open: false,
            player_settings_idx: 0,
            settings_idx: 0,
            top_streams: Vec::new(),
            categories: Vec::new(),
            active_category: String::new(),
            category_streams: Vec::new(),
            following_streams: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            search_kb_idx: 0,
            search_kb_ru: false,
            search_focus_results: false,
            loading_msg: None,
            status_toast: None,
            active_stream: None,
            player_status_text: String::new(),
            player_paused: false,
            player_quality_label: "Auto".to_string(),
            player_qualities: vec![
                "Auto".to_string(),
                "1080p60".to_string(),
                "720p60".to_string(),
                "480p".to_string(),
                "360p".to_string(),
            ],
            player_quality_idx: 0,
            has_desktop_video_frame: false,
            chat_messages: Vec::new(),
            chat_connected: false,
            seventv_emote_count: 0,
            devmode_url: String::new(),
            devmode_pin: String::new(),
            anim: UiAnimState::default(),
        }
    }
}

pub const KB_KEYS_EN: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0",
    "q", "w", "e", "r", "t", "y", "u", "i", "o", "p",
    "a", "s", "d", "f", "g", "h", "j", "k", "l", "_",
    "z", "x", "c", "v", "b", "n", "m", "-", ".", "/",
    "LANG", "SPACE", "DEL", "CLEAR", "GO",
];

pub const KB_KEYS_RU: &[&str] = &[
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0",
    "й", "ц", "у", "к", "е", "н", "г", "ш", "щ", "з",
    "ф", "ы", "в", "а", "п", "р", "о", "л", "д", "ж",
    "я", "ч", "с", "м", "и", "т", "ь", "б", "ю", "э",
    "LANG", "SPACE", "DEL", "CLEAR", "GO",
];

impl UiState {
    pub fn kb_keys(&self) -> &'static [&'static str] {
        if self.search_kb_ru {
            KB_KEYS_RU
        } else {
            KB_KEYS_EN
        }
    }

    pub fn push_chat(&mut self, msg: ChatMessage) {
        self.chat_messages.push(msg);
        if self.chat_messages.len() > 80 {
            let drain = self.chat_messages.len() - 80;
            self.chat_messages.drain(0..drain);
        }
    }

    pub fn target_rail_w(&self) -> f32 {
        if self.screen == ActiveScreen::Player {
            0.0
        } else if self.focus == FocusZone::Rail {
            218.0
        } else {
            76.0
        }
    }

    pub fn target_scroll_y(&self) -> f32 {
        match self.screen {
            ActiveScreen::Home | ActiveScreen::CategoryStreams | ActiveScreen::Following => {
                let row = self.grid_idx / 4;
                if row >= 2 {
                    ((row - 1) as f32) * 238.0
                } else {
                    0.0
                }
            }
            ActiveScreen::Browse => {
                let row = self.grid_idx / 5;
                if row >= 2 {
                    ((row - 1) as f32) * 265.0
                } else {
                    0.0
                }
            }
            ActiveScreen::Settings if self.settings_idx >= 7 => {
                ((self.settings_idx - 6) as f32) * 60.0
            }
            _ => 0.0,
        }
    }

    pub fn target_osd_alpha(&self) -> f32 {
        if self.screen == ActiveScreen::Player && self.osd_visible {
            1.0
        } else {
            0.0
        }
    }
}

/// Truncates text with `…` so it fits `max_w` pixels.
pub fn truncate_text(text: &str, size: f32, bold: bool, max_w: f32) -> String {
    if measure_text(text, size, bold) <= max_w {
        return text.to_string();
    }
    let ellipsis_w = measure_text("…", size, bold);
    let budget = (max_w - ellipsis_w).max(0.0);
    let mut out = String::new();
    let mut w = 0.0f32;
    for ch in text.chars() {
        let cw = measure_text(&ch.to_string(), size, bold);
        if w + cw > budget {
            break;
        }
        w += cw;
        out.push(ch);
    }
    out.push('…');
    out
}

/// Renders the current `UiState` into `dl` (`1280x720` logical coordinates).
pub fn build_draw_list(state: &UiState, cfg: &AppConfig, dl: &mut DrawList) {
    let s = strings(cfg.language);
    if state.screen == ActiveScreen::Player {
        // True alpha=0 punch-through for LG webOS 3.5 Starfish hardware video plane.
        dl.reset(theme::BG_TRANSPARENT);
        render_player_screen(state, cfg, s, dl);
        return;
    }

    dl.reset(theme::BG_CANVAS);

    let rail_w = state.anim.rail_w.max(76.0);
    let content_x = rail_w + 26.0;
    let content_w = LOGICAL_W - content_x - 28.0;

    match state.screen {
        ActiveScreen::Home => {
            render_stream_grid(
                dl,
                s.section_top_live,
                &state.top_streams,
                content_x,
                content_w,
                state,
                s,
            );
        }
        ActiveScreen::Browse => {
            render_categories_grid(dl, content_x, content_w, state, s);
        }
        ActiveScreen::CategoryStreams => {
            let title = if state.active_category.is_empty() {
                s.section_categories
            } else {
                &state.active_category
            };
            render_stream_grid(
                dl,
                title,
                &state.category_streams,
                content_x,
                content_w,
                state,
                s,
            );
        }
        ActiveScreen::Search => {
            render_search_screen(dl, content_x, content_w, state, s);
        }
        ActiveScreen::Following => {
            if !cfg.auth.is_signed_in() {
                render_header(dl, content_x, s.section_following, None);
                dl.stroked_rect(
                    content_x,
                    110.0,
                    content_w.min(720.0),
                    110.0,
                    14.0,
                    theme::BG_CARD,
                    theme::BORDER_SUBTLE,
                    1.5,
                );
                dl.text_clipped(
                    s.following_signed_out,
                    content_x + 24.0,
                    152.0,
                    20.0,
                    theme::TEXT_SECONDARY,
                    false,
                    670.0,
                );
            } else {
                render_stream_grid(
                    dl,
                    s.section_following,
                    &state.following_streams,
                    content_x,
                    content_w,
                    state,
                    s,
                );
            }
        }
        ActiveScreen::Settings => {
            render_settings_screen(dl, content_x, content_w, state, cfg, s);
        }
        ActiveScreen::Player => {}
    }

    // Left navigation rail rendered on top so expanded rail overlays smoothly.
    render_rail(dl, rail_w, state, cfg.language);

    // Bottom subtle remote hint bar.
    dl.rect(rail_w, LOGICAL_H - 34.0, LOGICAL_W - rail_w, 34.0, 0.0, [14, 14, 16, 230]);
    dl.text(
        s.hint_remote,
        rail_w + 26.0,
        LOGICAL_H - 25.0,
        14.0,
        theme::TEXT_MUTED,
        false,
    );

    if let Some(toast) = &state.status_toast {
        let tw = measure_text(toast, 16.0, true).min(560.0) + 32.0;
        let tx = LOGICAL_W - tw - 24.0;
        dl.stroked_rect(
            tx,
            20.0,
            tw,
            40.0,
            10.0,
            [32, 20, 52, 240],
            theme::ACCENT,
            1.5,
        );
        dl.text_clipped(toast, tx + 16.0, 30.0, 16.0, theme::WHITE, true, tw - 32.0);
    }
}

fn render_rail(dl: &mut DrawList, rail_w: f32, state: &UiState, lang: Language) {
    let s = strings(lang);
    dl.rect(0.0, 0.0, rail_w, LOGICAL_H, 0.0, theme::BG_RAIL);
    dl.rect(rail_w - 1.0, 0.0, 1.0, LOGICAL_H, 0.0, theme::BORDER_SUBTLE);

    // Brand logo at top
    dl.icon(IconKind::TwitchLogo, 18.0, 22.0, 38.0, theme::WHITE);
    if rail_w > 130.0 {
        dl.text(s.app_name, 66.0, 28.0, 22.0, theme::WHITE, true);
    }

    let items = [
        (IconKind::Home, s.nav_home, ActiveScreen::Home),
        (IconKind::Browse, s.nav_browse, ActiveScreen::Browse),
        (IconKind::Search, s.nav_search, ActiveScreen::Search),
        (IconKind::Following, s.nav_following, ActiveScreen::Following),
        (IconKind::Settings, s.nav_settings, ActiveScreen::Settings),
    ];

    for (idx, (icon, label, scr)) in items.iter().enumerate() {
        let y = 104.0 + idx as f32 * 64.0;
        dl.push_hit(0.0, y, rail_w, 54.0, HitTarget::RailItem(idx));
        let active = state.screen == *scr
            || (*scr == ActiveScreen::Browse && state.screen == ActiveScreen::CategoryStreams);
        let focused = state.focus == FocusZone::Rail && state.rail_idx == idx;

        if focused {
            dl.stroked_rect(
                10.0,
                y,
                rail_w - 20.0,
                50.0,
                12.0,
                theme::ACCENT,
                theme::ACCENT_LIGHT,
                2.0,
            );
        } else if active {
            dl.rect(10.0, y, rail_w - 20.0, 50.0, 12.0, theme::ACCENT_DIM);
            dl.rect(0.0, y + 10.0, 4.0, 30.0, 2.0, theme::ACCENT);
        }

        let tint = if focused || active {
            theme::WHITE
        } else {
            theme::TEXT_SECONDARY
        };
        dl.icon(*icon, 23.0, y + 11.0, 28.0, tint);
        if rail_w > 130.0 {
            dl.text_clipped(*label, 64.0, y + 15.0, 18.0, tint, focused || active, rail_w - 78.0);
        }
    }
}

fn render_header(dl: &mut DrawList, x: f32, title: &str, count: Option<usize>) {
    dl.text(title, x, 24.0, 28.0, theme::TEXT_PRIMARY, true);
    if let Some(n) = count {
        let badge = format!("{n}");
        let tx = x + measure_text(title, 28.0, true) + 14.0;
        dl.rect(tx, 27.0, 42.0, 24.0, 12.0, theme::ACCENT_DIM);
        dl.text(&badge, tx + 11.0, 31.0, 15.0, theme::ACCENT_LIGHT, true);
    }
}

fn render_stream_grid(
    dl: &mut DrawList,
    title: &str,
    streams: &[StreamInfo],
    x: f32,
    w: f32,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    render_header(dl, x, title, Some(streams.len()));

    if streams.is_empty() {
        let msg = state.loading_msg.as_deref().unwrap_or(s.empty_streams);
        dl.text(msg, x, 100.0, 20.0, theme::TEXT_SECONDARY, false);
        return;
    }

    let cols = 4usize;
    let gap = 18.0;
    let card_w = ((w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let thumb_h = (card_w * 9.0 / 16.0).floor();
    let card_h = thumb_h + 74.0;
    let base_y = 76.0 - state.anim.scroll_y;

    for (idx, st) in streams.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = x + col as f32 * (card_w + gap);
        let cy = base_y + row as f32 * (card_h + 18.0);
        if cy + card_h < 60.0 || cy > LOGICAL_H {
            continue;
        }
        dl.push_hit(cx, cy, card_w, card_h, HitTarget::StreamCard(idx));
        let focused = state.focus == FocusZone::Content && state.grid_idx == idx;
        let pop = if focused { 3.0 * state.anim.focus_pop } else { 0.0 };
        let rx = cx - pop;
        let ry = cy - pop;
        let rw = card_w + pop * 2.0;
        let rh = card_h + pop * 2.0;

        if focused {
            dl.stroked_rect(
                rx,
                ry,
                rw,
                rh,
                12.0,
                theme::BG_CARD_FOCUS,
                theme::ACCENT_LIGHT,
                3.0,
            );
        } else {
            dl.rect(rx, ry, rw, rh, 12.0, theme::BG_CARD);
        }

        // Thumbnail background + image
        dl.rect(cx + 4.0, cy + 4.0, card_w - 8.0, thumb_h - 4.0, 8.0, [28, 28, 34, 255]);
        if !st.preview_url.is_empty() {
            dl.image(&st.preview_url, cx + 4.0, cy + 4.0, card_w - 8.0, thumb_h - 4.0, 8.0);
        }

        // LIVE pill top-left
        dl.rect(cx + 12.0, cy + 12.0, 54.0, 20.0, 5.0, theme::LIVE_RED);
        dl.text(s.live_badge, cx + 19.0, cy + 15.0, 12.0, theme::WHITE, true);

        // Viewers pill bottom-left of thumb
        let viewers_txt = format!("{} {}", format_viewers(st.viewers), s.viewers_suffix);
        let vw = measure_text(&viewers_txt, 12.0, true) + 14.0;
        dl.rect(cx + 12.0, cy + thumb_h - 28.0, vw, 20.0, 5.0, [14, 14, 16, 205]);
        dl.text(&viewers_txt, cx + 19.0, cy + thumb_h - 25.0, 12.0, theme::WHITE, true);

        // Card text metadata
        let title_str = truncate_text(&st.title, 15.0, true, card_w - 20.0);
        dl.text(&title_str, cx + 10.0, cy + thumb_h + 8.0, 15.0, theme::TEXT_PRIMARY, true);
        let name_str = truncate_text(&st.display_name, 14.0, false, card_w - 20.0);
        dl.text(&name_str, cx + 10.0, cy + thumb_h + 29.0, 14.0, theme::ACCENT_LIGHT, false);
        let cat_str = truncate_text(&st.category_name, 13.0, false, card_w - 20.0);
        dl.text(&cat_str, cx + 10.0, cy + thumb_h + 48.0, 13.0, theme::TEXT_SECONDARY, false);
    }
}

fn render_categories_grid(
    dl: &mut DrawList,
    x: f32,
    w: f32,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    render_header(dl, x, s.section_categories, Some(state.categories.len()));
    if state.categories.is_empty() {
        let msg = state.loading_msg.as_deref().unwrap_or(s.loading);
        dl.text(msg, x, 100.0, 20.0, theme::TEXT_SECONDARY, false);
        return;
    }

    let cols = 5usize;
    let gap = 18.0;
    let card_w = ((w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let art_h = (card_w * 1.22).floor().min(200.0);
    let card_h = art_h + 56.0;
    let base_y = 76.0 - state.anim.scroll_y;

    for (idx, cat) in state.categories.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = x + col as f32 * (card_w + gap);
        let cy = base_y + row as f32 * (card_h + 16.0);
        if cy + card_h < 60.0 || cy > LOGICAL_H {
            continue;
        }
        dl.push_hit(cx, cy, card_w, card_h, HitTarget::CategoryCard(idx));
        let focused = state.focus == FocusZone::Content && state.grid_idx == idx;
        if focused {
            dl.stroked_rect(cx - 2.0, cy - 2.0, card_w + 4.0, card_h + 4.0, 12.0, theme::BG_CARD_FOCUS, theme::ACCENT_LIGHT, 3.0);
        } else {
            dl.rect(cx, cy, card_w, card_h, 12.0, theme::BG_CARD);
        }
        dl.rect(cx + 4.0, cy + 4.0, card_w - 8.0, art_h - 4.0, 8.0, [28, 28, 34, 255]);
        if !cat.box_art_url.is_empty() {
            dl.image(&cat.box_art_url, cx + 4.0, cy + 4.0, card_w - 8.0, art_h - 4.0, 8.0);
        }
        let cname = truncate_text(&cat.display_name, 15.0, true, card_w - 18.0);
        dl.text(&cname, cx + 9.0, cy + art_h + 8.0, 15.0, theme::TEXT_PRIMARY, true);
        let vtxt = format!("{} {}", format_viewers(cat.viewers), s.viewers_suffix);
        dl.text(&vtxt, cx + 9.0, cy + art_h + 30.0, 13.0, theme::TEXT_SECONDARY, false);
    }
}

fn render_search_screen(
    dl: &mut DrawList,
    x: f32,
    w: f32,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    render_header(dl, x, s.section_search, Some(state.search_results.len()));

    // Query box
    dl.stroked_rect(x, 72.0, w, 46.0, 10.0, theme::BG_CARD, theme::ACCENT, 2.0);
    if state.search_query.is_empty() {
        dl.text(s.search_hint, x + 16.0, 85.0, 18.0, theme::TEXT_MUTED, false);
    } else {
        dl.text(format!("{}|", state.search_query), x + 16.0, 85.0, 20.0, theme::WHITE, true);
    }

    // On-screen keyboard (left 500px)
    let keys = state.kb_keys();
    let kb_y = 134.0;
    let kw = 46.0;
    let kh = 42.0;
    let kg = 6.0;
    for (i, &k) in keys.iter().enumerate() {
        let (kx, ky, bw) = if i < 40 {
            let col = i % 10;
            let row = i / 10;
            (x + col as f32 * (kw + kg), kb_y + row as f32 * (kh + kg), kw)
        } else {
            let act_i = i - 40;
            let aw = 98.0;
            (x + act_i as f32 * (aw + kg), kb_y + 4.0 * (kh + kg) + 8.0, aw)
        };
        dl.push_hit(kx, ky, bw, kh, HitTarget::SearchKey(i));
        let focused = state.focus == FocusZone::Content && !state.search_focus_results && state.search_kb_idx == i;
        let fill = if focused {
            theme::ACCENT
        } else if k == "GO" {
            theme::ACCENT_DIM
        } else {
            theme::BG_CARD
        };
        dl.stroked_rect(
            kx,
            ky,
            bw,
            kh,
            8.0,
            fill,
            if focused { theme::ACCENT_LIGHT } else { theme::BORDER_SUBTLE },
            if focused { 2.0 } else { 1.0 },
        );
        let label = match k {
            "LANG" => if state.search_kb_ru { "EN" } else { "RU" },
            "SPACE" => s.space_btn,
            "DEL" => s.backspace_btn,
            "CLEAR" => s.clear_btn,
            "GO" => s.search_btn,
            other => other,
        };
        let tw = measure_text(label, 15.0, true);
        dl.text(label, kx + (bw - tw) * 0.5, ky + 13.0, 15.0, theme::WHITE, true);
    }

    // Results list on the right side
    let res_x = x + 540.0;
    let res_w = (w - 540.0).max(320.0);
    if state.search_results.is_empty() {
        dl.text(s.empty_streams, res_x, 144.0, 17.0, theme::TEXT_MUTED, false);
    } else {
        for (idx, st) in state.search_results.iter().take(6).enumerate() {
            let ry = 134.0 + idx as f32 * 82.0;
            dl.push_hit(res_x, ry, res_w, 72.0, HitTarget::SearchResult(idx));
            let focused = state.focus == FocusZone::Content && state.search_focus_results && state.grid_idx == idx;
            dl.stroked_rect(
                res_x,
                ry,
                res_w,
                72.0,
                10.0,
                if focused { theme::BG_CARD_FOCUS } else { theme::BG_CARD },
                if focused { theme::ACCENT_LIGHT } else { theme::BORDER_SUBTLE },
                if focused { 2.5 } else { 1.0 },
            );
            if !st.preview_url.is_empty() {
                dl.image(&st.preview_url, res_x + 6.0, ry + 6.0, 106.0, 60.0, 6.0);
            }
            let dname = truncate_text(&st.display_name, 16.0, true, res_w - 130.0);
            dl.text(&dname, res_x + 122.0, ry + 10.0, 16.0, theme::WHITE, true);
            let title = truncate_text(&st.title, 14.0, false, res_w - 130.0);
            dl.text(&title, res_x + 122.0, ry + 32.0, 14.0, theme::TEXT_SECONDARY, false);
            let meta = format!("{}  •  {} {}", st.category_name, format_viewers(st.viewers), s.viewers_suffix);
            dl.text_clipped(&meta, res_x + 122.0, ry + 50.0, 12.0, theme::ACCENT_LIGHT, false, res_w - 130.0);
        }
    }
}

fn font_scale_label(pct: u8, s: &rusttwitch_core::i18n::Strings) -> &str {
    if pct <= 90 {
        s.font_small
    } else if pct >= 115 {
        s.font_large
    } else {
        s.font_medium
    }
}

fn chat_mode_label(mode: ChatMode, s: &rusttwitch_core::i18n::Strings) -> &str {
    match mode {
        ChatMode::SideBySide => s.chat_mode_side,
        ChatMode::Overlay => s.chat_mode_overlay,
    }
}

fn render_settings_screen(
    dl: &mut DrawList,
    x: f32,
    w: f32,
    state: &UiState,
    cfg: &AppConfig,
    s: &rusttwitch_core::i18n::Strings,
) {
    render_header(dl, x, s.section_settings, None);

    let acc_val = if cfg.auth.is_signed_in() {
        cfg.auth.user_login.clone()
    } else {
        s.set_account_guest.to_string()
    };
    let dev_val = if state.devmode_url.is_empty() {
        "N/A".to_string()
    } else {
        format!("{}  (PIN: {})", state.devmode_url, state.devmode_pin)
    };

    let rows: Vec<(&str, String)> = vec![
        (s.set_language, s.set_language_val.to_string()),
        (s.set_quality, cfg.preferred_quality.clone()),
        (s.set_chat_visible, if cfg.chat_visible { s.on } else { s.off }.to_string()),
        (s.set_chat_mode, chat_mode_label(cfg.chat_mode, s).to_string()),
        (s.set_chat_opacity, format!("{}%", cfg.chat_opacity_pct)),
        (s.set_chat_font, font_scale_label(cfg.chat_font_scale_pct, s).to_string()),
        (s.set_seventv, if cfg.seventv_enabled { s.on } else { s.off }.to_string()),
        (s.set_low_latency, if cfg.low_latency { s.on } else { s.off }.to_string()),
        (s.set_animations, if cfg.animations_enabled { s.on } else { s.off }.to_string()),
        (s.set_account, acc_val),
        (s.set_devmode_logs, dev_val),
    ];

    let row_w = w.min(860.0);
    let base_y = 82.0 - state.anim.scroll_y;
    for (idx, (label, val)) in rows.iter().enumerate() {
        let ry = base_y + idx as f32 * 60.0;
        if ry < 76.0 || ry + 52.0 > LOGICAL_H - 42.0 {
            continue;
        }
        dl.push_hit(x, ry, row_w, 52.0, HitTarget::SettingsRow(idx));
        let focused = state.focus == FocusZone::Content && state.settings_idx == idx;
        dl.stroked_rect(
            x,
            ry,
            row_w,
            52.0,
            11.0,
            if focused { theme::BG_CARD_FOCUS } else { theme::BG_CARD },
            if focused { theme::ACCENT_LIGHT } else { theme::BORDER_SUBTLE },
            if focused { 2.5 } else { 1.0 },
        );
        dl.text(*label, x + 22.0, ry + 15.0, 17.0, theme::TEXT_PRIMARY, true);
        let vw = measure_text(val, 16.0, true);
        dl.text(val, x + row_w - vw - 22.0, ry + 16.0, 16.0, theme::ACCENT_LIGHT, true);
    }
}

fn render_player_screen(
    state: &UiState,
    cfg: &AppConfig,
    s: &rusttwitch_core::i18n::Strings,
    dl: &mut DrawList,
) {
    let chat_w = if cfg.animations_enabled {
        state.anim.chat_w
    } else if cfg.chat_visible {
        336.0
    } else {
        0.0
    };
    let osd_area_w = (LOGICAL_W - chat_w).clamp(800.0, LOGICAL_W);

    // On desktop Xvfb/SDL2, render decoded live video frame matching the exact webOS AcbAPI mode:
    // - SideBySide: exact 16:9 centered on left beside chat (no cropping, no covering!)
    // - Overlay: full 1280x720 behind translucent chat
    if state.has_desktop_video_frame {
        if cfg.chat_mode == ChatMode::SideBySide && chat_w > 8.0 {
            let vw = (LOGICAL_W - chat_w).max(640.0);
            let vh = (vw * 9.0 / 16.0).min(LOGICAL_H);
            let vy = ((LOGICAL_H - vh) * 0.5).max(0.0);
            dl.image("__video_frame__", 0.0, vy, vw, vh, 0.0);
        } else {
            dl.image("__video_frame__", 0.0, 0.0, LOGICAL_W, LOGICAL_H, 0.0);
        }
    }

    // Live IRCv3 + 7TV Chat Sidebar (animated hide/show, hidden behind Settings Drawer when open)
    if chat_w > 8.0 {
        let alpha = if cfg.chat_mode == ChatMode::SideBySide {
            248u8
        } else {
            ((cfg.chat_opacity_pct as f32 / 100.0) * 255.0).clamp(90.0, 255.0) as u8
        };
        let cx = LOGICAL_W - chat_w;
        dl.rect(cx, 0.0, chat_w, LOGICAL_H, 0.0, [18, 18, 22, alpha]);
        dl.rect(cx, 0.0, 1.0, LOGICAL_H, 0.0, theme::BORDER_SUBTLE);

        // Chat header with 7TV count + D-pad & Magic Remote reachable Hide Chat button
        dl.rect(
            cx + 1.0,
            0.0,
            chat_w - 1.0,
            48.0,
            0.0,
            [24, 24, 30, alpha.saturating_add(16)],
        );
        dl.icon(IconKind::Chat, cx + 14.0, 12.0, 22.0, theme::ACCENT_LIGHT);
        dl.text(s.chat_title, cx + 44.0, 14.0, 17.0, theme::WHITE, true);

        let close_x = cx + chat_w - 38.0;
        let close_focused =
            state.osd_visible && !state.player_settings_open && state.player_focus == PlayerFocus::ChatClose;
        dl.stroked_rect(
            close_x,
            10.0,
            28.0,
            28.0,
            6.0,
            if close_focused { theme::ACCENT } else { [44, 44, 54, 230] },
            if close_focused { theme::ACCENT_LIGHT } else { theme::BORDER_SUBTLE },
            if close_focused { 2.5 } else { 1.0 },
        );
        dl.text("x", close_x + 9.0, 14.0, 16.0, theme::WHITE, true);
        if !state.player_settings_open {
            dl.push_hit(close_x - 4.0, 6.0, 36.0, 36.0, HitTarget::PlayerChatToggle);
        }

        let sub = if state.chat_connected {
            if cfg.seventv_enabled && state.seventv_emote_count > 0 {
                format!("7TV: {}", state.seventv_emote_count)
            } else {
                s.chat_connected.to_string()
            }
        } else {
            s.chat_connecting.to_string()
        };
        let sw = measure_text(&sub, 12.0, false);
        dl.text(
            &sub,
            close_x - sw - 10.0,
            17.0,
            12.0,
            theme::ACCENT_LIGHT,
            false,
        );

        // Render newest messages bottom-up with scaled font + colored badge icons + 7TV/Twitch emotes
        let scale = (cfg.chat_font_scale_pct as f32 / 100.0).clamp(0.85, 1.25);
        let font_sz = 14.5 * scale;
        let line_h = (24.0 * scale).round();
        let emote_sz = (22.0 * scale).round();
        let mut y = LOGICAL_H - 18.0;
        let pad_x = cx + 12.0;
        let max_line_w = (chat_w - 24.0).max(120.0);

        for msg in state.chat_messages.iter().rev() {
            if y < 60.0 {
                break;
            }
            let laid_out = layout_chat_message(msg, max_line_w, 3);
            let block_h = laid_out.lines.len() as f32 * line_h + 6.0;
            y -= block_h;
            if y < 52.0 {
                break;
            }
            for (li, items) in laid_out.lines.iter().enumerate() {
                let ly = y + li as f32 * line_h;
                let mut cur_x = pad_x;
                for item in items {
                    match item {
                        ChatDrawItem::Badge(b) => {
                            draw_chat_badge(dl, *b, cur_x, ly + 1.0);
                            cur_x += 20.0;
                        }
                        ChatDrawItem::Author(name) => {
                            let col = [msg.color_rgb[0], msg.color_rgb[1], msg.color_rgb[2], 255];
                            dl.text(name, cur_x, ly + 2.0, font_sz, col, true);
                            cur_x += measure_text(name, font_sz, true) + 4.0;
                        }
                        ChatDrawItem::Word(w) => {
                            dl.text(w, cur_x, ly + 2.0, font_sz, theme::TEXT_PRIMARY, false);
                            cur_x += measure_text(w, font_sz, false) + 4.0;
                        }
                        ChatDrawItem::Emote { url, .. } => {
                            dl.image(url, cur_x, ly - 1.0, emote_sz, emote_sz, 2.0);
                            cur_x += emote_sz + 4.0;
                        }
                    }
                }
            }
        }
    }

    // Auto-hiding Twitch-Purple OSD
    let osd_a = (state.anim.osd_alpha * 255.0).clamp(0.0, 255.0) as u8;
    if osd_a > 6 {
        dl.gradient(
            0.0,
            0.0,
            osd_area_w,
            118.0,
            0.0,
            [14, 14, 16, (osd_a as u16 * 225 / 255) as u8],
            [14, 14, 16, 0],
        );
        if let Some(st) = &state.active_stream {
            dl.rect(24.0, 22.0, 68.0, 24.0, 6.0, [235, 4, 0, osd_a]);
            let pill = if state.player_paused {
                s.player_paused
            } else {
                s.player_live
            };
            dl.text(pill, 31.0, 26.0, 12.0, [255, 255, 255, osd_a], true);

            dl.text(&st.display_name, 104.0, 20.0, 24.0, [255, 255, 255, osd_a], true);
            let meta = format!(
                "{}  •  {} {}  •  {}",
                st.category_name,
                format_viewers(st.viewers),
                s.viewers_suffix,
                state.player_quality_label
            );
            dl.text_clipped(
                &meta,
                104.0,
                49.0,
                15.0,
                [191, 148, 255, osd_a],
                false,
                osd_area_w - 130.0,
            );
            dl.text_clipped(
                &st.title,
                24.0,
                76.0,
                16.0,
                [239, 239, 241, osd_a],
                false,
                osd_area_w - 48.0,
            );
        }

        // Bottom OSD controls: Play/Pause, Chat Toggle, Twitch Settings Drawer, Refresh, Back
        dl.gradient(
            0.0,
            LOGICAL_H - 126.0,
            osd_area_w,
            126.0,
            0.0,
            [14, 14, 16, 0],
            [14, 14, 16, (osd_a as u16 * 235 / 255) as u8],
        );
        let chat_btn_label = if cfg.chat_visible {
            format!("{}: {}", s.btn_chat, s.on)
        } else {
            format!("{}: {}", s.btn_chat, s.off)
        };
        let btns: [(IconKind, &str); 5] = [
            (
                if state.player_paused {
                    IconKind::Play
                } else {
                    IconKind::Pause
                },
                s.btn_play_pause,
            ),
            (IconKind::Chat, chat_btn_label.as_str()),
            (IconKind::Settings, s.btn_settings),
            (IconKind::Refresh, s.btn_refresh),
            (IconKind::Back, s.btn_back),
        ];
        let mut bx = 24.0;
        let by = LOGICAL_H - 72.0;
        for (i, (icon, label)) in btns.iter().enumerate() {
            let bw = (measure_text(label, 15.0, true) + 56.0).max(112.0);
            let focused = !state.player_settings_open
                && state.player_focus == PlayerFocus::OsdBar
                && state.osd_btn_idx == i;
            let fill = if focused {
                [145, 70, 255, osd_a]
            } else {
                [31, 31, 38, (osd_a as u16 * 215 / 255) as u8]
            };
            dl.stroked_rect(
                bx,
                by,
                bw,
                44.0,
                10.0,
                fill,
                if focused {
                    [191, 148, 255, osd_a]
                } else {
                    [60, 60, 72, osd_a]
                },
                if focused { 2.0 } else { 1.0 },
            );
            dl.icon(*icon, bx + 12.0, by + 11.0, 22.0, [255, 255, 255, osd_a]);
            dl.text(*label, bx + 40.0, by + 13.0, 15.0, [255, 255, 255, osd_a], true);
            if !state.player_settings_open {
                dl.push_hit(bx, by, bw, 44.0, HitTarget::PlayerOsdButton(i));
            }
            bx += bw + 12.0;
        }

        if !state.player_status_text.is_empty() {
            dl.text(
                &state.player_status_text,
                24.0,
                LOGICAL_H - 96.0,
                14.0,
                [173, 173, 184, osd_a],
                false,
            );
        }
    }

    // Real Twitch-style In-Player Settings Drawer (opened via "Настройки" button)
    if state.player_settings_open {
        let dw = 420.0;
        let dx = LOGICAL_W - dw;
        dl.rect(dx, 0.0, dw, LOGICAL_H, 0.0, [16, 16, 20, 246]);
        dl.rect(dx, 0.0, 2.0, LOGICAL_H, 0.0, theme::ACCENT);
        dl.icon(IconKind::Settings, dx + 22.0, 24.0, 24.0, theme::ACCENT_LIGHT);
        dl.text(s.btn_settings, dx + 56.0, 24.0, 22.0, theme::WHITE, true);

        let rows: Vec<(&str, String)> = vec![
            (s.set_quality, state.player_quality_label.clone()),
            (s.set_chat_visible, if cfg.chat_visible { s.on } else { s.off }.to_string()),
            (s.set_chat_mode, chat_mode_label(cfg.chat_mode, s).to_string()),
            (s.set_chat_opacity, format!("{}%", cfg.chat_opacity_pct)),
            (s.set_chat_font, font_scale_label(cfg.chat_font_scale_pct, s).to_string()),
            (s.set_seventv, if cfg.seventv_enabled { s.on } else { s.off }.to_string()),
            (s.set_low_latency, if cfg.low_latency { s.on } else { s.off }.to_string()),
            (s.set_language, s.set_language_val.to_string()),
        ];

        for (idx, (label, val)) in rows.iter().enumerate() {
            let ry = 76.0 + idx as f32 * 64.0;
            let focused = state.player_settings_idx == idx;
            dl.push_hit(dx + 16.0, ry, dw - 32.0, 54.0, HitTarget::PlayerSettingRow(idx));
            dl.stroked_rect(
                dx + 16.0,
                ry,
                dw - 32.0,
                54.0,
                10.0,
                if focused { theme::BG_CARD_FOCUS } else { theme::BG_CARD },
                if focused { theme::ACCENT_LIGHT } else { theme::BORDER_SUBTLE },
                if focused { 2.5 } else { 1.0 },
            );
            dl.text(*label, dx + 30.0, ry + 17.0, 16.0, theme::TEXT_PRIMARY, true);
            let vw = measure_text(val, 15.0, true);
            dl.text(val, dx + dw - 30.0 - vw, ry + 18.0, 15.0, theme::ACCENT_LIGHT, true);
        }
    }
}

enum ChatDrawItem {
    Badge(ChatBadge),
    Author(String),
    Word(String),
    Emote { url: String },
}

struct LaidOutChat {
    lines: Vec<Vec<ChatDrawItem>>,
}

fn layout_chat_message(msg: &ChatMessage, max_w: f32, max_lines: usize) -> LaidOutChat {
    let mut lines: Vec<Vec<ChatDrawItem>> = vec![Vec::new()];
    let mut cur_w = 0.0f32;

    // 1. Badges (up to 3 colored icons)
    for &b in msg.badges.iter().take(3) {
        lines[0].push(ChatDrawItem::Badge(b));
        cur_w += 20.0;
    }

    // 2. Author name
    let author_label = format!("{}:", msg.author);
    let aw = measure_text(&author_label, 14.5, true) + 4.0;
    lines[0].push(ChatDrawItem::Author(author_label));
    cur_w += aw;

    // 3. Inline spans (Twitch native + 7TV emotes + text words)
    let fallback = [ChatSpan::Text(msg.text.clone())];
    let spans: &[ChatSpan] = if msg.spans.is_empty() {
        &fallback
    } else {
        &msg.spans
    };

    for sp in spans {
        match sp {
            ChatSpan::Emote { url, .. } => {
                let ew = 26.0;
                if cur_w + ew > max_w && !lines.last().unwrap().is_empty() {
                    if lines.len() >= max_lines {
                        break;
                    }
                    lines.push(Vec::new());
                    cur_w = 0.0;
                }
                lines.last_mut().unwrap().push(ChatDrawItem::Emote { url: url.clone() });
                cur_w += ew;
            }
            ChatSpan::Text(t) => {
                for word in t.split_whitespace() {
                    let ww = measure_text(word, 14.5, false) + 4.0;
                    if cur_w + ww > max_w && !lines.last().unwrap().is_empty() {
                        if lines.len() >= max_lines {
                            break;
                        }
                        lines.push(Vec::new());
                        cur_w = 0.0;
                    }
                    lines.last_mut().unwrap().push(ChatDrawItem::Word(word.to_string()));
                    cur_w += ww;
                }
            }
        }
    }

    LaidOutChat { lines }
}

/// Draws a crisp Twitch-authentic 16x16 colored badge icon (Broadcaster, Mod, VIP, Sub, Partner, Prime, Turbo).
fn draw_chat_badge(dl: &mut DrawList, badge: ChatBadge, x: f32, y: f32) {
    let (bg, glyph) = match badge {
        ChatBadge::Broadcaster => ([233, 25, 22, 255], "B"),
        ChatBadge::Moderator => ([0, 173, 3, 255], "M"),
        ChatBadge::Vip => ([224, 5, 185, 255], "V"),
        ChatBadge::Subscriber => ([145, 70, 255, 255], "*"),
        ChatBadge::Partner => ([145, 70, 255, 255], "v"),
        ChatBadge::Premium => ([0, 153, 255, 255], "P"),
        ChatBadge::Turbo => ([100, 65, 165, 255], "T"),
        ChatBadge::Staff => ([48, 32, 82, 255], "S"),
    };
    dl.rect(x, y, 16.0, 16.0, 4.0, bg);
    // Draw crisp geometric micro-icon for iconic badges
    match badge {
        ChatBadge::Broadcaster => {
            // White camera body + lens triangle
            dl.rect(x + 3.0, y + 5.0, 7.0, 6.0, 1.0, theme::WHITE);
            dl.rect(x + 11.0, y + 6.0, 2.5, 4.0, 0.5, theme::WHITE);
        }
        ChatBadge::Moderator => {
            // White sword cross
            dl.rect(x + 7.0, y + 3.0, 2.0, 10.0, 0.5, theme::WHITE);
            dl.rect(x + 4.0, y + 9.0, 8.0, 2.0, 0.5, theme::WHITE);
        }
        ChatBadge::Vip => {
            // White diamond gem
            dl.rect(x + 5.0, y + 4.0, 6.0, 2.0, 0.5, theme::WHITE);
            dl.rect(x + 3.5, y + 6.0, 9.0, 3.0, 0.5, theme::WHITE);
            dl.rect(x + 6.0, y + 9.0, 4.0, 3.0, 0.5, theme::WHITE);
        }
        ChatBadge::Subscriber => {
            // White 4-point star
            dl.rect(x + 7.0, y + 3.0, 2.0, 10.0, 0.5, theme::WHITE);
            dl.rect(x + 3.0, y + 7.0, 10.0, 2.0, 0.5, theme::WHITE);
            dl.rect(x + 5.0, y + 5.0, 6.0, 6.0, 1.0, theme::WHITE);
        }
        ChatBadge::Premium => {
            // White crown
            dl.rect(x + 3.0, y + 9.0, 10.0, 3.5, 0.5, theme::WHITE);
            dl.rect(x + 3.0, y + 5.0, 2.0, 4.0, 0.5, theme::WHITE);
            dl.rect(x + 7.0, y + 4.0, 2.0, 5.0, 0.5, theme::WHITE);
            dl.rect(x + 11.0, y + 5.0, 2.0, 4.0, 0.5, theme::WHITE);
        }
        _ => {
            let gw = measure_text(glyph, 11.0, true);
            dl.text(glyph, x + (16.0 - gw) * 0.5, y + 2.0, 11.0, theme::WHITE, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_screen_uses_transparent_punchthrough_bg() {
        let st = UiState { screen: ActiveScreen::Player, ..UiState::default() };
        let cfg = AppConfig::default();
        let mut dl = DrawList::default();
        build_draw_list(&st, &cfg, &mut dl);
        assert_eq!(dl.bg, theme::BG_TRANSPARENT);
    }

    #[test]
    fn home_screen_renders_stream_cards() {
        let mut st = UiState::default();
        st.top_streams.push(StreamInfo {
            id: "1".into(),
            broadcaster_id: "10".into(),
            login: "streamer".into(),
            display_name: "StreamerRU".into(),
            title: "Играем в прямом эфире".into(),
            category_name: "Just Chatting".into(),
            viewers: 12_345,
            language: "ru".into(),
            preview_url: String::new(),
            avatar_url: String::new(),
            created_at: String::new(),
        });
        let cfg = AppConfig::default();
        let mut dl = DrawList::default();
        build_draw_list(&st, &cfg, &mut dl);
        assert_eq!(dl.bg, theme::BG_CANVAS);
        assert!(dl.cmds.len() > 10);
    }
}
