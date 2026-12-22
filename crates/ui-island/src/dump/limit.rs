use std::fmt::Write as _;

use chrono::SecondsFormat;
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, LimitBar, LimitGroup, LimitRing};
use magic_island_settings::{LimitRingMode, OuterRing};

fn kind_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "five-hour".to_string(),
        LimitKind::SevenDay => "seven-day".to_string(),
        LimitKind::FiveHourModel(model) => format!("five-hour:{model}"),
        LimitKind::SevenDayModel(model) => format!("seven-day:{model}"),
        LimitKind::Month => "month".to_string(),
        LimitKind::MonthPool(pool) => format!("month:{pool}"),
    }
}

pub(super) fn render_bars(text: &mut String, groups: &[LimitGroup]) {
    for group in groups {
        for bar in group.plan_bars() {
            render_bar(text, bar);
        }
        if let Some(problem) = &group.problem {
            render_problem(text, group.provider, problem);
        }
    }
}

fn render_problem(text: &mut String, provider: Provider, problem: &str) {
    let _ = writeln!(text, "limits problem {}: {problem}", provider.key());
}

fn render_bar(text: &mut String, bar: &LimitBar) {
    let _ = writeln!(
        text,
        "bar {} remaining={:.1} time_left={:.1} pace={} resets={}",
        kind_name(&bar.kind),
        bar.remaining_percent,
        bar.time_left_percent,
        verdict_name(&bar.verdict),
        bar.resets_at.map_or_else(
            || "idle".to_string(),
            |resets_at| resets_at.to_rfc3339_opts(SecondsFormat::Secs, true)
        ),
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use magic_island_domain::session::Provider;

    fn bar(kind: LimitKind, remaining: f64, time_left: f64, verdict: PaceVerdict) -> LimitBar {
        LimitBar {
            kind,
            remaining_percent: remaining,
            time_left_percent: time_left,
            verdict,
            resets_at: Some(
                DateTime::parse_from_rfc3339("2026-11-25T10:00:00Z")
                    .expect("valid timestamp")
                    .with_timezone(&Utc),
            ),
        }
    }

    #[test]
    fn bars_render_kind_remaining_time_left_pace_and_reset() {
        let mut text = String::new();
        let bars = vec![
            bar(LimitKind::FiveHour, 40.0, 60.0, PaceVerdict::Under),
            bar(LimitKind::SevenDay, 70.0, 50.0, PaceVerdict::Ahead),
            bar(
                LimitKind::SevenDayModel("opus".to_string()),
                20.0,
                50.0,
                PaceVerdict::OnTrack,
            ),
        ];
        render_bars(&mut text, &[LimitGroup::new(Provider::Claude, bars)]);
        assert!(
            text.contains("bar five-hour remaining=40.0 time_left=60.0 pace=under resets=2026-11-25T10:00:00Z\n"),
            "{text}"
        );
        assert!(
            text.contains("bar seven-day remaining=70.0 time_left=50.0 pace=ahead resets=2026-11-25T10:00:00Z\n"),
            "{text}"
        );
        assert!(!text.contains("bar seven-day:opus"), "{text}");
    }

    #[test]
    fn a_failed_read_prints_its_problem_after_the_bars() {
        let mut text = String::new();
        let mut failing = LimitGroup::new(
            Provider::Codex,
            vec![bar(LimitKind::Month, 70.0, 60.0, PaceVerdict::OnTrack)],
        );
        failing.problem = Some("codex gave no usage answer in time".to_string());
        render_bars(&mut text, &[failing]);
        assert!(
            text.lines()
                .any(|line| line == "limits problem codex: codex gave no usage answer in time"),
            "{text}"
        );
    }
}
