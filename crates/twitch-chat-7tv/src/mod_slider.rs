#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRole {
    Viewer,
    Moderator,
    Broadcaster,
}

pub fn can_moderate(actor: ChatRole, target: ChatRole) -> bool {
    match (actor, target) {
        (_, ChatRole::Broadcaster) => false,
        (ChatRole::Broadcaster, _) => true,
        (ChatRole::Moderator, ChatRole::Viewer) => true,
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModSliderDecision {
    Unban,
    None,
    Delete,
    Timeout { secs: u32 },
    BanPermanent,
}

pub fn eval_mod_slider(pos: f64, is_actor: bool) -> ModSliderDecision {
    let raw = if is_actor { pos.max(0.0) } else { pos };
    let p = raw.clamp(-60.0, 300.0);
    if p < -40.0 && !is_actor {
        ModSliderDecision::Unban
    } else if p < 40.0 {
        ModSliderDecision::None
    } else if p < 80.0 {
        ModSliderDecision::Delete
    } else if p < 300.0 && !is_actor {
        let ratio = (p + 0.25 * 300.0 - 80.0) / (1.25 * 300.0 - 80.0);
        let secs = (ratio.powi(10) * 1_209_600.0).round() as u32;
        ModSliderDecision::Timeout { secs: secs.max(1) }
    } else if !is_actor {
        ModSliderDecision::BanPermanent
    } else {
        ModSliderDecision::None
    }
}

pub fn format_ban_duration(mut total_secs: u32) -> String {
    if total_secs == 0 {
        return "0s".to_owned();
    }
    let d = total_secs / 86_400;
    total_secs %= 86_400;
    let h = total_secs / 3_600;
    total_secs %= 3_600;
    let m = total_secs / 60;
    let s = total_secs % 60;
    let mut out = String::new();
    if d > 0 {
        out.push_str(&format!("{d}d"));
    }
    if h > 0 {
        out.push_str(&format!("{h}h"));
    }
    if m > 0 {
        out.push_str(&format!("{m}m"));
    }
    if s > 0 {
        out.push_str(&format!("{s}s"));
    }
    out
}
