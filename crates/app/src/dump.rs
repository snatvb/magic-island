use std::collections::BTreeSet;
use std::fmt::Write as _;

use chrono::{DateTime, SecondsFormat, Utc};

use agent_island_core::island::{
    Collapsed, IslandSnapshot, LimitBar, LimitRing, SessionRow, Share,
};
use agent_island_core::limits::{LimitKind, PaceVerdict};
use agent_island_core::money::format_usd;
use agent_island_core::settings::{Choice, LimitRingMode, OuterRing, SpeedWindow};

use crate::bridge;

pub fn render_snapshot(
    snapshot: &IslandSnapshot,
    mode: LimitRingMode,
    outer: OuterRing,
    island_window: SpeedWindow,
) -> String {
    let mut text = String::new();
    match &snapshot.collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        } => {
            let providers = providers
                .iter()
                .map(|provider| bridge::provider_key(*provider))
                .collect::<Vec<&str>>()
                .join(",");
            let _ = writeln!(
                text,
                "collapsed running {providers} count={count} total={}",
                format_usd(*total_usd)
            );
        }
        Collapsed::Idle { today_usd } => {
            let _ = writeln!(text, "collapsed idle today={}", format_usd(*today_usd));
        }
    }
    for row in &snapshot.rows {
        render_row(&mut text, "row", row);
        for child in &row.children {
            render_row(&mut text, "  sub", child);
        }
    }
    let _ = writeln!(text, "hidden {}", snapshot.hidden_rows);
    for bar in &snapshot.bars {
        render_bar(&mut text, bar);
    }
    render_rings(&mut text, snapshot, mode, outer);
    let _ = writeln!(
        text,
        "tps {} window={} combined={}",
        snapshot
            .live_tokens_per_second
            .map_or_else(|| "-".to_string(), |speed| format!("{speed:.1}")),
        island_window.word(),
        snapshot
            .combined
            .map_or_else(|| "-".to_string(), |speed| format!("{speed:.1}")),
    );
    let _ = writeln!(text, "today {}", format_usd(snapshot.today_usd));
    let _ = writeln!(text, "week {}", format_usd(snapshot.week_usd));
    match snapshot.month_usd {
        Some(usd) => {
            let _ = writeln!(text, "month {}", format_usd(usd));
        }
        None => {
            let _ = writeln!(text, "month {}", bridge::UNKNOWN_TOTAL);
        }
    }
    let _ = writeln!(text, "models {}", join_shares(&snapshot.week_models));
    let _ = writeln!(text, "agents {}", join_shares(&snapshot.week_agents));
    let _ = writeln!(
        text,
        "model_tokens {}",
        join_token_shares(&snapshot.week_models)
    );
    let _ = writeln!(
        text,
        "agent_tokens {}",
        join_token_shares(&snapshot.week_agents)
    );
    let _ = writeln!(text, "unpriced {}", join_models(&snapshot.unpriced_models));
    let _ = writeln!(text, "seen {}", join_models(&snapshot.models_seen));
    text
}

fn render_row(text: &mut String, label: &str, row: &SessionRow) {
    let state = if row.running_since.is_some() {
        "running"
    } else {
        "idle"
    };
    let model = if row.model.is_empty() {
        "-"
    } else {
        row.model.as_str()
    };
    let speed = row
        .tokens_per_second
        .map_or_else(String::new, |speed| format!(" tps={speed:.1}"));
    let _ = writeln!(
        text,
        "{label} {} {state} since={} last={} cost={} model={model} name={}{speed}",
        bridge::provider_key(row.provider),
        time_text(row.running_since),
        time_text(row.last_activity),
        format_usd(row.cost_usd),
        row.name,
    );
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

fn render_rings(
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

fn kind_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "five-hour".to_string(),
        LimitKind::SevenDay => "seven-day".to_string(),
        LimitKind::SevenDayModel(model) => format!("seven-day:{model}"),
    }
}

