use std::fmt::Write as _;

use chrono::SecondsFormat;
use magic_island_core::island::{IslandSnapshot, LimitBar, LimitRing};
use magic_island_core::limits::{LimitKind, PaceVerdict};
use magic_island_core::settings::{LimitRingMode, OuterRing};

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

fn render_ring(text: &mut String, ring: &LimitRing) {
    let _ = writeln!(
        text,
        "ring {} used={:.1}",
        kind_name(&ring.kind),
        ring.used_percent
    );
}

fn side_line(ring: Option<&LimitRing>) -> String {
    match ring {
        Some(ring) => format!("{} used={:.1}", kind_name(&ring.kind), ring.used_percent),
        None => "-".to_string(),
    }
}

pub(super) fn render_rings(
    text: &mut String,
    snapshot: &IslandSnapshot,
    mode: LimitRingMode,
    outer: OuterRing,
) {
    let rings = &snapshot.rings;
    match mode {
        LimitRingMode::Off => {
            let _ = writeln!(text, "ring -");
        }
        LimitRingMode::Both => {
            let (outer_side, inner_side) = match outer {
                OuterRing::FiveHour => (rings.five_hour.as_ref(), rings.week.as_ref()),
                OuterRing::Week => (rings.week.as_ref(), rings.five_hour.as_ref()),
            };
            if outer_side.is_none() && inner_side.is_none() {
                let _ = writeln!(text, "ring -");
            } else {
                let _ = writeln!(
                    text,
                    "ring outer={} inner={}",
                    side_line(outer_side),
                    side_line(inner_side)
                );
            }
        }
        LimitRingMode::FiveHour => render_single(text, rings.five_hour.as_ref()),
        LimitRingMode::Week => render_single(text, rings.week.as_ref()),
        LimitRingMode::Fuller => render_single(text, rings.fuller.as_ref()),
    }
}

fn render_single(text: &mut String, side: Option<&LimitRing>) {
    match side {
        Some(ring) => render_ring(text, ring),
        None => {
            let _ = writeln!(text, "ring -");
        }
    }
}
