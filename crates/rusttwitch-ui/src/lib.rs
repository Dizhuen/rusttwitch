//! Platform-agnostic 60 FPS Twitch TV UI (`1280x720` logical canvas).

pub mod font_atlas;
pub mod icon_atlas;
pub mod qr;
pub mod software;

use rusttwitch_core::config::{AppConfig, ChatMode, SleepColorFilter};
use rusttwitch_core::i18n::strings;
use rusttwitch_core::models::{
    format_viewers, CategoryInfo, ChatBadge, ChatMessage, ChatSpan, DeviceCodeInfo, StreamInfo,
};

use crate::font_atlas::measure_text;
use crate::icon_atlas::IconKind;

pub const LOGICAL_W: f32 = 1280.0;
pub const LOGICAL_H: f32 = 720.0;

pub type Color = [u8; 4];

pub mod theme {
    use super::Color;
    pub const BG_TRANSPARENT: Color = [0, 0, 0, 0];
    pub const BG_CANVAS: Color = [11, 12, 16, 255]; // #0B0C10 deep slate canvas
    pub const BG_RAIL: Color = [17, 18, 22, 255]; // #111216 sidebar rail
    pub const BG_SURFACE: Color = [21, 23, 29, 255]; // #15171D elevated panel / drawer
    pub const BG_CARD: Color = [27, 30, 38, 255]; // #1B1E26 resting card
    pub const BG_CARD_FOCUS: Color = [38, 42, 53, 255]; // #262A35 focused surface
    pub const ACCENT: Color = [145, 70, 255, 255]; // #9146FF Twitch Purple
    pub const ACCENT_LIGHT: Color = [191, 148, 255, 255]; // #BF94FF crisp focus ring
    pub const ACCENT_DIM: Color = [145, 70, 255, 52];
    pub const ACCENT_GLOW: Color = [145, 70, 255, 88]; // soft outer focus halo
    pub const LIVE_RED: Color = [235, 16, 20, 255]; // #EB1014
    pub const TEXT_PRIMARY: Color = [242, 244, 246, 255]; // #F2F4F6
    pub const TEXT_SECONDARY: Color = [169, 177, 188, 255]; // #A9B1BC
    pub const TEXT_MUTED: Color = [110, 119, 132, 255]; // #6E7784
    pub const BORDER_SUBTLE: Color = [42, 46, 58, 255]; // #2A2E3A
    pub const BORDER_HAIRLINE: Color = [255, 255, 255, 22]; // subtle glass hairline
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
    HorizGradientRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        left: Color,
        right: Color,
    },
    ShadowRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        blur: f32,
        color: Color,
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
    AuthAction,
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

    #[allow(clippy::too_many_arguments)]
    pub fn horiz_gradient_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        left: Color,
        right: Color,
    ) {
        self.cmds.push(DrawCmd::HorizGradientRect {
            x,
            y,
            w,
            h,
            radius,
            left,
            right,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn shadow_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, blur: f32, color: Color) {
        self.cmds.push(DrawCmd::ShadowRect {
            x,
            y,
            w,
            h,
            radius,
            blur,
            color,
        });
    }

    pub fn focus_glow(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        self.shadow_rect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, radius + 3.0, 12.0, theme::ACCENT_GLOW);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
        self.cmds.push(DrawCmd::Circle { cx, cy, r, color });
    }

    pub fn qr_code(&mut self, url: &str, x: f32, y: f32, size: f32) {
        let qr = crate::qr::encode_qr(url);
        let pad = 12.0;
        self.rect(x, y, size, size, 14.0, theme::WHITE);
        let inner = size - pad * 2.0;
        let cell = (inner / qr.size as f32).floor().max(2.0);
        let used = cell * qr.size as f32;
        let ox = x + (size - used) * 0.5;
        let oy = y + (size - used) * 0.5;
        let dark: Color = [15, 16, 22, 255];
        for row in 0..qr.size {
            let mut col = 0;
            while col < qr.size {
                if qr.get(col, row) {
                    let start = col;
                    while col < qr.size && qr.get(col, row) {
                        col += 1;
                    }
                    self.rect(
                        ox + start as f32 * cell,
                        oy + row as f32 * cell,
                        (col - start) as f32 * cell,
                        cell,
                        0.0,
                        dark,
                    );
                } else {
                    col += 1;
                }
            }
        }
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
    pub toast_timer_secs: f32,
    pub sleep_remaining_secs: Option<f32>,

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

    // Twitch TV OAuth Device Code Flow state
    pub auth_device: Option<DeviceCodeInfo>,
    pub auth_waiting: bool,
    pub auth_status_text: String,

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
            toast_timer_secs: 0.0,
            sleep_remaining_secs: None,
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
            auth_device: None,
            auth_waiting: false,
            auth_status_text: String::new(),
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

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some(msg.into());
        self.toast_timer_secs = 4.5;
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
            ActiveScreen::Home => {
                if self.grid_idx == 0 {
                    0.0
                } else {
                    let row = (self.grid_idx - 1) / 4;
                    if row >= 1 {
                        220.0 + ((row - 1) as f32) * 238.0
                    } else {
                        0.0
                    }
                }
            }
            ActiveScreen::CategoryStreams | ActiveScreen::Following => {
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

/// Deterministic soft-saturated avatar color from a channel login.
fn avatar_color(login: &str) -> Color {
    let mut h: u32 = 2166136261;
    for b in login.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    const PALETTE: [Color; 8] = [
        [145, 70, 255, 255],
        [56, 139, 253, 255],
        [235, 69, 158, 255],
        [46, 184, 134, 255],
        [240, 140, 46, 255],
        [120, 100, 245, 255],
        [224, 72, 86, 255],
        [42, 168, 212, 255],
    ];
    PALETTE[(h as usize) % PALETTE.len()]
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
    // Subtle Spotifast-style ambient top gradient wash behind content
    dl.gradient(
        rail_w,
        0.0,
        LOGICAL_W - rail_w,
        340.0,
        0.0,
        [34, 22, 58, 175],
        [11, 12, 16, 0],
    );

    let content_x = rail_w + 26.0;
    let content_w = LOGICAL_W - content_x - 28.0;

    match state.screen {
        ActiveScreen::Home => {
            render_home_screen(dl, &state.top_streams, content_x, content_w, state, s);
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
                76.0 - state.anim.scroll_y,
                0,
                state,
                s,
            );
        }
        ActiveScreen::Search => {
            render_search_screen(dl, content_x, content_w, state, s);
        }
        ActiveScreen::Following => {
            render_following_screen(dl, content_x, content_w, state, cfg, s);
        }
        ActiveScreen::Settings => {
            render_settings_screen(dl, content_x, content_w, state, cfg, s);
        }
        ActiveScreen::Player => {}
    }

    // Left navigation rail rendered on top so expanded rail overlays with soft shadow.
    render_rail(dl, rail_w, state, cfg);

    // Gentle night-mode dimming & warm tint on browse/menu screens when Sleep Mode is active
    if cfg.sleep_mode {
        if let Some(tint) = sleep_tint_rgba(cfg.sleep_color_filter) {
            dl.rect(0.0, 0.0, LOGICAL_W, LOGICAL_H, 0.0, tint);
        }
        let menu_dim = cfg.sleep_dim_pct.min(72);
        if menu_dim > 0 {
            let a = ((menu_dim as u16) * 255 / 100) as u8;
            dl.rect(0.0, 0.0, LOGICAL_W, LOGICAL_H, 0.0, [0, 0, 0, a]);
        }
    }

    // Floating top-center Spotifast-style pill toast
    if let Some(toast) = &state.status_toast {
        let tw = measure_text(toast, 15.5, true).min(560.0) + 38.0;
        let tx = ((LOGICAL_W - tw) * 0.5).max(rail_w + 16.0);
        dl.shadow_rect(tx, 18.0, tw, 40.0, 20.0, 14.0, [0, 0, 0, 150]);
        dl.stroked_rect(
            tx,
            18.0,
            tw,
            40.0,
            20.0,
            [26, 22, 40, 245],
            theme::ACCENT_LIGHT,
            1.4,
        );
        dl.text_clipped(toast, tx + 19.0, 29.0, 15.5, theme::WHITE, true, tw - 38.0);
    }
}

fn render_rail(dl: &mut DrawList, rail_w: f32, state: &UiState, cfg: &AppConfig) {
    let s = strings(cfg.language);
    if rail_w > 90.0 {
        dl.shadow_rect(0.0, 0.0, rail_w, LOGICAL_H, 0.0, 22.0, [0, 0, 0, 165]);
    }
    dl.rect(0.0, 0.0, rail_w, LOGICAL_H, 0.0, theme::BG_RAIL);
    dl.rect(rail_w - 1.0, 0.0, 1.0, LOGICAL_H, 0.0, theme::BORDER_HAIRLINE);

    // Brand logo at top
    dl.icon(IconKind::TwitchLogo, 19.0, 20.0, 36.0, theme::WHITE);
    if rail_w > 130.0 {
        dl.text(s.app_name, 66.0, 27.0, 21.0, theme::WHITE, true);
    }
    dl.rect(14.0, 74.0, rail_w - 28.0, 1.0, 0.0, theme::BORDER_HAIRLINE);

    let items = [
        (IconKind::Home, s.nav_home, ActiveScreen::Home),
        (IconKind::Browse, s.nav_browse, ActiveScreen::Browse),
        (IconKind::Search, s.nav_search, ActiveScreen::Search),
        (IconKind::Following, s.nav_following, ActiveScreen::Following),
        (IconKind::Settings, s.nav_settings, ActiveScreen::Settings),
    ];

    for (idx, (icon, label, scr)) in items.iter().enumerate() {
        let y = 94.0 + idx as f32 * 58.0;
        dl.push_hit(0.0, y, rail_w, 50.0, HitTarget::RailItem(idx));
        let active = state.screen == *scr
            || (*scr == ActiveScreen::Browse && state.screen == ActiveScreen::CategoryStreams);
        let focused = state.focus == FocusZone::Rail && state.rail_idx == idx;

        if focused {
            dl.focus_glow(10.0, y, rail_w - 20.0, 48.0, 12.0);
            dl.stroked_rect(
                10.0,
                y,
                rail_w - 20.0,
                48.0,
                12.0,
                theme::ACCENT,
                theme::ACCENT_LIGHT,
                2.0,
            );
        } else if active {
            dl.rect(10.0, y, rail_w - 20.0, 48.0, 12.0, theme::ACCENT_DIM);
            dl.rect(4.0, y + 10.0, 4.0, 28.0, 2.0, theme::ACCENT);
        }

        let tint = if focused || active {
            theme::WHITE
        } else {
            theme::TEXT_SECONDARY
        };
        dl.icon(*icon, 24.0, y + 11.0, 26.0, tint);
        if rail_w > 130.0 {
            dl.text_clipped(*label, 62.0, y + 14.0, 17.0, tint, focused || active, rail_w - 76.0);
        }
    }

    // Bottom User Profile Badge (shortcut to Following / Sign In)
    let py = LOGICAL_H - 68.0;
    dl.rect(14.0, py - 12.0, rail_w - 28.0, 1.0, 0.0, theme::BORDER_HAIRLINE);
    let (uname, usub, ucol) = if cfg.auth.is_signed_in() {
        let login = if cfg.auth.user_login.is_empty() {
            "Twitch"
        } else {
            &cfg.auth.user_login
        };
        (login, s.nav_following, avatar_color(login))
    } else {
        (s.auth_guest_label, s.auth_signin_hint, [48, 52, 66, 255])
    };
    dl.circle(38.0, py + 22.0, 17.0, ucol);
    let initial = uname
        .chars()
        .next()
        .unwrap_or('G')
        .to_uppercase()
        .to_string();
    let iw = measure_text(&initial, 16.0, true);
    dl.text(&initial, 38.0 - iw * 0.5, py + 13.0, 16.0, theme::WHITE, true);
    if rail_w > 130.0 {
        dl.text_clipped(uname, 64.0, py + 6.0, 15.0, theme::TEXT_PRIMARY, true, rail_w - 76.0);
        dl.text_clipped(usub, 64.0, py + 26.0, 12.5, theme::ACCENT_LIGHT, false, rail_w - 76.0);
    }
}

fn render_header(dl: &mut DrawList, x: f32, y: f32, title: &str, badge_text: Option<&str>) {
    dl.text(title, x, y, 26.0, theme::TEXT_PRIMARY, true);
    if let Some(badge) = badge_text {
        let tx = x + measure_text(title, 26.0, true) + 14.0;
        let bw = (measure_text(badge, 14.0, true) + 22.0).max(38.0);
        dl.rect(tx, y + 3.0, bw, 24.0, 12.0, theme::ACCENT_DIM);
        dl.text(badge, tx + 11.0, y + 7.0, 14.0, theme::ACCENT_LIGHT, true);
    }
}

fn render_home_screen(
    dl: &mut DrawList,
    streams: &[StreamInfo],
    x: f32,
    w: f32,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    if streams.is_empty() {
        render_header(dl, x, 24.0, s.section_top_live, None);
        let msg = state.loading_msg.as_deref().unwrap_or(s.empty_streams);
        dl.text(msg, x, 92.0, 20.0, theme::TEXT_SECONDARY, false);
        return;
    }

    let scroll = state.anim.scroll_y;
    let hero_y = 22.0 - scroll;
    let hero_h = 212.0;

    // Featured Live Hero Banner (grid_idx == 0)
    if hero_y + hero_h > 0.0 && hero_y < LOGICAL_H {
        let hero = &streams[0];
        let focused = state.focus == FocusZone::Content && state.grid_idx == 0;
        dl.push_hit(x, hero_y, w, hero_h, HitTarget::StreamCard(0));
        dl.shadow_rect(x, hero_y + 4.0, w, hero_h, 18.0, 18.0, [0, 0, 0, 130]);
        if focused {
            dl.focus_glow(x, hero_y, w, hero_h, 18.0);
        }
        dl.stroked_rect(
            x,
            hero_y,
            w,
            hero_h,
            18.0,
            theme::BG_SURFACE,
            if focused { theme::ACCENT_LIGHT } else { theme::BORDER_HAIRLINE },
            if focused { 2.6 } else { 1.0 },
        );

        // Right-side 16:9 live preview blended seamlessly into left info panel
        let img_w = (w * 0.52).clamp(380.0, 560.0);
        let img_x = x + w - img_w;
        dl.rect(img_x, hero_y + 2.0, img_w - 2.0, hero_h - 4.0, 16.0, [24, 26, 36, 255]);
        if !hero.preview_url.is_empty() {
            dl.image(&hero.preview_url, img_x, hero_y + 2.0, img_w - 2.0, hero_h - 4.0, 16.0);
        }
        dl.horiz_gradient_rect(
            img_x - 6.0,
            hero_y + 1.0,
            img_w * 0.58,
            hero_h - 2.0,
            0.0,
            theme::BG_SURFACE,
            [21, 23, 29, 0],
        );

        // Left metadata column
        let info_w = (w - img_w + 70.0).max(340.0);
        // LIVE + viewers pills
        dl.rect(x + 26.0, hero_y + 22.0, 62.0, 24.0, 12.0, theme::LIVE_RED);
        dl.text(s.live_badge, x + 37.0, hero_y + 26.0, 13.0, theme::WHITE, true);
        let vtxt = format!("{} {}", format_viewers(hero.viewers), s.viewers_suffix);
        let vw = measure_text(&vtxt, 13.0, true) + 20.0;
        dl.rect(x + 96.0, hero_y + 22.0, vw, 24.0, 12.0, [34, 38, 48, 225]);
        dl.text(&vtxt, x + 106.0, hero_y + 26.0, 13.0, theme::TEXT_PRIMARY, true);

        // Streamer name + category
        let hname = truncate_text(&hero.display_name, 26.0, true, info_w);
        dl.text(&hname, x + 26.0, hero_y + 56.0, 26.0, theme::WHITE, true);
        let hcat = truncate_text(&hero.category_name, 15.5, true, info_w);
        dl.text(&hcat, x + 26.0, hero_y + 90.0, 15.5, theme::ACCENT_LIGHT, true);

        // Stream title
        let htitle = truncate_text(&hero.title, 15.0, false, info_w);
        dl.text(&htitle, x + 26.0, hero_y + 116.0, 15.0, theme::TEXT_SECONDARY, false);

        // Primary CTA pill button
        let cta_w = measure_text(s.watch_live, 15.5, true) + 46.0;
        dl.stroked_rect(
            x + 26.0,
            hero_y + 152.0,
            cta_w,
            40.0,
            20.0,
            if focused { theme::ACCENT } else { [46, 36, 74, 240] },
            if focused { theme::ACCENT_LIGHT } else { theme::ACCENT },
            1.5,
        );
        dl.icon(IconKind::Play, x + 42.0, hero_y + 163.0, 18.0, theme::WHITE);
        dl.text(s.watch_live, x + 66.0, hero_y + 163.0, 15.5, theme::WHITE, true);
    }

    // Section heading + 4-column stream grid for streams[1..]
    let sec_y = hero_y + hero_h + 24.0;
    if sec_y > -40.0 && sec_y < LOGICAL_H {
        let cnt = format!("{}", streams.len());
        render_header(dl, x, sec_y, s.section_top_live, Some(&cnt));
    }
    if streams.len() > 1 {
        render_stream_grid_cards(dl, &streams[1..], x, w, sec_y + 44.0, 1, state, s);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_stream_grid(
    dl: &mut DrawList,
    title: &str,
    streams: &[StreamInfo],
    x: f32,
    w: f32,
    base_y: f32,
    idx_offset: usize,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    let cnt = format!("{}", streams.len());
    render_header(dl, x, 24.0, title, Some(&cnt));
    if streams.is_empty() {
        let msg = state.loading_msg.as_deref().unwrap_or(s.empty_streams);
        dl.text(msg, x, 94.0, 20.0, theme::TEXT_SECONDARY, false);
        return;
    }
    render_stream_grid_cards(dl, streams, x, w, base_y, idx_offset, state, s);
}

#[allow(clippy::too_many_arguments)]
fn render_stream_grid_cards(
    dl: &mut DrawList,
    streams: &[StreamInfo],
    x: f32,
    w: f32,
    base_y: f32,
    idx_offset: usize,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    let cols = 4usize;
    let gap = 18.0;
    let card_w = ((w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let thumb_h = (card_w * 9.0 / 16.0).floor();
    let card_h = thumb_h + 76.0;

    for (local_idx, st) in streams.iter().enumerate() {
        let idx = local_idx + idx_offset;
        let col = local_idx % cols;
        let row = local_idx / cols;
        let cx = x + col as f32 * (card_w + gap);
        let cy = base_y + row as f32 * (card_h + 18.0);
        if cy + card_h < -10.0 || cy > LOGICAL_H + 10.0 {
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
            dl.focus_glow(rx, ry, rw, rh, 14.0);
            dl.stroked_rect(
                rx,
                ry,
                rw,
                rh,
                14.0,
                theme::BG_CARD_FOCUS,
                theme::ACCENT_LIGHT,
                2.6,
            );
        } else {
            dl.stroked_rect(
                rx,
                ry,
                rw,
                rh,
                14.0,
                theme::BG_CARD,
                theme::BORDER_HAIRLINE,
                1.0,
            );
        }

        // Rounded 16:9 thumbnail
        let tx = cx + 5.0;
        let ty = cy + 5.0;
        let tw = card_w - 10.0;
        let th = thumb_h - 5.0;
        dl.rect(tx, ty, tw, th, 10.0, [20, 22, 30, 255]);
        if !st.preview_url.is_empty() {
            dl.image(&st.preview_url, tx, ty, tw, th, 10.0);
        }

        // LIVE pill top-left
        dl.rect(tx + 8.0, ty + 8.0, 52.0, 20.0, 6.0, theme::LIVE_RED);
        dl.text(s.live_badge, tx + 15.0, ty + 11.0, 11.5, theme::WHITE, true);

        // Frosted viewers pill bottom-left of thumb
        let viewers_txt = format!("{} {}", format_viewers(st.viewers), s.viewers_suffix);
        let vw = measure_text(&viewers_txt, 11.5, true) + 14.0;
        dl.rect(tx + 8.0, ty + th - 26.0, vw, 19.0, 6.0, [11, 12, 16, 215]);
        dl.text(&viewers_txt, tx + 15.0, ty + th - 23.0, 11.5, theme::WHITE, true);

        // Circular channel avatar (or colored initial disc) + 3-line metadata
        let av_cx = cx + 25.0;
        let av_cy = cy + thumb_h + 34.0;
        dl.circle(av_cx, av_cy, 16.0, avatar_color(&st.login));
        let init_ch = st
            .display_name
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        let iw = measure_text(&init_ch, 15.0, true);
        dl.text(&init_ch, av_cx - iw * 0.5, av_cy - 8.0, 15.0, theme::WHITE, true);
        if !st.avatar_url.is_empty() {
            dl.image(&st.avatar_url, av_cx - 16.0, av_cy - 16.0, 32.0, 32.0, 16.0);
        }

        let meta_x = cx + 49.0;
        let meta_w = card_w - 58.0;
        let title_str = truncate_text(&st.title, 14.5, true, meta_w);
        dl.text(&title_str, meta_x, cy + thumb_h + 10.0, 14.5, theme::TEXT_PRIMARY, true);
        let name_str = truncate_text(&st.display_name, 13.5, true, meta_w);
        dl.text(&name_str, meta_x, cy + thumb_h + 30.0, 13.5, theme::ACCENT_LIGHT, true);
        let cat_str = truncate_text(&st.category_name, 12.5, false, meta_w);
        dl.text(&cat_str, meta_x, cy + thumb_h + 49.0, 12.5, theme::TEXT_SECONDARY, false);
    }
}

fn render_following_screen(
    dl: &mut DrawList,
    x: f32,
    w: f32,
    state: &UiState,
    cfg: &AppConfig,
    s: &rusttwitch_core::i18n::Strings,
) {
    if cfg.auth.is_signed_in() {
        let badge = if cfg.auth.user_login.is_empty() {
            format!("{}", state.following_streams.len())
        } else {
            format!("@{} • {}", cfg.auth.user_login, state.following_streams.len())
        };
        render_header(dl, x, 24.0, s.section_following, Some(&badge));
        if state.following_streams.is_empty() {
            let msg = state.loading_msg.as_deref().unwrap_or(s.following_empty_live);
            dl.stroked_rect(x, 96.0, w.min(720.0), 96.0, 16.0, theme::BG_SURFACE, theme::BORDER_HAIRLINE, 1.0);
            dl.text_clipped(msg, x + 26.0, 134.0, 18.0, theme::TEXT_SECONDARY, false, 668.0);
        } else {
            render_stream_grid_cards(
                dl,
                &state.following_streams,
                x,
                w,
                76.0 - state.anim.scroll_y,
                0,
                state,
                s,
            );
        }
        return;
    }

    // Spotifast-style TV Sign-In Hero Card with real scannable QR code & 8-char code
    render_header(dl, x, 24.0, s.section_following, None);
    let card_w = w.min(900.0);
    let card_h = 420.0;
    let cx = x + (w - card_w) * 0.5;
    let cy = 112.0;

    dl.shadow_rect(cx, cy + 6.0, card_w, card_h, 20.0, 22.0, [0, 0, 0, 150]);
    dl.stroked_rect(cx, cy, card_w, card_h, 20.0, theme::BG_SURFACE, theme::BORDER_HAIRLINE, 1.2);

    let left_w = card_w * 0.58;
    dl.icon(IconKind::TwitchLogo, cx + 34.0, cy + 32.0, 34.0, theme::ACCENT_LIGHT);
    dl.text(s.auth_title, cx + 80.0, cy + 35.0, 24.0, theme::WHITE, true);
    dl.text_clipped(s.auth_subtitle, cx + 34.0, cy + 78.0, 15.5, theme::TEXT_SECONDARY, false, left_w - 40.0);

    dl.text_clipped(s.auth_step_1, cx + 34.0, cy + 122.0, 14.5, theme::TEXT_PRIMARY, false, left_w - 40.0);
    dl.text_clipped(s.auth_step_2, cx + 34.0, cy + 150.0, 14.5, theme::TEXT_PRIMARY, false, left_w - 40.0);
    dl.text_clipped(s.auth_step_3, cx + 34.0, cy + 178.0, 14.5, theme::TEXT_PRIMARY, false, left_w - 40.0);

    // Device code display or Start button
    let btn_y = cy + 236.0;
    if let Some(dev) = &state.auth_device {
        dl.text(s.auth_code_label, cx + 34.0, btn_y - 12.0, 12.0, theme::TEXT_MUTED, true);
        let spaced: String = dev
            .user_code
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i == 4 {
                    format!(" - {c}")
                } else {
                    format!("{c} ")
                }
            })
            .collect();
        dl.stroked_rect(
            cx + 34.0,
            btn_y + 10.0,
            340.0,
            64.0,
            14.0,
            theme::BG_CARD,
            theme::ACCENT,
            2.0,
        );
        dl.text(spaced.trim(), cx + 56.0, btn_y + 28.0, 28.0, theme::ACCENT_LIGHT, true);
        let st_txt = if !state.auth_status_text.is_empty() {
            &state.auth_status_text
        } else {
            s.auth_waiting
        };
        dl.text_clipped(st_txt, cx + 34.0, btn_y + 92.0, 14.5, theme::TEXT_SECONDARY, false, left_w - 40.0);
    }

    let focused = state.focus == FocusZone::Content;
    let action_y = if state.auth_device.is_some() { cy + 356.0 } else { cy + 250.0 };
    let btn_w = 270.0;
    dl.push_hit(cx + 34.0, action_y, btn_w, 46.0, HitTarget::AuthAction);
    if focused {
        dl.focus_glow(cx + 34.0, action_y, btn_w, 46.0, 23.0);
    }
    dl.stroked_rect(
        cx + 34.0,
        action_y,
        btn_w,
        46.0,
        23.0,
        if focused { theme::ACCENT } else { [46, 36, 74, 240] },
        if focused { theme::ACCENT_LIGHT } else { theme::ACCENT },
        2.0,
    );
    let label = if state.auth_waiting { s.btn_refresh } else { s.auth_btn_start };
    let lw = measure_text(label, 16.0, true);
    dl.text(label, cx + 34.0 + (btn_w - lw) * 0.5, action_y + 13.0, 16.0, theme::WHITE, true);

    // Right column: crisp scannable QR code + activation URL
    let qr_url = state
        .auth_device
        .as_ref()
        .map(|d| d.verification_uri.as_str())
        .unwrap_or("https://www.twitch.tv/activate");
    let qr_size = 228.0;
    let qr_x = cx + card_w - qr_size - 56.0;
    let qr_y = cy + 68.0;
    dl.shadow_rect(qr_x, qr_y + 4.0, qr_size, qr_size, 16.0, 16.0, [0, 0, 0, 120]);
    dl.qr_code(qr_url, qr_x, qr_y, qr_size);
    let short_url = "twitch.tv/activate";
    let uw = measure_text(short_url, 16.0, true);
    dl.text(short_url, qr_x + (qr_size - uw) * 0.5, qr_y + qr_size + 18.0, 16.0, theme::ACCENT_LIGHT, true);
}

fn render_categories_grid(
    dl: &mut DrawList,
    x: f32,
    w: f32,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    let cnt = format!("{}", state.categories.len());
    render_header(dl, x, 24.0, s.section_categories, Some(&cnt));
    if state.categories.is_empty() {
        let msg = state.loading_msg.as_deref().unwrap_or(s.loading);
        dl.text(msg, x, 94.0, 20.0, theme::TEXT_SECONDARY, false);
        return;
    }

    let cols = 5usize;
    let gap = 18.0;
    let card_w = ((w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let art_h = (card_w * 1.24).floor().min(204.0);
    let card_h = art_h + 58.0;
    let base_y = 76.0 - state.anim.scroll_y;

    for (idx, cat) in state.categories.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = x + col as f32 * (card_w + gap);
        let cy = base_y + row as f32 * (card_h + 16.0);
        if cy + card_h < -10.0 || cy > LOGICAL_H + 10.0 {
            continue;
        }
        dl.push_hit(cx, cy, card_w, card_h, HitTarget::CategoryCard(idx));
        let focused = state.focus == FocusZone::Content && state.grid_idx == idx;
        if focused {
            dl.focus_glow(cx - 2.0, cy - 2.0, card_w + 4.0, card_h + 4.0, 14.0);
            dl.stroked_rect(cx - 2.0, cy - 2.0, card_w + 4.0, card_h + 4.0, 14.0, theme::BG_CARD_FOCUS, theme::ACCENT_LIGHT, 2.6);
        } else {
            dl.stroked_rect(cx, cy, card_w, card_h, 14.0, theme::BG_CARD, theme::BORDER_HAIRLINE, 1.0);
        }
        dl.rect(cx + 5.0, cy + 5.0, card_w - 10.0, art_h - 5.0, 10.0, [20, 22, 30, 255]);
        if !cat.box_art_url.is_empty() {
            dl.image(&cat.box_art_url, cx + 5.0, cy + 5.0, card_w - 10.0, art_h - 5.0, 10.0);
        }
        let cname = truncate_text(&cat.display_name, 14.5, true, card_w - 20.0);
        dl.text(&cname, cx + 10.0, cy + art_h + 9.0, 14.5, theme::TEXT_PRIMARY, true);
        let vtxt = format!("{} {}", format_viewers(cat.viewers), s.viewers_suffix);
        dl.text(&vtxt, cx + 10.0, cy + art_h + 31.0, 12.5, theme::TEXT_SECONDARY, false);
    }
}

fn render_search_screen(
    dl: &mut DrawList,
    x: f32,
    w: f32,
    state: &UiState,
    s: &rusttwitch_core::i18n::Strings,
) {
    let scnt = format!("{}", state.search_results.len());
    render_header(dl, x, 24.0, s.section_search, Some(&scnt));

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

fn sleep_color_label(filter: SleepColorFilter, s: &rusttwitch_core::i18n::Strings) -> &str {
    match filter {
        SleepColorFilter::None => s.color_none,
        SleepColorFilter::Warm => s.color_warm,
        SleepColorFilter::RedShift => s.color_red,
        SleepColorFilter::Grayscale => s.color_gray,
        SleepColorFilter::WarmGrayscale => s.color_warm_gray,
    }
}

fn sleep_dim_label(pct: u8, s: &rusttwitch_core::i18n::Strings) -> String {
    if pct >= 100 {
        s.sleep_blackout.to_string()
    } else {
        format!("{pct}%")
    }
}

fn sleep_timer_label(mins: u16, rem_secs: Option<f32>, s: &rusttwitch_core::i18n::Strings) -> String {
    if let Some(rem) = rem_secs {
        let rm = ((rem / 60.0).ceil() as u16).max(1);
        return format!("{rm} {}", s.sleep_min_suffix);
    }
    if mins == 0 {
        s.off.to_string()
    } else {
        format!("{mins} {}", s.sleep_min_suffix)
    }
}

fn sleep_tint_rgba(filter: SleepColorFilter) -> Option<Color> {
    // True B&W / Warm B&W / Warm / RedShift are applied directly to the TV hardware
    // picture pipeline (color=0, colorTemperature=W40/W50, eyeComfortMode=on) AND to
    // every GLES2 UI shader — never cover video with a milky translucent wash!
    match filter {
        SleepColorFilter::RedShift => Some([180, 18, 4, 68]),
        SleepColorFilter::Warm => Some([255, 120, 20, 24]),
        SleepColorFilter::None
        | SleepColorFilter::Grayscale
        | SleepColorFilter::WarmGrayscale => None,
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
    render_header(dl, x, 24.0, s.section_settings, None);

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
        (s.set_prefer_60fps, if cfg.prefer_60fps { s.on } else { s.off }.to_string()),
        (s.set_sleep_mode, if cfg.sleep_mode { s.on } else { s.off }.to_string()),
        (s.set_sleep_dim, sleep_dim_label(cfg.sleep_dim_pct, s)),
        (s.set_sleep_vol_cap, format!("{}%", cfg.sleep_volume_cap)),
        (s.set_sleep_color, sleep_color_label(cfg.sleep_color_filter, s).to_string()),
        (s.set_sleep_timer, sleep_timer_label(cfg.sleep_timer_mins, state.sleep_remaining_secs, s)),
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
        let ry = base_y + idx as f32 * 58.0;
        if ry < 76.0 || ry + 50.0 > LOGICAL_H - 18.0 {
            continue;
        }
        dl.push_hit(x, ry, row_w, 50.0, HitTarget::SettingsRow(idx));
        let focused = state.focus == FocusZone::Content && state.settings_idx == idx;
        if focused {
            dl.focus_glow(x, ry, row_w, 50.0, 12.0);
        }
        dl.stroked_rect(
            x,
            ry,
            row_w,
            50.0,
            12.0,
            if focused { theme::BG_CARD_FOCUS } else { theme::BG_CARD },
            if focused { theme::ACCENT_LIGHT } else { theme::BORDER_HAIRLINE },
            if focused { 2.4 } else { 1.0 },
        );
        dl.text(*label, x + 22.0, ry + 15.0, 16.5, theme::TEXT_PRIMARY, true);
        let is_on = val == s.on;
        let is_off = val == s.off;
        let vw = measure_text(val, 14.5, true);
        let pill_w = (vw + 26.0).max(58.0);
        let pill_x = x + row_w - pill_w - 18.0;
        let pill_bg = if is_on {
            theme::ACCENT
        } else if is_off {
            [42, 46, 58, 255]
        } else {
            theme::ACCENT_DIM
        };
        let pill_fg = if is_on { theme::WHITE } else if is_off { theme::TEXT_SECONDARY } else { theme::ACCENT_LIGHT };
        dl.rect(pill_x, ry + 10.0, pill_w, 30.0, 15.0, pill_bg);
        dl.text(val, pill_x + (pill_w - vw) * 0.5, ry + 17.0, 14.5, pill_fg, true);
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
    // Sleep Mode hardware-video + chat dimming & warm/red tint layer.
    // Drawn BEFORE OSD/Settings Drawer so controls remain 100% legible even at 100% blackout dimming!
    if cfg.sleep_mode {
        let ui_open = state.osd_visible || state.player_settings_open;
        if let Some(tint) = sleep_tint_rgba(cfg.sleep_color_filter) {
            dl.rect(0.0, 0.0, LOGICAL_W, LOGICAL_H, 0.0, tint);
        }
        let eff_dim = if ui_open {
            cfg.sleep_dim_pct.min(72)
        } else {
            cfg.sleep_dim_pct
        };
        if eff_dim > 0 {
            let a = ((eff_dim as u16) * 255 / 100) as u8;
            dl.rect(0.0, 0.0, LOGICAL_W, LOGICAL_H, 0.0, [0, 0, 0, a]);
        }
    }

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
        let sleep_btn_label = if cfg.sleep_mode {
            if let Some(rem) = state.sleep_remaining_secs {
                let rm = ((rem / 60.0).ceil() as u16).max(1);
                format!("{} {}м", s.btn_sleep, rm)
            } else {
                format!("{} {}%", s.btn_sleep, cfg.sleep_dim_pct)
            }
        } else {
            s.btn_sleep.to_string()
        };
        let btns: [(IconKind, &str); 6] = [
            (
                if state.player_paused {
                    IconKind::Play
                } else {
                    IconKind::Pause
                },
                s.btn_play_pause,
            ),
            (IconKind::Chat, chat_btn_label.as_str()),
            (IconKind::Star, sleep_btn_label.as_str()),
            (IconKind::Settings, s.btn_settings),
            (IconKind::Refresh, s.btn_refresh),
            (IconKind::Back, s.btn_back),
        ];
        let mut bx = 24.0;
        let by = LOGICAL_H - 72.0;
        for (i, (icon, label)) in btns.iter().enumerate() {
            let bw = (measure_text(label, 14.5, true) + 48.0).max(96.0);
            let focused = !state.player_settings_open
                && state.player_focus == PlayerFocus::OsdBar
                && state.osd_btn_idx == i;
            let sleep_active = i == 2 && cfg.sleep_mode;
            let fill = if focused {
                [145, 70, 255, osd_a]
            } else if sleep_active {
                [68, 46, 128, (osd_a as u16 * 230 / 255) as u8]
            } else {
                [31, 31, 38, (osd_a as u16 * 215 / 255) as u8]
            };
            dl.stroked_rect(
                bx,
                by,
                bw,
                44.0,
                22.0,
                fill,
                if focused {
                    [191, 148, 255, osd_a]
                } else if sleep_active {
                    [168, 128, 255, osd_a]
                } else {
                    [60, 60, 72, osd_a]
                },
                if focused { 2.0 } else { 1.0 },
            );
            dl.icon(*icon, bx + 11.0, by + 11.0, 20.0, [255, 255, 255, osd_a]);
            dl.text(*label, bx + 36.0, by + 13.0, 14.5, [255, 255, 255, osd_a], true);
            if !state.player_settings_open {
                dl.push_hit(bx, by, bw, 44.0, HitTarget::PlayerOsdButton(i));
            }
            bx += bw + 10.0;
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
            (s.set_sleep_mode, if cfg.sleep_mode { s.on } else { s.off }.to_string()),
            (s.set_sleep_dim, sleep_dim_label(cfg.sleep_dim_pct, s)),
            (s.set_sleep_vol_cap, format!("{}%", cfg.sleep_volume_cap)),
            (s.set_sleep_color, sleep_color_label(cfg.sleep_color_filter, s).to_string()),
            (s.set_sleep_timer, sleep_timer_label(cfg.sleep_timer_mins, state.sleep_remaining_secs, s)),
            (s.set_chat_visible, if cfg.chat_visible { s.on } else { s.off }.to_string()),
            (s.set_chat_mode, chat_mode_label(cfg.chat_mode, s).to_string()),
            (s.set_chat_opacity, format!("{}%", cfg.chat_opacity_pct)),
            (s.set_chat_font, font_scale_label(cfg.chat_font_scale_pct, s).to_string()),
            (s.set_seventv, if cfg.seventv_enabled { s.on } else { s.off }.to_string()),
            (s.set_low_latency, if cfg.low_latency { s.on } else { s.off }.to_string()),
            (s.set_language, s.set_language_val.to_string()),
        ];

        // Smooth viewport window inside the 420px drawer (10 visible rows at 58px pitch)
        let visible = 10usize;
        let max_start = rows.len().saturating_sub(visible);
        let start_idx = state.player_settings_idx.saturating_sub(visible - 2).min(max_start);
        for (slot, (idx, (label, val))) in rows.iter().enumerate().skip(start_idx).take(visible).enumerate() {
            let ry = 74.0 + slot as f32 * 58.0;
            let focused = state.player_settings_idx == idx;
            dl.push_hit(dx + 16.0, ry, dw - 32.0, 50.0, HitTarget::PlayerSettingRow(idx));
            if focused {
                dl.focus_glow(dx + 16.0, ry, dw - 32.0, 50.0, 12.0);
            }
            dl.stroked_rect(
                dx + 16.0,
                ry,
                dw - 32.0,
                50.0,
                12.0,
                if focused { theme::BG_CARD_FOCUS } else { theme::BG_CARD },
                if focused { theme::ACCENT_LIGHT } else { theme::BORDER_HAIRLINE },
                if focused { 2.4 } else { 1.0 },
            );
            dl.text(*label, dx + 28.0, ry + 16.0, 15.0, theme::TEXT_PRIMARY, true);
            let is_on = val == s.on;
            let is_off = val == s.off;
            let vw = measure_text(val, 13.5, true);
            let pill_w = (vw + 22.0).max(52.0);
            let pill_x = dx + dw - 26.0 - pill_w;
            let pill_bg = if is_on {
                theme::ACCENT
            } else if is_off {
                [42, 46, 58, 255]
            } else {
                theme::ACCENT_DIM
            };
            let pill_fg = if is_on { theme::WHITE } else if is_off { theme::TEXT_SECONDARY } else { theme::ACCENT_LIGHT };
            dl.rect(pill_x, ry + 11.0, pill_w, 28.0, 14.0, pill_bg);
            dl.text(val, pill_x + (pill_w - vw) * 0.5, ry + 17.0, 13.5, pill_fg, true);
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
