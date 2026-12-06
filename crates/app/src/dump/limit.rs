use std::fmt::Write as _;

use chrono::SecondsFormat;
use magic_island_core::island::{IslandSnapshot, LimitBar, LimitRing};
use magic_island_core::limits::{LimitKind, PaceVerdict};

fn kind_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "five-hour".to_string(),
        LimitKind::SevenDay => "seven-day".to_string(),
        LimitKind::SevenDayModel(model) => format!("seven-day:{model}"),
        LimitKind::Month => "month".to_string(),
    }
}

pub(super) fn render_bars(text: &mut String, snapshot: &IslandSnapshot) {
    for bar in &snapshot.bars {
        render_bar(text, bar);
    }
}

fn render_bar(text: &mut String, bar: &LimitBar) {
    let _ = writeln!(
        text,
        "bar {} remaining={:.1} time_left={:.1} pace={} resets={}",
        kind_name(&bar.kind),
        bar.remaining_percent,
        bar.time_left_percent,
        verdict_name(&bar.verdict),
        bar.resets_at.to_rfc3339_opts(SecondsFormat::Secs, true),
    );
}

fn verdict_name(verdict: &PaceVerdict) -> &'static str {
    match verdict {
        PaceVerdict::Ahead => "ahead",
        PaceVerdict::OnTrack => "on-track",
        PaceVerdict::Under => "under",
    }
}

pub(super) fn render_ring(text: &mut String, ring: &LimitRing) {
    let _ = writeln!(
        text,
        "ring {} used={:.1}",
        kind_name(&ring.kind),
        ring.used_percent
    );
}

pub(super) fn side_line(ring: Option<&LimitRing>) -> String {
    match ring {
        Some(ring) => format!("{} used={:.1}", kind_name(&ring.kind), ring.used_percent),
        None => "-".to_string(),
    }
}
