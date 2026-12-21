/// Supported UI languages (English default, live Russian toggle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lang {
    #[default]
    En,
    Ru,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ru => "ru",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Lang::En => Lang::Ru,
            Lang::Ru => Lang::En,
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("ru") {
            Lang::Ru
        } else {
            Lang::En
        }
    }
}

/// Exhaustive UI text keys for Stage 1 and Stage 2 screens (EN / RU).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextKey {
    // Navigation tabs
    NavHome,
    NavFollowing,
    NavBrowse,
    NavSearch,
    NavPlayer,
    NavSettings,

    // Discovery / lists
    HomeTitle,
    FollowingTitle,
    FollowingEmpty,
    BrowseTitle,
    BrowseCategories,
    BrowseLiveStreams,
    SearchTitle,
    SearchPlaceholder,
    SearchNoResults,
    ViewersSuffix,
    LiveBadge,
    VodBadge,
    ClipBadge,

    // Auth / DCF / Scopes
    AuthAnonymous,
    AuthSignIn,
    AuthSignOut,
    AuthScanQr,
    AuthEnterCode,
    AuthAwaitingApproval,
    AuthSignedInAs,
    AuthSessionExpired,
    AuthSessionRotatedLost,
    AuthOfflineRetained,
    AuthStepUpModScopes,
    AuthClientIdLabel,

    // Playback / player
    PlaybackLoading,
    PlaybackBuffering,
    PlaybackPlaying,
    PlaybackPaused,
    PlaybackRebuffering,
    PlaybackRecovering,
    PlaybackOffline,
    PlaybackError,
    PlaybackAdBreak,
    PlaybackAudioOnly,
    PlaybackQualityAuto,
    PlaybackQualityTitle,
    PlaybackSubtitles,
    PlaybackStats,

    // Chat & 7TV
    ChatTitle,
    ChatSendPlaceholder,
    ChatReadOnlyAnon,
    ChatPausedScroll,
    ChatEmotes,
    ChatHighlights,
    ChatVodReplay,

    // Moderation & Stage 2 widgets
    UserCardTitle,
    UserCardMessages,
    UserCardWarnings,
    UserCardTimeouts,
    UserCardBans,
    UserCardComments,
    ModLogsTitle,
    ModLogsMissingScopes,
    ModLogsAckRisks,
    ModSliderBan,
    ModSliderTimeout,
    ModSliderDelete,
    ModSliderUnban,
    ConfirmCancel,
    ConfirmAction,

    // Paints, Backup, Store, DevMode, Language
    PaintToolTitle,
    PaintToolSave,
    BackupTitle,
    BackupExport,
    BackupImport,
    StoreTitle,
    StoreNoCheckoutWebos,
    DevModeTitle,
    SettingsLanguage,
    LanguageName,

    // Interactive overlays
    PointsBonusReady,
    PollTitle,
    PredictionTitle,
    RaidIncoming,
    RaidOutgoingCancelHint,

    // Remote hints
    HintOkSelect,
    HintBackClose,
    HintRedChat,
    HintGreenQuality,
    HintYellowEmotes,
    HintBlueFollow,
    HintExitQuit,
}

