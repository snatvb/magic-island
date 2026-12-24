use chrono::{DateTime, TimeDelta, Utc};
use magic_island_domain::limits::LimitKind;
use magic_island_island::LimitBar;

use crate::ring::shown_left;

pub fn left_label(bar: &LimitBar) -> String {
    format!("{} left", left_percent(bar))
}

pub fn left_percent(bar: &LimitBar) -> String {
    format!("{}%", shown_left(100.0 - bar.remaining_percent))
}

pub fn reset_label(bar: &LimitBar, now: DateTime<Utc>) -> String {
    match bar.resets_at {
        Some(resets_at) => format_reset(resets_at - now),
        None => "idle".to_string(),
    }
}

pub fn limit_label(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5h".to_string(),
        LimitKind::SevenDay => "7d".to_string(),
        LimitKind::FiveHourModel(model) => format!("{} 5h", capitalised(model)),
        LimitKind::SevenDayModel(model) => format!("{} 7d", capitalised(model)),
        LimitKind::Month => "30d".to_string(),
        LimitKind::MonthPool(pool) => format!("{} 30d", capitalised(pool)),
    }
}

pub fn capitalised(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

pub fn bar_kind(kind: &LimitKind) -> i32 {
    match kind {
        LimitKind::FiveHour | LimitKind::FiveHourModel(_) => 0,
        LimitKind::SevenDay => 1,
        LimitKind::SevenDayModel(_) => 2,
        LimitKind::Month | LimitKind::MonthPool(_) => 3,
    }
}

pub fn format_reset(left: TimeDelta) -> String {
    if left <= TimeDelta::zero() {
        return "now".to_string();
    }
    let seconds = left.num_seconds();
    if seconds < 3600 {
        let started_minutes = (left.num_milliseconds() + 59_999) / 60_000;
        return format!("{started_minutes}m");
    }
    let hours = seconds / 3600;
    if hours < 24 {
        return format!("{hours}h {}m", (seconds % 3600) / 60);
    }
    format!("{}d {}h", hours / 24, hours % 24)
}
