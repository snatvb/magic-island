use super::*;
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{LimitBar, LimitGroup, LimitRing, LimitRings, SessionRow};
use magic_island_settings::{LimitRingMode, OuterRing, SpeedWindow};
use std::collections::BTreeSet;

mod document;
mod rings;
mod rows;
mod shares;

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
        model: model.to_string(),
        cost_usd,
        running_since: state_at.map(utc),
        last_activity: last_at.map(utc),
        ..SessionRow::new(Provider::Claude, name)
    }
}

fn base(rows: Vec<SessionRow>) -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Idle { usd: Some(0.0) },
        period: magic_island_domain::period::Period::default(),
        live_tokens_per_second: None,
        combined: None,
        rows,
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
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
        resets_at: Some(utc(resets)),
    }
}
