use chrono::{DateTime, Utc};
use magic_island_core::island::LimitBar;
use slint::SharedString;

use super::limit_name::limit_name;
use super::{UsageHandle, model, state};
use crate::UsageLimit;
use crate::bridge::{LOW_LEFT, bar_kind, format_reset, shown_left};

pub fn push_limits(handle: &UsageHandle, bars: &[LimitBar], now: DateTime<Utc>) {
    let mut shared = handle.lock().unwrap();
    shared.limits = limit_rows(bars, now);
    if let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) {
        state(&window).set_limits(model(shared.limits.clone()));
    }
}

fn limit_rows(bars: &[LimitBar], now: DateTime<Utc>) -> Vec<UsageLimit> {
    bars.iter()
        .map(|bar| {
            let name = limit_name(&bar.kind);
            let resets = format_reset(bar.resets_at - now);
            let left = shown_left(100.0 - bar.remaining_percent);
            let refill = format!("+{} % in {resets}", 100.0 - left);
            UsageLimit {
                name: SharedString::from(name.as_str()),
                resets: SharedString::from(resets.as_str()),
                left_line: SharedString::from(format!("{left} % left · {refill}").as_str()),
                remaining: bar.remaining_percent as f32,
                time_left: bar.time_left_percent as f32,
                kind: bar_kind(&bar.kind),
                low: left <= LOW_LEFT,
            }
        })
        .collect()
}