fn verdict_name(verdict: &PaceVerdict) -> &'static str {
    match verdict {
        PaceVerdict::Ahead => "ahead",
        PaceVerdict::OnTrack => "on-track",
        PaceVerdict::Under => "under",
    }
}

fn time_text(at: Option<DateTime<Utc>>) -> String {
    match at {
        Some(at) => at.to_rfc3339_opts(SecondsFormat::Secs, true),
        None => "-".to_string(),
    }
}

fn join_models(models: &BTreeSet<String>) -> String {
    if models.is_empty() {
        "-".to_string()
    } else {
        models
            .iter()
            .map(String::as_str)
            .collect::<Vec<&str>>()
            .join(",")
    }
}

fn join_shares(shares: &[Share]) -> String {
    let paid: Vec<&Share> = shares.iter().filter(|share| share.usd > 0.0).collect();
    if paid.is_empty() {
        return "-".to_string();
    }
    paid.iter()
        .map(|share| format!("{}={}", share.label, format_usd(share.usd)))
        .collect::<Vec<String>>()
        .join(",")
}

fn join_token_shares(shares: &[Share]) -> String {
    let mut counted: Vec<&Share> = shares.iter().filter(|share| share.tokens > 0).collect();
    if counted.is_empty() {
        return "-".to_string();
    }
    counted.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.label.cmp(&b.label)));
    counted
        .iter()
        .map(|share| format!("{}={}", share.label, bridge::token_amount(share.tokens)))
        .collect::<Vec<String>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_island_core::island::{LimitRings, SessionRow};
    use agent_island_core::session::Provider;
    use agent_island_core::settings::{LimitRingMode, OuterRing, SpeedWindow};
    use std::collections::BTreeSet;

    fn dump(snapshot: &IslandSnapshot) -> String {
        render_snapshot(
            snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            SpeedWindow::M1,
        )
    }

    fn dump_as(snapshot: &IslandSnapshot, mode: LimitRingMode, outer: OuterRing) -> String {
        render_snapshot(snapshot, mode, outer, SpeedWindow::M1)
    }

    fn dump_with_window(snapshot: &IslandSnapshot, island_window: SpeedWindow) -> String {
        render_snapshot(
            snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            island_window,
        )
    }

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn row(
        state_at: Option<&str>,
        last_at: Option<&str>,
        cost_usd: f64,
        model: &str,
        name: &str,
    ) -> SessionRow {
        SessionRow {
            id: name.to_string(),
            provider: Provider::Claude,
            name: name.to_string(),
            model: model.to_string(),
            cost_usd,
            tokens_per_second: None,
            running_since: state_at.map(utc),
            last_activity: last_at.map(utc),
            children: Vec::new(),
        }
    }

    fn base(rows: Vec<SessionRow>) -> IslandSnapshot {
        IslandSnapshot {
            collapsed: Collapsed::Idle { today_usd: 0.0 },
            live_tokens_per_second: None,
            combined: None,
            rows,
            hidden_rows: 0,
            bars: Vec::new(),
            model_bars: Vec::new(),
            rings: LimitRings::default(),
            today_usd: 0.0,
            week_usd: 0.0,
            month_usd: None,
            today_models: Vec::new(),
            today_agents: Vec::new(),
            week_models: Vec::new(),
            week_agents: Vec::new(),
            month_models: Vec::new(),
            month_agents: Vec::new(),
            unpriced_models: BTreeSet::new(),
            models_seen: BTreeSet::new(),
            reported_models: BTreeSet::new(),
        }
    }

    fn empty_snapshot() -> IslandSnapshot {
        base(Vec::new())
    }

    fn bar(
        kind: LimitKind,
        remaining: f64,
        time_left: f64,
        verdict: PaceVerdict,
        resets: &str,
    ) -> LimitBar {
        LimitBar {
            kind,
            remaining_percent: remaining,
            time_left_percent: time_left,
            verdict,
            resets_at: utc(resets),
        }
    }

    #[test]
    fn an_empty_snapshot_renders_the_idle_skeleton() {
        assert_eq!(
            dump(&empty_snapshot()),
            "collapsed idle today=$0.00\nhidden 0\nring -\ntps - window=60s combined=-\ntoday $0.00\nweek $0.00\nmonth —\nmodels -\nagents -\nmodel_tokens -\nagent_tokens -\nunpriced -\nseen -\n"
        );
    }

    #[test]
    fn a_running_collapse_and_row_render_their_values() {
        let mut snapshot = base(vec![row(
            Some("2026-11-25T06:05:00Z"),
            Some("2026-11-25T06:12:00Z"),
            4.50,
            "opus",
            "My thread",
        )]);
        snapshot.collapsed = Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 4.50,
            count: 1,
        };
        let text = dump(&snapshot);
        assert!(
            text.starts_with("collapsed running claude count=1 total=$4.50\nrow claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=My thread\n"),
            "{text}"
        );
    }

    #[test]
    fn an_idle_row_prints_dashes_for_missing_values() {
        let snapshot = base(vec![row(None, None, 0.0, "", "x")]);
        let text = dump(&snapshot);
        assert!(
            text.contains("row claude idle since=- last=- cost=$0.00 model=- name=x\n"),
            "{text}"
        );
    }

    #[test]
    fn a_child_prints_a_sub_line_under_its_row() {
        let mut child = row(
            Some("2026-11-25T06:09:00Z"),
            Some("2026-11-25T06:12:00Z"),
            2.50,
            "qwen3.8-flash-next",
            "qwen",
        );
        child.provider = Provider::OpenCode;
        let mut parent = row(
            Some("2026-11-25T06:05:00Z"),
            Some("2026-11-25T06:12:00Z"),
            4.50,
            "opus",
            "My thread",
        );
        parent.children = vec![child];
        let text = dump(&base(vec![parent]));
        assert!(
            text.contains(
                "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=My thread\n  sub opencode running since=2026-11-25T06:09:00Z last=2026-11-25T06:12:00Z cost=$2.50 model=qwen3.8-flash-next name=qwen\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn hidden_rows_report_their_count() {
        let mut snapshot = empty_snapshot();
        snapshot.hidden_rows = 3;
        assert!(dump(&snapshot).contains("hidden 3\n"));
    }

    #[test]
    fn bars_render_kind_remaining_time_left_pace_and_reset() {
        let mut snapshot = empty_snapshot();
        snapshot.bars = vec![
            bar(
                LimitKind::FiveHour,
                40.0,
                60.0,
                PaceVerdict::Under,
                "2026-11-25T10:00:00Z",
            ),
            bar(
                LimitKind::SevenDay,
                70.0,
                50.0,
                PaceVerdict::Ahead,
                "2026-11-25T10:00:00Z",
            ),
            bar(
                LimitKind::SevenDayModel("opus".to_string()),
                20.0,
                50.0,
                PaceVerdict::OnTrack,
                "2026-11-25T10:00:00Z",
            ),
        ];
        let text = dump(&snapshot);
        assert!(
            text.contains("bar five-hour remaining=40.0 time_left=60.0 pace=under resets=2026-11-25T10:00:00Z\n"),
            "{text}"
        );
        assert!(
            text.contains("bar seven-day remaining=70.0 time_left=50.0 pace=ahead resets=2026-11-25T10:00:00Z\n"),
            "{text}"
        );
        assert!(
            text.contains("bar seven-day:opus remaining=20.0 time_left=50.0 pace=on-track resets=2026-11-25T10:00:00Z\n"),
            "{text}"
        );
    }

    #[test]
    fn a_model_ring_renders_its_kind_and_usage() {
        let mut snapshot = empty_snapshot();
        snapshot.rings.fuller = Some(LimitRing {
            kind: LimitKind::SevenDayModel("opus".to_string()),
            used_percent: 82.5,
            time_left_percent: 100.0,
        });
        assert!(
            dump_as(&snapshot, LimitRingMode::Fuller, OuterRing::FiveHour)
                .contains("ring seven-day:opus used=82.5\n")
        );
    }

    #[test]
    fn both_mode_prints_the_outer_and_the_inner_side() {
        let mut snapshot = empty_snapshot();
        snapshot.rings = LimitRings {
            five_hour: Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 100.0,
            }),
            week: Some(LimitRing {
                kind: LimitKind::SevenDay,
                used_percent: 20.0,
                time_left_percent: 100.0,
            }),
            fuller: Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 100.0,
            }),
        };
        assert!(
            dump(&snapshot).contains("ring outer=five-hour used=60.0 inner=seven-day used=20.0\n")
        );
        assert!(
            dump_as(&snapshot, LimitRingMode::Both, OuterRing::Week)
                .contains("ring outer=seven-day used=20.0 inner=five-hour used=60.0\n")
        );
    }

    #[test]
    fn both_mode_prints_a_dash_for_the_unknown_side() {
        let mut snapshot = empty_snapshot();
        snapshot.rings.five_hour = Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        });
        snapshot.rings.fuller = Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        });
        assert!(
            dump(&snapshot).contains("ring outer=five-hour used=60.0 inner=-\n"),
            "{}",
            dump(&snapshot)
        );
    }

    #[test]
    fn a_single_mode_prints_only_its_own_window() {
        let mut snapshot = empty_snapshot();
        snapshot.rings = LimitRings {
            five_hour: Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 100.0,
            }),
            week: Some(LimitRing {
                kind: LimitKind::SevenDay,
                used_percent: 20.0,
                time_left_percent: 100.0,
            }),
            fuller: Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 100.0,
            }),
        };
        assert!(
            dump_as(&snapshot, LimitRingMode::FiveHour, OuterRing::Week)
                .contains("ring five-hour used=60.0\n")
        );
        let week_line = dump_as(&snapshot, LimitRingMode::Week, OuterRing::FiveHour);
        assert!(
            week_line.contains("ring seven-day used=20.0\n"),
            "{week_line}"
        );
        assert!(!week_line.contains("five-hour"), "{week_line}");
    }

    #[test]
    fn off_mode_prints_a_plain_dash_even_with_windows_known() {
        let mut snapshot = empty_snapshot();
        snapshot.rings.five_hour = Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        });
        snapshot.rings.week = Some(LimitRing {
            kind: LimitKind::SevenDay,
            used_percent: 20.0,
            time_left_percent: 100.0,
        });
        assert!(
            dump_as(&snapshot, LimitRingMode::Off, OuterRing::FiveHour).contains("ring -\n"),
            "{}",
            dump_as(&snapshot, LimitRingMode::Off, OuterRing::FiveHour)
        );
    }

    #[test]
    fn model_sets_join_in_set_order_and_dash_when_empty() {
        let mut snapshot = empty_snapshot();
        snapshot.unpriced_models = BTreeSet::from(["b".to_string(), "a".to_string()]);
        snapshot.models_seen = BTreeSet::from(["c".to_string()]);
        let text = dump(&snapshot);
        assert!(text.contains("unpriced a,b\n"), "{text}");
        assert!(text.contains("seen c\n"), "{text}");
    }

    #[test]
    fn shares_print_their_order_and_money_after_the_week_line() {
        let mut snapshot = empty_snapshot();
        snapshot.week_models = vec![
            Share {
                label: "opus".to_string(),
                usd: 6.0,
                tokens: 6_400_000,
            },
            Share {
                label: "sonnet".to_string(),
                usd: 1.0,
                tokens: 250_000,
            },
        ];
        snapshot.week_agents = vec![Share {
            label: "Claude".to_string(),
            usd: 7.0,
            tokens: 6_600_000,
        }];
        let text = dump(&snapshot);
        assert!(
            text.contains(
                "week $0.00\nmonth —\nmodels opus=$6.00,sonnet=$1.00\nagents Claude=$7.00\nmodel_tokens opus=6.4M,sonnet=250k\nagent_tokens Claude=6.6M\nunpriced -\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn token_share_lines_sort_by_tokens_and_leave_out_the_zero_token_shares() {
        let mut snapshot = empty_snapshot();
        snapshot.week_models = vec![
            Share {
                label: "opus".to_string(),
                usd: 9.0,
                tokens: 100,
            },
            Share {
                label: "sonnet".to_string(),
                usd: 1.0,
                tokens: 5_000,
            },
            Share {
                label: "free".to_string(),
                usd: 0.0,
                tokens: 0,
            },
        ];
        let text = dump(&snapshot);
        assert!(
            text.contains("model_tokens sonnet=5.0k,opus=100\n"),
            "{text}"
        );
        assert!(text.contains("agent_tokens -\n"), "{text}");
    }

    #[test]
    fn the_money_lines_leave_out_models_that_cost_nothing_while_the_token_lines_keep_them() {
        let mut snapshot = empty_snapshot();
        snapshot.week_models = vec![
            Share {
                label: "opus".to_string(),
                usd: 6.0,
                tokens: 1_000,
            },
            Share {
                label: "qwen".to_string(),
                usd: 0.0,
                tokens: 9_000,
            },
        ];
        snapshot.week_agents = vec![
            Share {
                label: "Claude".to_string(),
                usd: 6.0,
                tokens: 10_000,
            },
            Share {
                label: "OpenCode".to_string(),
                usd: 0.0,
                tokens: 1_000,
            },
        ];
        let text = dump(&snapshot);
        assert!(text.contains("models opus=$6.00\n"), "{text}");
        assert!(text.contains("agents Claude=$6.00\n"), "{text}");
        assert!(
            text.contains("model_tokens qwen=9.0k,opus=1.0k\n"),
            "{text}"
        );
        assert!(
            text.contains("agent_tokens Claude=10k,OpenCode=1.0k\n"),
            "{text}"
        );
    }

    #[test]
    fn the_month_line_shows_the_ledger_sum_or_a_dash() {
        let mut known = empty_snapshot();
        known.month_usd = Some(12345.674);
        known.month_models = vec![Share {
            label: "opus".to_string(),
            usd: 12345.674,
            tokens: 1_000_000,
        }];
        known.month_agents = vec![Share {
            label: "Claude".to_string(),
            usd: 12345.674,
            tokens: 1_000_000,
        }];
        let text = dump(&known);
        assert!(
            text.contains("week $0.00\nmonth $12345.67\nmodels -\n"),
            "{text}"
        );
        let mut unknown = empty_snapshot();
        unknown.month_models = vec![Share {
            label: "opus".to_string(),
            usd: 3.0,
            tokens: 1,
        }];
        let text = dump(&unknown);
        assert!(text.contains("week $0.00\nmonth —\n"), "{text}");
    }

    #[test]
    fn the_month_line_follows_the_week_line_in_the_documented_order() {
        let mut snapshot = empty_snapshot();
        snapshot.today_usd = 4.50;
        snapshot.week_usd = 6.50;
        snapshot.month_usd = Some(40.0);
        let text = dump(&snapshot);
        assert!(
            text.contains("today $4.50\nweek $6.50\nmonth $40.00\nmodels -\n"),
            "{text}"
        );
    }

    #[test]
    fn the_tps_line_sits_between_the_ring_and_the_today_lines() {
        let mut snapshot = empty_snapshot();
        snapshot.live_tokens_per_second = Some(240.5);
        assert!(
            dump(&snapshot).contains("ring -\ntps 240.5 window=60s combined=-\ntoday $0.00\n"),
            "{}",
            dump(&snapshot)
        );
        snapshot.live_tokens_per_second = None;
        assert!(
            dump(&snapshot).contains("ring -\ntps - window=60s combined=-\ntoday $0.00\n"),
            "{}",
            dump(&snapshot)
        );
    }

    #[test]
    fn the_tps_line_names_the_window_the_speed_was_measured_over() {
        let mut snapshot = empty_snapshot();
        snapshot.live_tokens_per_second = Some(10.0);
        for (word, window) in [
            ("15s", SpeedWindow::S15),
            ("30s", SpeedWindow::S30),
            ("60s", SpeedWindow::M1),
            ("2m", SpeedWindow::M2),
            ("5m", SpeedWindow::M5),
        ] {
            assert!(
                dump_with_window(&snapshot, window)
                    .contains(&format!("tps 10.0 window={word} combined=-\n")),
                "{word}: {}",
                dump_with_window(&snapshot, window)
            );
        }
    }

    #[test]
    fn the_tps_line_carries_the_combined_sum_and_a_dash_when_there_is_none() {
        let mut snapshot = empty_snapshot();
        snapshot.live_tokens_per_second = Some(20.0);
        snapshot.combined = Some(30.5);
        let text = dump(&snapshot);
        assert!(
            text.contains("tps 20.0 window=60s combined=30.5\n"),
            "{text}"
        );
        snapshot.combined = None;
        let text = dump(&snapshot);
        assert!(text.contains("tps 20.0 window=60s combined=-\n"), "{text}");
    }

    #[test]
    fn rows_and_subs_carry_their_speed_after_the_name_and_dashes_omit_it() {
        let mut parent = row(
            Some("2026-11-25T06:05:00Z"),
            Some("2026-11-25T06:12:00Z"),
            4.50,
            "opus",
            "My thread",
        );
        parent.tokens_per_second = Some(98.5);
        let mut child = row(
            Some("2026-11-25T06:09:00Z"),
            Some("2026-11-25T06:12:00Z"),
            2.50,
            "qwen3.8-flash-next",
            "qwen",
        );
        child.provider = Provider::OpenCode;
        parent.children = vec![child];
        let text = dump(&base(vec![parent]));
        assert!(text.contains("name=My thread tps=98.5\n"), "{text}");
        assert!(text.contains("name=qwen\n"), "{text}");
    }

    #[test]
    fn the_full_text_keeps_the_documented_line_order() {
        let mut snapshot = base(vec![row(
            Some("2026-11-25T06:05:00Z"),
            Some("2026-11-25T06:12:00Z"),
            4.50,
            "opus",
            "My thread",
        )]);
        snapshot.collapsed = Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 4.50,
            count: 1,
        };
        snapshot.hidden_rows = 1;
        snapshot.bars = vec![bar(
            LimitKind::FiveHour,
            40.0,
            60.0,
            PaceVerdict::Under,
            "2026-11-25T10:00:00Z",
        )];
        snapshot.rings.fuller = Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        });
        snapshot.today_usd = 4.50;
        snapshot.week_usd = 6.50;
        snapshot.unpriced_models = BTreeSet::from(["qwen".to_string()]);
        snapshot.models_seen = BTreeSet::from(["claude-opus-5-5".to_string()]);
        assert_eq!(
            dump_as(&snapshot, LimitRingMode::Fuller, OuterRing::FiveHour),
            concat!(
                "collapsed running claude count=1 total=$4.50\n",
                "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=My thread\n",
                "hidden 1\n",
                "bar five-hour remaining=40.0 time_left=60.0 pace=under resets=2026-11-25T10:00:00Z\n",
                "ring five-hour used=60.0\n",
                "tps - window=60s combined=-\n",
                "today $4.50\n",
                "week $6.50\n",
                "month —\n",
                "models -\n",
                "agents -\n",
                "model_tokens -\n",
                "agent_tokens -\n",
                "unpriced qwen\n",
                "seen claude-opus-5-5\n",
            )
        );
    }
}