impl TextKey {
    pub const ALL: &'static [TextKey] = &[
        TextKey::NavHome,
        TextKey::NavFollowing,
        TextKey::NavBrowse,
        TextKey::NavSearch,
        TextKey::NavPlayer,
        TextKey::NavSettings,
        TextKey::HomeTitle,
        TextKey::FollowingTitle,
        TextKey::FollowingEmpty,
        TextKey::BrowseTitle,
        TextKey::BrowseCategories,
        TextKey::BrowseLiveStreams,
        TextKey::SearchTitle,
        TextKey::SearchPlaceholder,
        TextKey::SearchNoResults,
        TextKey::ViewersSuffix,
        TextKey::LiveBadge,
        TextKey::VodBadge,
        TextKey::ClipBadge,
        TextKey::AuthAnonymous,
        TextKey::AuthSignIn,
        TextKey::AuthSignOut,
        TextKey::AuthScanQr,
        TextKey::AuthEnterCode,
        TextKey::AuthAwaitingApproval,
        TextKey::AuthSignedInAs,
        TextKey::AuthSessionExpired,
        TextKey::AuthSessionRotatedLost,
        TextKey::AuthOfflineRetained,
        TextKey::AuthStepUpModScopes,
        TextKey::AuthClientIdLabel,
        TextKey::PlaybackLoading,
        TextKey::PlaybackBuffering,
        TextKey::PlaybackPlaying,
        TextKey::PlaybackPaused,
        TextKey::PlaybackRebuffering,
        TextKey::PlaybackRecovering,
        TextKey::PlaybackOffline,
        TextKey::PlaybackError,
        TextKey::PlaybackAdBreak,
        TextKey::PlaybackAudioOnly,
        TextKey::PlaybackQualityAuto,
        TextKey::PlaybackQualityTitle,
        TextKey::PlaybackSubtitles,
        TextKey::PlaybackStats,
        TextKey::ChatTitle,
        TextKey::ChatSendPlaceholder,
        TextKey::ChatReadOnlyAnon,
        TextKey::ChatPausedScroll,
        TextKey::ChatEmotes,
        TextKey::ChatHighlights,
        TextKey::ChatVodReplay,
        TextKey::UserCardTitle,
        TextKey::UserCardMessages,
        TextKey::UserCardWarnings,
        TextKey::UserCardTimeouts,
        TextKey::UserCardBans,
        TextKey::UserCardComments,
        TextKey::ModLogsTitle,
        TextKey::ModLogsMissingScopes,
        TextKey::ModLogsAckRisks,
        TextKey::ModSliderBan,
        TextKey::ModSliderTimeout,
        TextKey::ModSliderDelete,
        TextKey::ModSliderUnban,
        TextKey::ConfirmCancel,
        TextKey::ConfirmAction,
        TextKey::PaintToolTitle,
        TextKey::PaintToolSave,
        TextKey::BackupTitle,
        TextKey::BackupExport,
        TextKey::BackupImport,
        TextKey::StoreTitle,
        TextKey::StoreNoCheckoutWebos,
        TextKey::DevModeTitle,
        TextKey::SettingsLanguage,
        TextKey::LanguageName,
        TextKey::PointsBonusReady,
        TextKey::PollTitle,
        TextKey::PredictionTitle,
        TextKey::RaidIncoming,
        TextKey::RaidOutgoingCancelHint,
        TextKey::HintOkSelect,
        TextKey::HintBackClose,
        TextKey::HintRedChat,
        TextKey::HintGreenQuality,
        TextKey::HintYellowEmotes,
        TextKey::HintBlueFollow,
        TextKey::HintExitQuit,
    ];
}

