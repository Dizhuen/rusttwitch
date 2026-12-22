//! Interactive `1280x720` LG webOS TV UI shell for RustTwitch (Stage 2).
//!
//! Renders directly into `twitch_render::DrawList` using the embedded Cyrillic+Latin
//! `font_atlas` and 47-icon `icon_atlas`. Supports:
//! - Left navigation rail (Home, Following, Browse, Search, Player, Settings).
//! - 3-column TV stream card grid with D-pad & LG Magic Remote pointer focus.
//! - True `alpha = 0` video punch-through in `Screen::Player` with toggleable HUD & 7TV Chat overlay.
//! - Live English / Russian language toggle via `twitch_core::i18n`.

use twitch_core::i18n::{Lang, TextKey, tr as t};
use twitch_render::icon_atlas::IconKind;
use twitch_render::{
    Color, DrawList, LOGICAL_HEIGHT, LOGICAL_WIDTH, ProfilerSummary, Rect, TextureRef,
};

// Twitch TV dark theme palette
pub const COL_BG: Color = Color::rgb(14, 14, 16); // #0E0E10
pub const COL_SURFACE: Color = Color::rgb(24, 24, 27); // #18181B
pub const COL_CARD: Color = Color::rgb(31, 31, 35); // #1F1F23
pub const COL_CARD_HOVER: Color = Color::rgb(42, 42, 49);
pub const COL_BORDER: Color = Color::rgb(54, 54, 62);
pub const COL_PURPLE: Color = Color::rgb(145, 71, 255); // #9147FF
pub const COL_PURPLE_DIM: Color = Color::rgba(145, 71, 255, 48);
pub const COL_LIVE: Color = Color::rgb(235, 4, 0); // #EB0400
pub const COL_TEXT: Color = Color::rgb(239, 239, 241); // #EFEFF1
pub const COL_TEXT_MUTED: Color = Color::rgb(173, 173, 184); // #ADADB8
pub const COL_HUD_BG: Color = Color::rgba(14, 14, 16, 205);
pub const COL_CHAT_BG: Color = Color::rgba(20, 20, 24, 215);
pub const COL_GREEN: Color = Color::rgb(0, 212, 116);

pub const SIDEBAR_W: f32 = 228.0;
pub const CONTENT_X: f32 = SIDEBAR_W + 24.0;
pub const CONTENT_W: f32 = LOGICAL_WIDTH - CONTENT_X - 24.0;
pub const CHAT_PANEL_W: f32 = 340.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Following,
    Browse,
    Search,
    Player,
    Settings,
}

