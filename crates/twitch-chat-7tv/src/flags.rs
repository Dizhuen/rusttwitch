pub mod emote_set_flags {
    pub const IMMUTABLE: u32 = 1 << 0;
    pub const PRIVILEGED: u32 = 1 << 1;
    pub const PERSONAL: u32 = 1 << 2;
    pub const COMMERCIAL: u32 = 1 << 3;
}

pub mod active_emote_flags {
    pub const ZERO_WIDTH: u32 = 1 << 0;
    pub const PENDING: u32 = 1 << 8;
    pub const OVERRIDE_TWITCH_GLOBAL: u32 = 1 << 16;
    pub const OVERRIDE_TWITCH_SUBSCRIBER: u32 = 1 << 17;
    pub const OVERRIDE_BETTERTTV: u32 = 1 << 18;
    pub const OVERRIDE_FRANKERFACEZ: u32 = 1 << 19;
}

pub mod emote_model_flags {
    pub const ZERO_WIDTH: u32 = 1 << 8;
}

/// Canonical duplicate-bypass character (`Constant.ts:22`, `ChatSpam.vue:88,93`).
pub const UNICODE_TAG_0: char = '\u{034F}';

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ProviderPriority {
    BttvGlobal = 0,
    FfzGlobal = 1,
    SevenTvGlobal = 2,
    Bttv = 3,
    Ffz = 4,
    SevenTv = 5,
    Twitch = 6,
}

pub fn normalize_is_zero_width(active_flags: u32, model_flags: u32) -> bool {
    (active_flags & active_emote_flags::ZERO_WIDTH != 0)
        || (model_flags & emote_model_flags::ZERO_WIDTH != 0)
}