pub fn tr(lang: Lang, key: TextKey) -> &'static str {
    match (lang, key) {
        // Navigation
        (Lang::En, TextKey::NavHome) => "Home",
        (Lang::Ru, TextKey::NavHome) => "Главная",
        (Lang::En, TextKey::NavFollowing) => "Following",
        (Lang::Ru, TextKey::NavFollowing) => "Отслеживаемое",
        (Lang::En, TextKey::NavBrowse) => "Browse",
        (Lang::Ru, TextKey::NavBrowse) => "Обзор",
        (Lang::En, TextKey::NavSearch) => "Search",
        (Lang::Ru, TextKey::NavSearch) => "Поиск",
        (Lang::En, TextKey::NavPlayer) => "Player",
        (Lang::Ru, TextKey::NavPlayer) => "Плеер",
        (Lang::En, TextKey::NavSettings) => "Settings",
        (Lang::Ru, TextKey::NavSettings) => "Настройки",

        // Discovery
        (Lang::En, TextKey::HomeTitle) => "Top Live Channels",
        (Lang::Ru, TextKey::HomeTitle) => "Популярные трансляции",
        (Lang::En, TextKey::FollowingTitle) => "Followed Channels",
        (Lang::Ru, TextKey::FollowingTitle) => "Отслеживаемые каналы",
        (Lang::En, TextKey::FollowingEmpty) => "Sign in to see followed channels",
        (Lang::Ru, TextKey::FollowingEmpty) => "Войдите, чтобы увидеть отслеживаемые каналы",
        (Lang::En, TextKey::BrowseTitle) => "Browse Twitch",
        (Lang::Ru, TextKey::BrowseTitle) => "Обзор Twitch",
        (Lang::En, TextKey::BrowseCategories) => "Categories",
        (Lang::Ru, TextKey::BrowseCategories) => "Категории",
        (Lang::En, TextKey::BrowseLiveStreams) => "Live Streams",
        (Lang::Ru, TextKey::BrowseLiveStreams) => "Прямые эфиры",
        (Lang::En, TextKey::SearchTitle) => "Search",
        (Lang::Ru, TextKey::SearchTitle) => "Поиск",
        (Lang::En, TextKey::SearchPlaceholder) => "Channel or category...",
        (Lang::Ru, TextKey::SearchPlaceholder) => "Канал или категория...",
        (Lang::En, TextKey::SearchNoResults) => "No results found",
        (Lang::Ru, TextKey::SearchNoResults) => "Ничего не найдено",
        (Lang::En, TextKey::ViewersSuffix) => "viewers",
        (Lang::Ru, TextKey::ViewersSuffix) => "зрителей",
        (Lang::En, TextKey::LiveBadge) => "LIVE",
        (Lang::Ru, TextKey::LiveBadge) => "ЭФИР",
        (Lang::En, TextKey::VodBadge) => "VOD",
        (Lang::Ru, TextKey::VodBadge) => "ЗАПИСЬ",
        (Lang::En, TextKey::ClipBadge) => "CLIP",
        (Lang::Ru, TextKey::ClipBadge) => "КЛИП",

        // Auth
        (Lang::En, TextKey::AuthAnonymous) => "Anonymous Mode",
        (Lang::Ru, TextKey::AuthAnonymous) => "Анонимный режим",
        (Lang::En, TextKey::AuthSignIn) => "Sign in with Twitch",
        (Lang::Ru, TextKey::AuthSignIn) => "Войти через Twitch",
        (Lang::En, TextKey::AuthSignOut) => "Sign out",
        (Lang::Ru, TextKey::AuthSignOut) => "Выйти",
        (Lang::En, TextKey::AuthScanQr) => "Scan QR code on your phone",
        (Lang::Ru, TextKey::AuthScanQr) => "Отсканируйте QR-код на телефоне",
        (Lang::En, TextKey::AuthEnterCode) => "Activation code",
        (Lang::Ru, TextKey::AuthEnterCode) => "Код активации",
        (Lang::En, TextKey::AuthAwaitingApproval) => "Waiting for approval...",
        (Lang::Ru, TextKey::AuthAwaitingApproval) => "Ожидание подтверждения...",
        (Lang::En, TextKey::AuthSignedInAs) => "Signed in as",
        (Lang::Ru, TextKey::AuthSignedInAs) => "Вход выполнен как",
        (Lang::En, TextKey::AuthSessionExpired) => "Session expired. Please sign in again.",
        (Lang::Ru, TextKey::AuthSessionExpired) => "Сессия истекла. Войдите снова.",
        (Lang::En, TextKey::AuthSessionRotatedLost) => {
            "Session token was invalidated. Sign in again."
        }
        (Lang::Ru, TextKey::AuthSessionRotatedLost) => "Токен сессии устарел. Войдите снова.",
        (Lang::En, TextKey::AuthOfflineRetained) => "Offline — keeping saved session",
        (Lang::Ru, TextKey::AuthOfflineRetained) => "Нет сети — сессия сохранена",
        (Lang::En, TextKey::AuthStepUpModScopes) => "Enable Moderation & Broadcaster Scopes",
        (Lang::Ru, TextKey::AuthStepUpModScopes) => "Включить права модерации и стримера",
        (Lang::En, TextKey::AuthClientIdLabel) => "Public App Client-ID",
        (Lang::Ru, TextKey::AuthClientIdLabel) => "Публичный Client-ID приложения",

        // Playback
        (Lang::En, TextKey::PlaybackLoading) => "Loading stream...",
        (Lang::Ru, TextKey::PlaybackLoading) => "Загрузка потока...",
        (Lang::En, TextKey::PlaybackBuffering) => "Buffering...",
        (Lang::Ru, TextKey::PlaybackBuffering) => "Буферизация...",
        (Lang::En, TextKey::PlaybackPlaying) => "Playing",
        (Lang::Ru, TextKey::PlaybackPlaying) => "Воспроизведение",
        (Lang::En, TextKey::PlaybackPaused) => "Paused",
        (Lang::Ru, TextKey::PlaybackPaused) => "Пауза",
        (Lang::En, TextKey::PlaybackRebuffering) => "Rebuffering...",
        (Lang::Ru, TextKey::PlaybackRebuffering) => "Повторная буферизация...",
        (Lang::En, TextKey::PlaybackRecovering) => "Recovering playback...",
        (Lang::Ru, TextKey::PlaybackRecovering) => "Восстановление воспроизведения...",
        (Lang::En, TextKey::PlaybackOffline) => "Channel is offline",
        (Lang::Ru, TextKey::PlaybackOffline) => "Канал не в сети",
        (Lang::En, TextKey::PlaybackError) => "Playback error",
        (Lang::Ru, TextKey::PlaybackError) => "Ошибка воспроизведения",
        (Lang::En, TextKey::PlaybackAdBreak) => "Commercial break in progress",
        (Lang::Ru, TextKey::PlaybackAdBreak) => "Идёт рекламная пауза",
        (Lang::En, TextKey::PlaybackAudioOnly) => "Audio Only",
        (Lang::Ru, TextKey::PlaybackAudioOnly) => "Только аудио",
        (Lang::En, TextKey::PlaybackQualityAuto) => "Auto",
        (Lang::Ru, TextKey::PlaybackQualityAuto) => "Авто",
        (Lang::En, TextKey::PlaybackQualityTitle) => "Video Quality",
        (Lang::Ru, TextKey::PlaybackQualityTitle) => "Качество видео",
        (Lang::En, TextKey::PlaybackSubtitles) => "Subtitles",
        (Lang::Ru, TextKey::PlaybackSubtitles) => "Субтитры",
        (Lang::En, TextKey::PlaybackStats) => "Video Stats",
        (Lang::Ru, TextKey::PlaybackStats) => "Статистика видео",

        // Chat & 7TV
        (Lang::En, TextKey::ChatTitle) => "Stream Chat",
        (Lang::Ru, TextKey::ChatTitle) => "Чат трансляции",
        (Lang::En, TextKey::ChatSendPlaceholder) => "Send a message...",
        (Lang::Ru, TextKey::ChatSendPlaceholder) => "Написать сообщение...",
        (Lang::En, TextKey::ChatReadOnlyAnon) => "Read-only chat (anonymous)",
        (Lang::Ru, TextKey::ChatReadOnlyAnon) => "Чат только для чтения (анонимно)",
        (Lang::En, TextKey::ChatPausedScroll) => "Chat paused due to scroll",
        (Lang::Ru, TextKey::ChatPausedScroll) => "Чат на паузе при прокрутке",
        (Lang::En, TextKey::ChatEmotes) => "Emotes",
        (Lang::Ru, TextKey::ChatEmotes) => "Эмоуты",
        (Lang::En, TextKey::ChatHighlights) => "Highlights",
        (Lang::Ru, TextKey::ChatHighlights) => "Подсветки",
        (Lang::En, TextKey::ChatVodReplay) => "VOD Chat Replay",
        (Lang::Ru, TextKey::ChatVodReplay) => "Повтор чата записи",

        // Moderation
        (Lang::En, TextKey::UserCardTitle) => "User Card",
        (Lang::Ru, TextKey::UserCardTitle) => "Карточка пользователя",
        (Lang::En, TextKey::UserCardMessages) => "Messages",
        (Lang::Ru, TextKey::UserCardMessages) => "Сообщения",
        (Lang::En, TextKey::UserCardWarnings) => "Warnings",
        (Lang::Ru, TextKey::UserCardWarnings) => "Предупреждения",
        (Lang::En, TextKey::UserCardTimeouts) => "Timeouts",
        (Lang::Ru, TextKey::UserCardTimeouts) => "Таймауты",
        (Lang::En, TextKey::UserCardBans) => "Bans",
        (Lang::Ru, TextKey::UserCardBans) => "Баны",
        (Lang::En, TextKey::UserCardComments) => "Mod Comments",
        (Lang::Ru, TextKey::UserCardComments) => "Заметки модераторов",
        (Lang::En, TextKey::ModLogsTitle) => "Moderation Logs",
        (Lang::Ru, TextKey::ModLogsTitle) => "Журнал модерации",
        (Lang::En, TextKey::ModLogsMissingScopes) => "Degraded: missing moderation scopes",
        (Lang::Ru, TextKey::ModLogsMissingScopes) => "Недостаточно прав для журнала модерации",
        (Lang::En, TextKey::ModLogsAckRisks) => "I understand logs may show unfiltered content",
        (Lang::Ru, TextKey::ModLogsAckRisks) => {
            "Я понимаю, что журнал может содержать нефильтрованный текст"
        }
        (Lang::En, TextKey::ModSliderBan) => "Permanent Ban",
        (Lang::Ru, TextKey::ModSliderBan) => "Постоянный бан",
        (Lang::En, TextKey::ModSliderTimeout) => "Timeout",
        (Lang::Ru, TextKey::ModSliderTimeout) => "Таймаут",
        (Lang::En, TextKey::ModSliderDelete) => "Delete Message",
        (Lang::Ru, TextKey::ModSliderDelete) => "Удалить сообщение",
        (Lang::En, TextKey::ModSliderUnban) => "Unban",
        (Lang::Ru, TextKey::ModSliderUnban) => "Разбанить",
        (Lang::En, TextKey::ConfirmCancel) => "Cancel",
        (Lang::Ru, TextKey::ConfirmCancel) => "Отмена",
        (Lang::En, TextKey::ConfirmAction) => "Confirm",
        (Lang::Ru, TextKey::ConfirmAction) => "Подтвердить",

        // Paints / Backup / Store / DevMode / Language
        (Lang::En, TextKey::PaintToolTitle) => "Paint Tool",
        (Lang::Ru, TextKey::PaintToolTitle) => "Редактор градиентов",
        (Lang::En, TextKey::PaintToolSave) => "Save Paint",
        (Lang::Ru, TextKey::PaintToolSave) => "Сохранить градиент",
        (Lang::En, TextKey::BackupTitle) => "Settings Backup",
        (Lang::Ru, TextKey::BackupTitle) => "Резервная копия настроек",
        (Lang::En, TextKey::BackupExport) => "Export Settings",
        (Lang::Ru, TextKey::BackupExport) => "Экспорт настроек",
        (Lang::En, TextKey::BackupImport) => "Import Settings",
        (Lang::Ru, TextKey::BackupImport) => "Импорт настроек",
        (Lang::En, TextKey::StoreTitle) => "7TV Store & Profile",
        (Lang::Ru, TextKey::StoreTitle) => "Магазин и профиль 7TV",
        (Lang::En, TextKey::StoreNoCheckoutWebos) => {
            "Checkout unavailable on TV. Scan QR to open 7tv.app/store."
        }
        (Lang::Ru, TextKey::StoreNoCheckoutWebos) => {
            "Оплата недоступна на ТВ. Отсканируйте QR для 7tv.app/store."
        }
        (Lang::En, TextKey::DevModeTitle) => "Local Pairing & DevMode",
        (Lang::Ru, TextKey::DevModeTitle) => "Локальное сопряжение и отладка",
        (Lang::En, TextKey::SettingsLanguage) => "Language",
        (Lang::Ru, TextKey::SettingsLanguage) => "Язык интерфейса",
        (Lang::En, TextKey::LanguageName) => "English",
        (Lang::Ru, TextKey::LanguageName) => "Русский",

        // Overlays
        (Lang::En, TextKey::PointsBonusReady) => "Claim bonus points",
        (Lang::Ru, TextKey::PointsBonusReady) => "Получить бонусные баллы",
        (Lang::En, TextKey::PollTitle) => "Active Poll",
        (Lang::Ru, TextKey::PollTitle) => "Активный опрос",
        (Lang::En, TextKey::PredictionTitle) => "Prediction",
        (Lang::Ru, TextKey::PredictionTitle) => "Ставка прогноза",
        (Lang::En, TextKey::RaidIncoming) => "Incoming raid",
        (Lang::Ru, TextKey::RaidIncoming) => "Входящий рейд",
        (Lang::En, TextKey::RaidOutgoingCancelHint) => "Press Back to cancel raid",
        (Lang::Ru, TextKey::RaidOutgoingCancelHint) => "Нажмите Назад, чтобы отменить рейд",

        // Remote hints
        (Lang::En, TextKey::HintOkSelect) => "OK Select",
        (Lang::Ru, TextKey::HintOkSelect) => "ОК Выбор",
        (Lang::En, TextKey::HintBackClose) => "Back Close",
        (Lang::Ru, TextKey::HintBackClose) => "Назад Закрыть",
        (Lang::En, TextKey::HintRedChat) => "Red Chat",
        (Lang::Ru, TextKey::HintRedChat) => "Красная Чат",
        (Lang::En, TextKey::HintGreenQuality) => "Green Quality",
        (Lang::Ru, TextKey::HintGreenQuality) => "Зелёная Качество",
        (Lang::En, TextKey::HintYellowEmotes) => "Yellow Emotes",
        (Lang::Ru, TextKey::HintYellowEmotes) => "Жёлтая Эмоуты",
        (Lang::En, TextKey::HintBlueFollow) => "Blue Follow",
        (Lang::Ru, TextKey::HintBlueFollow) => "Синяя Отслеживать",
        (Lang::En, TextKey::HintExitQuit) => "EXIT Quit",
        (Lang::Ru, TextKey::HintExitQuit) => "ВЫХОД Закрыть",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_cyrillic(s: &str) -> bool {
        s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
    }

    #[test]
    fn all_keys_have_non_empty_en_and_cyrillic_ru() {
        for &key in TextKey::ALL {
            let en = tr(Lang::En, key);
            let ru = tr(Lang::Ru, key);
            assert!(!en.trim().is_empty(), "empty EN for {key:?}");
            assert!(!ru.trim().is_empty(), "empty RU for {key:?}");
            assert!(
                has_cyrillic(ru),
                "RU string for {key:?} lacks Cyrillic characters: {ru:?}"
            );
        }
    }

    #[test]
    fn lang_helpers_work() {
        assert_eq!(Lang::default(), Lang::En);
        assert_eq!(Lang::En.code(), "en");
        assert_eq!(Lang::Ru.code(), "ru");
        assert_eq!(Lang::En.toggle(), Lang::Ru);
        assert_eq!(Lang::Ru.toggle(), Lang::En);
        assert_eq!(Lang::from_code("RU"), Lang::Ru);
        assert_eq!(Lang::from_code("en"), Lang::En);
        assert_eq!(Lang::from_code("unknown"), Lang::En);
    }
}