impl NavTab {
    pub const ALL: [NavTab; 6] = [
        NavTab::Home,
        NavTab::Following,
        NavTab::Browse,
        NavTab::Search,
        NavTab::Player,
        NavTab::Settings,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    pub fn icon(self) -> IconKind {
        match self {
            NavTab::Home => IconKind::Home,
            NavTab::Following => IconKind::Following,
            NavTab::Browse => IconKind::Browse,
            NavTab::Search => IconKind::Search,
            NavTab::Player => IconKind::Play,
            NavTab::Settings => IconKind::Settings,
        }
    }

    pub fn label_key(self) -> TextKey {
        match self {
            NavTab::Home => TextKey::NavHome,
            NavTab::Following => TextKey::NavFollowing,
            NavTab::Browse => TextKey::NavBrowse,
            NavTab::Search => TextKey::NavSearch,
            NavTab::Player => TextKey::NavPlayer,
            NavTab::Settings => TextKey::NavSettings,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusZone {
    Sidebar,
    Content,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiAction {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    ToggleChat,
    ToggleQuality,
    ToggleEmotes,
    Refresh,
    PointerClick { x: f32, y: f32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiOutcome {
    Redraw,
    OpenChannel(String),
    RefreshDirectory,
    Quit,
    None,
}

#[derive(Clone, Debug)]
pub struct StreamCard {
    pub channel_login: String,
    pub display_name: String,
    pub title: String,
    pub category: String,
    pub viewers: u32,
    pub accent_top: Color,
    pub accent_bottom: Color,
}

#[derive(Clone, Debug)]
pub struct PreviewChatLine {
    pub author: String,
    pub author_color: Color,
    pub text: String,
    pub has_7tv_badge: bool,
}

#[derive(Clone, Debug)]
pub struct RuntimeDiagnostics {
    pub app_version: String,
    pub gpu_vendor: String,
    pub gpu_renderer: String,
    pub lan_url: String,
    pub is_webos: bool,
    pub profiler: ProfilerSummary,
}

impl Default for RuntimeDiagnostics {
    fn default() -> Self {
        Self {
            app_version: "0.2.0".into(),
            gpu_vendor: "ARM".into(),
            gpu_renderer: "Mali-400 MP".into(),
            lan_url: "http://127.0.0.1:8765".into(),
            is_webos: false,
            profiler: ProfilerSummary::default(),
        }
    }
}

/// Complete state of the Stage 2 TV UI shell.
#[derive(Clone, Debug)]
pub struct AppUiState {
    pub lang: Lang,
    pub active_tab: NavTab,
    pub focus_zone: FocusZone,
    pub sidebar_idx: usize,
    pub grid_idx: usize,
    pub settings_idx: usize,
    pub search_query: String,
    pub streams: Vec<StreamCard>,
    pub active_channel: String,
    pub active_title: String,
    pub directory_status: String,
    pub player_stream_status: String,
    pub player_hud_visible: bool,
    pub player_chat_visible: bool,
    pub seventv_enabled: bool,
    pub chat_lines: Vec<PreviewChatLine>,
    pub video_tex_id: Option<u32>,
    pub live_video_frames: u64,
    pub live_audio_frames: u64,
    pub diagnostics: RuntimeDiagnostics,
}

impl AppUiState {
    pub fn new(diagnostics: RuntimeDiagnostics) -> Self {
        let streams = vec![
            StreamCard {
                channel_login: "twitch".into(),
                display_name: "Twitch".into(),
                title: "RustTwitch Native LG webOS 3.5 • 60 FPS GLES2".into(),
                category: "Software & Game Development".into(),
                viewers: 14_820,
                accent_top: Color::rgb(78, 38, 148),
                accent_bottom: Color::rgb(26, 18, 46),
            },
            StreamCard {
                channel_login: "dota2ti_ru".into(),
                display_name: "Dota2TI_RU".into(),
                title: "Прямой эфир • Тест кириллицы и 7TV чата".into(),
                category: "Dota 2".into(),
                viewers: 42_310,
                accent_top: Color::rgb(138, 34, 34),
                accent_bottom: Color::rgb(34, 16, 20),
            },
            StreamCard {
                channel_login: "esl_cs2".into(),
                display_name: "ESL_CS2".into(),
                title: "IEM Katowice Playoffs — 1080p60 Hardware Decode".into(),
                category: "Counter-Strike 2".into(),
                viewers: 88_450,
                accent_top: Color::rgb(28, 76, 134),
                accent_bottom: Color::rgb(14, 24, 42),
            },
            StreamCard {
                channel_login: "gamesdonequick".into(),
                display_name: "GamesDoneQuick".into(),
                title: "Speedrun Marathon — Live Charity Event".into(),
                category: "Retro".into(),
                viewers: 31_200,
                accent_top: Color::rgb(24, 108, 86),
                accent_bottom: Color::rgb(14, 32, 28),
            },
            StreamCard {
                channel_login: "lofi_girl".into(),
                display_name: "LofiGirl".into(),
                title: "beats to relax/study to — 24/7 Audio & Video".into(),
                category: "Music".into(),
                viewers: 19_640,
                accent_top: Color::rgb(130, 72, 34),
                accent_bottom: Color::rgb(36, 22, 18),
            },
            StreamCard {
                channel_login: "rustlang".into(),
                display_name: "RustLang".into(),
                title: "Embedded ARMv7 & Mali-400 MP Optimization Stream".into(),
                category: "Science & Technology".into(),
                viewers: 6_120,
                accent_top: Color::rgb(112, 48, 92),
                accent_bottom: Color::rgb(28, 16, 28),
            },
        ];

        let chat_lines = vec![
            PreviewChatLine {
                author: "Dizhuen".into(),
                author_color: Color::rgb(145, 71, 255),
                text: "RustTwitch v0.2+ на LG webOS 3.5 запущен!".into(),
                has_7tv_badge: true,
            },
            PreviewChatLine {
                author: "Mali400".into(),
                author_color: Color::rgb(0, 212, 116),
                text: "60 FPS GLES2 batcher + alpha=0 punch-through OK".into(),
                has_7tv_badge: true,
            },
            PreviewChatLine {
                author: "Viewer_RU".into(),
                author_color: Color::rgb(255, 168, 76),
                text: "Кириллица чёткая, пульт работает мгновенно!".into(),
                has_7tv_badge: false,
            },
            PreviewChatLine {
                author: "SevenTV".into(),
                author_color: Color::rgb(78, 198, 255),
                text: "4x1024 emote atlas pool ready (16 MiB cap)".into(),
                has_7tv_badge: true,
            },
        ];

        Self {
            lang: Lang::Ru,
            active_tab: NavTab::Home,
            focus_zone: FocusZone::Content,
            sidebar_idx: 0,
            grid_idx: 0,
            settings_idx: 0,
            search_query: String::new(),
            streams,
            active_channel: "twitch".into(),
            active_title: "RustTwitch Native LG webOS 3.5 • 60 FPS GLES2".into(),
            directory_status: "Загрузка Twitch...".into(),
            player_stream_status: "Авто (1080p60)".into(),
            player_hud_visible: true,
            player_chat_visible: true,
            seventv_enabled: true,
            chat_lines,
            video_tex_id: None,
            live_video_frames: 0,
            live_audio_frames: 0,
            diagnostics,
        }
    }

    pub fn open_channel(&mut self, channel: &str) {
        let trimmed = channel.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(card) = self
            .streams
            .iter()
            .find(|s| s.channel_login.eq_ignore_ascii_case(trimmed))
        {
            self.active_channel = card.display_name.clone();
            self.active_title = card.title.clone();
        } else {
            self.active_channel = trimmed.to_owned();
            self.active_title = format!("Live • {trimmed}");
        }
        self.active_tab = NavTab::Player;
        self.sidebar_idx = NavTab::Player.index();
        self.focus_zone = FocusZone::Content;
        self.player_hud_visible = true;
        self.player_stream_status = match self.lang {
            Lang::Ru => "Поиск HLS-потока...".into(),
            Lang::En => "Resolving HLS...".into(),
        };
    }

    pub fn push_chat_message(
        &mut self,
        author: String,
        author_color: Color,
        text: String,
        has_7tv_badge: bool,
    ) {
        self.chat_lines.push(PreviewChatLine {
            author,
            author_color,
            text,
            has_7tv_badge,
        });
        if self.chat_lines.len() > 64 {
            let drain = self.chat_lines.len() - 64;
            self.chat_lines.drain(0..drain);
        }
    }

    pub fn set_directory_offline(&mut self) {
        self.directory_status = match self.lang {
            Lang::Ru => "Офлайн • Резервный список".into(),
            Lang::En => "Offline • Fallback list".into(),
        };
    }

    pub fn apply_live_streams(&mut self, cards: Vec<twitch_types::GqlStreamCard>) {
        if cards.is_empty() {
            self.directory_status = "Live: 0".into();
            return;
        }
        let palette = [
            (Color::rgb(78, 38, 148), Color::rgb(26, 18, 46)),
            (Color::rgb(138, 34, 34), Color::rgb(34, 16, 20)),
            (Color::rgb(28, 76, 134), Color::rgb(14, 24, 42)),
            (Color::rgb(24, 108, 86), Color::rgb(14, 32, 28)),
            (Color::rgb(130, 72, 34), Color::rgb(36, 22, 18)),
            (Color::rgb(112, 48, 92), Color::rgb(28, 16, 28)),
        ];
        self.streams = cards
            .into_iter()
            .take(6)
            .enumerate()
            .map(|(i, c)| {
                let (accent_top, accent_bottom) = palette[i % palette.len()];
                StreamCard {
                    channel_login: c.broadcaster_login,
                    display_name: c.broadcaster_name,
                    title: c.title,
                    category: if c.game_name.is_empty() {
                        "Just Chatting".into()
                    } else {
                        c.game_name
                    },
                    viewers: c.viewers_count.min(u32::MAX as u64) as u32,
                    accent_top,
                    accent_bottom,
                }
            })
            .collect();
        if self.grid_idx >= self.streams.len() {
            self.grid_idx = 0;
        }
        self.directory_status = format!("Twitch Live ({})", self.streams.len());
    }

    pub fn handle_action(&mut self, action: UiAction) -> UiOutcome {
        match action {
            UiAction::ToggleChat => {
                self.player_chat_visible = !self.player_chat_visible;
                return UiOutcome::Redraw;
            }
            UiAction::ToggleEmotes => {
                self.seventv_enabled = !self.seventv_enabled;
                return UiOutcome::Redraw;
            }
            UiAction::Refresh => {
                self.directory_status = "Refreshing...".into();
                return UiOutcome::RefreshDirectory;
            }
            UiAction::ToggleQuality => {
                if self.active_tab == NavTab::Player {
                    self.player_hud_visible = !self.player_hud_visible;
                    return UiOutcome::Redraw;
                }
                return UiOutcome::None;
            }
            UiAction::PointerClick { x, y } => return self.handle_pointer_click(x, y),
            _ => {}
        }

        if self.active_tab == NavTab::Player {
            return match action {
                UiAction::Back => {
                    self.active_tab = NavTab::Home;
                    self.sidebar_idx = NavTab::Home.index();
                    self.focus_zone = FocusZone::Content;
                    UiOutcome::Redraw
                }
                UiAction::Select | UiAction::Up | UiAction::Down => {
                    self.player_hud_visible = !self.player_hud_visible;
                    UiOutcome::Redraw
                }
                UiAction::Right | UiAction::Left => {
                    self.player_chat_visible = !self.player_chat_visible;
                    UiOutcome::Redraw
                }
                _ => UiOutcome::None,
            };
        }

        match self.focus_zone {
            FocusZone::Sidebar => match action {
                UiAction::Up => {
                    if self.sidebar_idx > 0 {
                        self.sidebar_idx -= 1;
                        let candidate = NavTab::ALL[self.sidebar_idx];
                        if candidate != NavTab::Player {
                            self.active_tab = candidate;
                        }
                    }
                    UiOutcome::Redraw
                }
                UiAction::Down => {
                    if self.sidebar_idx + 1 < NavTab::ALL.len() {
                        self.sidebar_idx += 1;
                        let candidate = NavTab::ALL[self.sidebar_idx];
                        if candidate != NavTab::Player {
                            self.active_tab = candidate;
                        }
                    }
                    UiOutcome::Redraw
                }
                UiAction::Right | UiAction::Select => {
                    self.active_tab = NavTab::ALL[self.sidebar_idx];
                    self.focus_zone = FocusZone::Content;
                    UiOutcome::Redraw
                }
                UiAction::Back => UiOutcome::Quit,
                _ => UiOutcome::None,
            },
            FocusZone::Content => match self.active_tab {
                NavTab::Home | NavTab::Browse | NavTab::Following => {
                    let count = self.streams.len().max(1);
                    let cols = 3usize;
                    match action {
                        UiAction::Left => {
                            if self.grid_idx.is_multiple_of(cols) {
                                self.focus_zone = FocusZone::Sidebar;
                            } else {
                                self.grid_idx -= 1;
                            }
                            UiOutcome::Redraw
                        }
                        UiAction::Right => {
                            if self.grid_idx + 1 < count && (self.grid_idx % cols) + 1 < cols {
                                self.grid_idx += 1;
                            }
                            UiOutcome::Redraw
                        }
                        UiAction::Up => {
                            if self.grid_idx >= cols {
                                self.grid_idx -= cols;
                            }
                            UiOutcome::Redraw
                        }
                        UiAction::Down => {
                            if self.grid_idx + cols < count {
                                self.grid_idx += cols;
                            }
                            UiOutcome::Redraw
                        }
                        UiAction::Select => {
                            if let Some(card) = self.streams.get(self.grid_idx).cloned() {
                                self.open_channel(&card.channel_login);
                                return UiOutcome::OpenChannel(card.channel_login);
                            }
                            UiOutcome::Redraw
                        }
                        UiAction::Back => {
                            self.focus_zone = FocusZone::Sidebar;
                            UiOutcome::Redraw
                        }
                        _ => UiOutcome::None,
                    }
                }
                NavTab::Settings => match action {
                    UiAction::Left | UiAction::Back => {
                        self.focus_zone = FocusZone::Sidebar;
                        UiOutcome::Redraw
                    }
                    UiAction::Up => {
                        if self.settings_idx > 0 {
                            self.settings_idx -= 1;
                        }
                        UiOutcome::Redraw
                    }
                    UiAction::Down => {
                        if self.settings_idx < 2 {
                            self.settings_idx += 1;
                        }
                        UiOutcome::Redraw
                    }
                    UiAction::Select => {
                        match self.settings_idx {
                            0 => self.lang = self.lang.toggle(),
                            1 => self.seventv_enabled = !self.seventv_enabled,
                            2 => self.player_chat_visible = !self.player_chat_visible,
                            _ => {}
                        }
                        UiOutcome::Redraw
                    }
                    _ => UiOutcome::None,
                },
                NavTab::Search => match action {
                    UiAction::Left | UiAction::Back => {
                        self.focus_zone = FocusZone::Sidebar;
                        UiOutcome::Redraw
                    }
                    UiAction::Select => {
                        if !self.search_query.is_empty() {
                            let q = self.search_query.clone();
                            self.open_channel(&q);
                        }
                        UiOutcome::Redraw
                    }
                    _ => UiOutcome::None,
                },
                NavTab::Player => UiOutcome::None,
            },
        }
    }

    fn handle_pointer_click(&mut self, x: f32, y: f32) -> UiOutcome {
        if self.active_tab == NavTab::Player {
            self.player_hud_visible = !self.player_hud_visible;
            return UiOutcome::Redraw;
        }
        // Sidebar hit test
        if x <= SIDEBAR_W {
            for (i, tab) in NavTab::ALL.iter().enumerate() {
                let item_y = 92.0 + i as f32 * 58.0;
                if Rect::new(14.0, item_y, SIDEBAR_W - 28.0, 48.0).contains(x, y) {
                    self.sidebar_idx = i;
                    self.active_tab = *tab;
                    self.focus_zone = FocusZone::Content;
                    return UiOutcome::Redraw;
                }
            }
            return UiOutcome::None;
        }
        // Grid card hit test
        if matches!(
            self.active_tab,
            NavTab::Home | NavTab::Browse | NavTab::Following
        ) {
            for i in 0..self.streams.len() {
                if stream_card_rect(i).contains(x, y) {
                    self.grid_idx = i;
                    if let Some(card) = self.streams.get(i).cloned() {
                        self.open_channel(&card.channel_login);
                        return UiOutcome::OpenChannel(card.channel_login);
                    }
                    return UiOutcome::Redraw;
                }
            }
        }
        // Settings rows hit test
        if self.active_tab == NavTab::Settings {
            for i in 0..3 {
                let row = Rect::new(CONTENT_X, 110.0 + i as f32 * 70.0, 520.0, 56.0);
                if row.contains(x, y) {
                    self.settings_idx = i;
                    return self.handle_action(UiAction::Select);
                }
            }
        }
        UiOutcome::None
    }
}

fn stream_card_rect(idx: usize) -> Rect {
    let col = idx % 3;
    let row = idx / 3;
    let gap = 20.0;
    let card_w = (CONTENT_W - gap * 2.0) / 3.0;
    let card_h = 256.0;
    let x = CONTENT_X + col as f32 * (card_w + gap);
    let y = 96.0 + row as f32 * (card_h + gap);
    Rect::new(x, y, card_w, card_h)
}

/// Builds the complete `1280x720` `DrawList` for the current `AppUiState`.
pub fn build_frame(state: &AppUiState, dl: &mut DrawList) {
    if state.active_tab == NavTab::Player {
        build_player_punch_through_frame(state, dl);
        return;
    }

    dl.reset(COL_BG);
    draw_sidebar(state, dl);

    match state.active_tab {
        NavTab::Home | NavTab::Browse | NavTab::Following => draw_stream_grid(state, dl),
        NavTab::Search => draw_search_screen(state, dl),
        NavTab::Settings => draw_settings_screen(state, dl),
        NavTab::Player => {}
    }

    draw_footer_hints(state, dl);
}

fn draw_sidebar(state: &AppUiState, dl: &mut DrawList) {
    dl.fill_rect(Rect::new(0.0, 0.0, SIDEBAR_W, LOGICAL_HEIGHT), COL_SURFACE);
    dl.fill_rect(
        Rect::new(SIDEBAR_W - 1.0, 0.0, 1.0, LOGICAL_HEIGHT),
        COL_BORDER,
    );

    // Brand header
    dl.draw_icon(
        IconKind::TwitchLogo,
        Rect::new(22.0, 24.0, 34.0, 34.0),
        COL_PURPLE,
    );
    dl.draw_text("RustTwitch", 66.0, 26.0, 26.0, true, COL_TEXT);

    for (i, tab) in NavTab::ALL.iter().enumerate() {
        let y = 92.0 + i as f32 * 58.0;
        let rect = Rect::new(14.0, y, SIDEBAR_W - 28.0, 48.0);
        let is_selected = state.active_tab == *tab;
        let is_focused = state.focus_zone == FocusZone::Sidebar && state.sidebar_idx == i;

        if is_focused {
            dl.rounded_rect(rect, 10.0, COL_PURPLE);
        } else if is_selected {
            dl.rounded_rect(rect, 10.0, COL_PURPLE_DIM);
            dl.fill_rect(Rect::new(14.0, y + 10.0, 4.0, 28.0), COL_PURPLE);
        }

        let fg = if is_focused || is_selected {
            COL_TEXT
        } else {
            COL_TEXT_MUTED
        };
        dl.draw_icon(tab.icon(), Rect::new(28.0, y + 11.0, 26.0, 26.0), fg);
        dl.draw_text_ellipsis(
            t(state.lang, tab.label_key()),
            62.0,
            y + 14.0,
            SIDEBAR_W - 76.0,
            18.0,
            is_focused || is_selected,
            fg,
        );
    }

    // Bottom status pill (version + language)
    let badge_y = LOGICAL_HEIGHT - 56.0;
    dl.rounded_rect(
        Rect::new(16.0, badge_y, SIDEBAR_W - 32.0, 36.0),
        8.0,
        COL_CARD,
    );
    let ver = format!(
        "v{} • {}",
        state.diagnostics.app_version,
        state.lang.code().to_uppercase()
    );
    dl.draw_text(&ver, 28.0, badge_y + 9.0, 16.0, false, COL_TEXT_MUTED);
}

fn draw_stream_grid(state: &AppUiState, dl: &mut DrawList) {
    let header_key = match state.active_tab {
        NavTab::Following => TextKey::FollowingTitle,
        NavTab::Browse => TextKey::BrowseTitle,
        _ => TextKey::HomeTitle,
    };
    dl.draw_text(
        t(state.lang, header_key),
        CONTENT_X,
        28.0,
        30.0,
        true,
        COL_TEXT,
    );

    let sub = format!(
        "{} • {} • {}",
        state.directory_status,
        state.diagnostics.gpu_renderer,
        if state.seventv_enabled {
            "7TV ON"
        } else {
            "7TV OFF"
        }
    );
    let sub_w = DrawList::measure_text(&sub, 16.0, false);
    dl.draw_text(
        &sub,
        LOGICAL_WIDTH - 24.0 - sub_w,
        36.0,
        16.0,
        false,
        COL_TEXT_MUTED,
    );

    for (i, card) in state.streams.iter().enumerate() {
        let r = stream_card_rect(i);
        let focused = state.focus_zone == FocusZone::Content && state.grid_idx == i;

        dl.rounded_rect(r, 10.0, if focused { COL_CARD_HOVER } else { COL_CARD });
        if focused {
            dl.stroke_rect(r.inset(-2.0), 3.0, COL_PURPLE);
        }

        // 16:9 Thumbnail area
        let thumb_h = 166.0;
        let thumb = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, thumb_h);
        dl.fill_rect_gradient_v(thumb, card.accent_top, card.accent_bottom);

        // Subtle play icon in center of focused card
        if focused {
            let cx = thumb.x + thumb.w * 0.5 - 20.0;
            let cy = thumb.y + thumb.h * 0.5 - 20.0;
            dl.draw_icon(IconKind::Play, Rect::new(cx, cy, 40.0, 40.0), COL_TEXT);
        }

        // LIVE pill top-left
        dl.rounded_rect(
            Rect::new(thumb.x + 10.0, thumb.y + 10.0, 62.0, 24.0),
            5.0,
            COL_LIVE,
        );
        dl.draw_text(
            t(state.lang, TextKey::LiveBadge),
            thumb.x + 19.0,
            thumb.y + 13.0,
            15.0,
            true,
            COL_TEXT,
        );

        // Viewers pill bottom-left
        let viewers_txt = format_viewers(card.viewers, state.lang);
        let vw = DrawList::measure_text(&viewers_txt, 14.0, false) + 18.0;
        dl.rounded_rect(
            Rect::new(thumb.x + 10.0, thumb.bottom() - 32.0, vw, 24.0),
            5.0,
            COL_HUD_BG,
        );
        dl.draw_text(
            &viewers_txt,
            thumb.x + 19.0,
            thumb.bottom() - 28.0,
            14.0,
            false,
            COL_TEXT,
        );

        // Card metadata
        let meta_y = thumb.bottom() + 10.0;
        dl.draw_text_ellipsis(
            &card.title,
            r.x + 12.0,
            meta_y,
            r.w - 24.0,
            17.0,
            true,
            COL_TEXT,
        );
        dl.draw_text_ellipsis(
            &card.display_name,
            r.x + 12.0,
            meta_y + 24.0,
            r.w - 24.0,
            15.0,
            false,
            COL_PURPLE,
        );
        dl.draw_text_ellipsis(
            &card.category,
            r.x + 12.0,
            meta_y + 44.0,
            r.w - 24.0,
            14.0,
            false,
            COL_TEXT_MUTED,
        );
    }
}

fn draw_search_screen(state: &AppUiState, dl: &mut DrawList) {
    dl.draw_text(
        t(state.lang, TextKey::SearchTitle),
        CONTENT_X,
        28.0,
        30.0,
        true,
        COL_TEXT,
    );
    let box_rect = Rect::new(CONTENT_X, 96.0, 680.0, 56.0);
    dl.rounded_rect(box_rect, 10.0, COL_CARD);
    if state.focus_zone == FocusZone::Content {
        dl.stroke_rect(box_rect, 2.0, COL_PURPLE);
    }
    dl.draw_icon(
        IconKind::Search,
        Rect::new(box_rect.x + 16.0, box_rect.y + 15.0, 26.0, 26.0),
        COL_TEXT_MUTED,
    );
    let text = if state.search_query.is_empty() {
        t(state.lang, TextKey::SearchPlaceholder)
    } else {
        state.search_query.as_str()
    };
    dl.draw_text(
        text,
        box_rect.x + 54.0,
        box_rect.y + 17.0,
        20.0,
        false,
        if state.search_query.is_empty() {
            COL_TEXT_MUTED
        } else {
            COL_TEXT
        },
    );

    let lan_hint = format!("LAN Remote: {}", state.diagnostics.lan_url);
    dl.draw_text(&lan_hint, CONTENT_X, 178.0, 18.0, false, COL_TEXT_MUTED);
}

fn draw_settings_screen(state: &AppUiState, dl: &mut DrawList) {
    dl.draw_text(
        t(state.lang, TextKey::NavSettings),
        CONTENT_X,
        28.0,
        30.0,
        true,
        COL_TEXT,
    );

    let rows = [
        (
            t(state.lang, TextKey::SettingsLanguage),
            t(state.lang, TextKey::LanguageName),
            IconKind::Globe,
        ),
        (
            "7TV Emotes & Paints",
            if state.seventv_enabled { "ON" } else { "OFF" },
            IconKind::Emote,
        ),
        (
            t(state.lang, TextKey::ChatTitle),
            if state.player_chat_visible {
                "ON"
            } else {
                "OFF"
            },
            IconKind::Chat,
        ),
    ];

    for (i, (label, val, icon)) in rows.iter().enumerate() {
        let r = Rect::new(CONTENT_X, 110.0 + i as f32 * 70.0, 520.0, 56.0);
        let focused = state.focus_zone == FocusZone::Content && state.settings_idx == i;
        dl.rounded_rect(r, 10.0, if focused { COL_CARD_HOVER } else { COL_CARD });
        if focused {
            dl.stroke_rect(r, 2.0, COL_PURPLE);
        }
        dl.draw_icon(
            *icon,
            Rect::new(r.x + 16.0, r.y + 15.0, 26.0, 26.0),
            COL_PURPLE,
        );
        dl.draw_text(label, r.x + 54.0, r.y + 17.0, 20.0, focused, COL_TEXT);
        let vw = DrawList::measure_text(val, 20.0, true);
        dl.draw_text(
            val,
            r.right() - 20.0 - vw,
            r.y + 17.0,
            20.0,
            true,
            COL_GREEN,
        );
    }

    // Hardware & Runtime Diagnostics Card (right column)
    let diag = Rect::new(CONTENT_X + 550.0, 110.0, 440.0, 320.0);
    dl.rounded_rect(diag, 12.0, COL_SURFACE);
    dl.stroke_rect(diag, 1.0, COL_BORDER);
    dl.draw_text(
        t(state.lang, TextKey::PlaybackStats),
        diag.x + 20.0,
        diag.y + 20.0,
        22.0,
        true,
        COL_TEXT,
    );

    let fps = state.diagnostics.profiler.avg_fps_x10 as f32 / 10.0;
    let lines = [
        format!("Version: v{}", state.diagnostics.app_version),
        format!(
            "Runtime: {}",
            if state.diagnostics.is_webos {
                "LG webOS 3.5"
            } else {
                "Desktop GLES2"
            }
        ),
        format!("GPU Vendor: {}", state.diagnostics.gpu_vendor),
        format!("GPU: {}", state.diagnostics.gpu_renderer),
        format!("LAN: {}", state.diagnostics.lan_url),
        "VRAM Cap: 48 MiB (16 MiB 7TV)".into(),
        format!(
            "Frame p95: {} us ({:.1} FPS)",
            state.diagnostics.profiler.p95_total_us, fps
        ),
    ];
    for (i, line) in lines.iter().enumerate() {
        dl.draw_text_ellipsis(
            line,
            diag.x + 20.0,
            diag.y + 66.0 + i as f32 * 34.0,
            diag.w - 40.0,
            16.0,
            false,
            COL_TEXT_MUTED,
        );
    }
}

/// True `alpha = 0` video punch-through frame for Starfish hardware decode (RFD 0001 C3).
/// The center video region is left completely untouched (`rgba(0, 0, 0, 0)`).
fn build_player_punch_through_frame(state: &AppUiState, dl: &mut DrawList) {
    dl.reset(Color::TRANSPARENT);

    let video_w = if state.player_chat_visible {
        LOGICAL_WIDTH - CHAT_PANEL_W
    } else {
        LOGICAL_WIDTH
    };

    // On desktop GLES2 preview, draw the decoded live H.264 RGBA texture;
    // on LG webOS 3.5 Starfish hardware, `video_tex_id` stays `None` for true alpha=0 punch-through.
    if let Some(tex_id) = state.video_tex_id {
        dl.draw_texture(
            TextureRef::External(tex_id),
            Rect::new(0.0, 0.0, video_w, LOGICAL_HEIGHT),
            [0.0, 0.0, 1.0, 1.0],
            Color::WHITE,
        );
    }

    if state.player_hud_visible {
        // Top OSD bar (height 78 px)
        dl.fill_rect(Rect::new(0.0, 0.0, video_w, 78.0), COL_HUD_BG);
        dl.rounded_rect(Rect::new(24.0, 22.0, 62.0, 28.0), 6.0, COL_LIVE);
        dl.draw_text(
            t(state.lang, TextKey::LiveBadge),
            34.0,
            26.0,
            16.0,
            true,
            COL_TEXT,
        );
        dl.draw_text(&state.active_channel, 100.0, 16.0, 24.0, true, COL_TEXT);
        dl.draw_text_ellipsis(
            &state.active_title,
            100.0,
            46.0,
            video_w - 130.0,
            16.0,
            false,
            COL_TEXT_MUTED,
        );

        // Bottom OSD controls bar (height 76 px)
        let bar_y = LOGICAL_HEIGHT - 76.0;
        dl.fill_rect(Rect::new(0.0, bar_y, video_w, 76.0), COL_HUD_BG);
        dl.draw_icon(
            IconKind::Play,
            Rect::new(28.0, bar_y + 22.0, 30.0, 30.0),
            COL_TEXT,
        );
        dl.draw_icon(
            IconKind::Quality,
            Rect::new(76.0, bar_y + 22.0, 30.0, 30.0),
            COL_TEXT,
        );
        let hint_text = t(state.lang, TextKey::HintBackClose);
        let hint_w = DrawList::measure_text(hint_text, 16.0, false);
        let hint_x = (video_w - 24.0 - hint_w).max(320.0);
        let status_max_w = (hint_x - 116.0 - 20.0).max(80.0);
        dl.draw_text_ellipsis(
            &state.player_stream_status,
            116.0,
            bar_y + 27.0,
            status_max_w,
            18.0,
            false,
            COL_TEXT,
        );
        dl.draw_text(hint_text, hint_x, bar_y + 27.0, 16.0, false, COL_TEXT_MUTED);
    }

    if state.player_chat_visible {
        let cx = LOGICAL_WIDTH - CHAT_PANEL_W;
        dl.fill_rect(
            Rect::new(cx, 0.0, CHAT_PANEL_W, LOGICAL_HEIGHT),
            COL_CHAT_BG,
        );
        dl.fill_rect(Rect::new(cx, 0.0, 1.0, LOGICAL_HEIGHT), COL_BORDER);
        dl.draw_icon(
            IconKind::Chat,
            Rect::new(cx + 16.0, 20.0, 24.0, 24.0),
            COL_PURPLE,
        );
        dl.draw_text(
            t(state.lang, TextKey::ChatTitle),
            cx + 48.0,
            21.0,
            20.0,
            true,
            COL_TEXT,
        );
        dl.fill_rect(Rect::new(cx, 58.0, CHAT_PANEL_W, 1.0), COL_BORDER);

        dl.push_clip(Rect::new(
            cx + 12.0,
            66.0,
            CHAT_PANEL_W - 24.0,
            LOGICAL_HEIGHT - 120.0,
        ));
        let mut y = 76.0;
        let start = state.chat_lines.len().saturating_sub(11);
        for line in &state.chat_lines[start..] {
            let mut x = cx + 16.0;
            if line.has_7tv_badge && state.seventv_enabled {
                dl.rounded_rect(Rect::new(x, y + 2.0, 34.0, 18.0), 4.0, COL_PURPLE);
                dl.draw_text("7TV", x + 4.0, y + 3.0, 12.0, true, COL_TEXT);
                x += 40.0;
            }
            let name = format!("{}: ", line.author);
            let nw = dl.draw_text(&name, x, y, 16.0, true, line.author_color);
            let right_edge = cx + CHAT_PANEL_W - 16.0;
            let first_line_w = (right_edge - (x + nw)).max(40.0);
            let (line1, rest) = split_first_line(&line.text, first_line_w, 16.0);
            dl.draw_text(line1, x + nw, y, 16.0, false, COL_TEXT);
            if !rest.is_empty() {
                y += 21.0;
                dl.draw_text_ellipsis(
                    rest,
                    cx + 16.0,
                    y,
                    CHAT_PANEL_W - 32.0,
                    16.0,
                    false,
                    COL_TEXT,
                );
            }
            y += 32.0;
        }
        dl.pop_clip();

        // Read-only anon footer
        dl.rounded_rect(
            Rect::new(cx + 14.0, LOGICAL_HEIGHT - 48.0, CHAT_PANEL_W - 28.0, 34.0),
            8.0,
            COL_CARD,
        );
        dl.draw_text_ellipsis(
            t(state.lang, TextKey::ChatReadOnlyAnon),
            cx + 24.0,
            LOGICAL_HEIGHT - 40.0,
            CHAT_PANEL_W - 48.0,
            14.0,
            false,
            COL_TEXT_MUTED,
        );
    }
}

fn draw_footer_hints(state: &AppUiState, dl: &mut DrawList) {
    let y = LOGICAL_HEIGHT - 36.0;
    let hints = format!(
        "{}   •   {}   •   {}",
        t(state.lang, TextKey::HintOkSelect),
        t(state.lang, TextKey::HintBackClose),
        t(state.lang, TextKey::HintRedChat),
    );
    dl.draw_text(&hints, CONTENT_X, y, 15.0, false, COL_TEXT_MUTED);
}

fn split_first_line(text: &str, max_width: f32, font_size: f32) -> (&str, &str) {
    if DrawList::measure_text(text, font_size, false) <= max_width {
        return (text, "");
    }
    let mut last_space = None;
    let mut cut = 0usize;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if DrawList::measure_text(&text[..next], font_size, false) > max_width {
            break;
        }
        cut = next;
        if ch.is_whitespace() {
            last_space = Some(idx);
        }
    }
    if let Some(sp) = last_space
        && sp > 0
    {
        return (&text[..sp], text[sp..].trim_start());
    }
    if cut == 0 {
        return ("", text);
    }
    (&text[..cut], text[cut..].trim_start())
}

fn format_viewers(v: u32, lang: Lang) -> String {
    let num = if v >= 1_000 {
        format!("{:.1}K", v as f32 / 1_000.0)
    } else {
        v.to_string()
    };
    format!("{num} {}", t(lang, TextKey::ViewersSuffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use twitch_render::{FRAME_W, SoftwareRenderer};

    #[test]
    fn renders_home_and_player_punch_through_with_exact_alpha_zero() {
        let sw = SoftwareRenderer::new();
        let mut ui = AppUiState::new(RuntimeDiagnostics::default());
        let mut dl = DrawList::new(COL_BG);

        // 1. Home screen renders opaque non-empty UI in Russian & English.
        build_frame(&ui, &mut dl);
        assert!(dl.commands.len() > 40);
        let home_rgba = sw.render_to_rgba(&dl);
        let bg_px = &home_rgba[(40 * FRAME_W + 40) * 4..(40 * FRAME_W + 40) * 4 + 4];
        assert_eq!(bg_px[3], 255);

        // 2. Selecting a stream enters Player mode with exact alpha == 0 video punch-through!
        assert_eq!(
            ui.handle_action(UiAction::Select),
            UiOutcome::OpenChannel("twitch".into())
        );
        assert_eq!(ui.active_tab, NavTab::Player);
        build_frame(&ui, &mut dl);
        let player_rgba = sw.render_to_rgba(&dl);
        // Video area center (400, 360) must be strictly transparent (rgba = 0,0,0,0).
        let vid_off = (360 * FRAME_W + 400) * 4;
        assert_eq!(&player_rgba[vid_off..vid_off + 4], &[0, 0, 0, 0]);
        // Chat panel on right (1100, 360) must be visibly drawn.
        let chat_off = (360 * FRAME_W + 1100) * 4;
        assert!(player_rgba[chat_off + 3] > 180);
    }

    #[test]
    fn navigation_and_language_toggle_work_via_dpad() {
        let mut ui = AppUiState::new(RuntimeDiagnostics::default());
        assert_eq!(ui.lang, Lang::Ru);
        // Move to sidebar -> Settings -> toggle language
        ui.handle_action(UiAction::Back);
        assert_eq!(ui.focus_zone, FocusZone::Sidebar);
        for _ in 0..5 {
            ui.handle_action(UiAction::Down);
        }
        assert_eq!(ui.active_tab, NavTab::Settings);
        ui.handle_action(UiAction::Select);
        assert_eq!(ui.focus_zone, FocusZone::Content);
        ui.handle_action(UiAction::Select);
        assert_eq!(ui.lang, Lang::En);
    }
}
