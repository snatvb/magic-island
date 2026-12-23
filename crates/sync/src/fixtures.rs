use std::collections::BTreeSet;

use chrono::{DateTime, TimeDelta, Utc};

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::{Period, UsagePeriod};
use magic_island_domain::session::Provider;
use magic_island_island::usage::UsageParts;
use magic_island_island::{
    Collapsed, IslandSnapshot, LimitRings, LimitShare, MachineLimits, SessionRow, Share,
};

use magic_island_settings::MachineIcon;

use crate::merge::{self, Counted, Machine};

pub(crate) const NOW_MILLIS: i64 = 1_790_000_000_123;

pub(crate) fn at(millis: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(millis).unwrap()
}

pub(crate) fn machine<'a>(name: &'a str, snapshot: &'a IslandSnapshot) -> Machine<'a> {
    Machine {
        name,
        icon: MachineIcon::default(),
        snapshot,
        gone_at: None,
    }
}

pub(crate) fn merged<'a>(
    own: &'a IslandSnapshot,
    peers: impl IntoIterator<Item = (&'a str, &'a IslandSnapshot)>,
) -> IslandSnapshot {
    let peers = peers
        .into_iter()
        .map(|(name, snapshot)| machine(name, snapshot));
    merge::merged(machine("", own), peers, Counted::default())
}

pub(crate) fn week_limits(provider: Provider, resets_in_minutes: i64) -> MachineLimits {
    MachineLimits {
        provider,
        windows: vec![LimitWindow {
            kind: LimitKind::SevenDay,
            used_percent: 25.0,
            window_minutes: LimitKind::SevenDay.minutes(),
            resets_at: Some(at(NOW_MILLIS) + TimeDelta::minutes(resets_in_minutes)),
        }],
    }
}

pub(crate) fn empty_usage(period: UsagePeriod) -> UsageParts {
    UsageParts {
        period,
        complete: true,
        points: Vec::new(),
        models: Vec::new(),
        cache_savings_usd: 0.0,
    }
}

pub(crate) fn words(words: &[&str]) -> BTreeSet<String> {
    words.iter().map(|word| word.to_string()).collect()
}

pub(crate) fn share(label: &str, usd: f64, tokens: u64) -> Share {
    share_of(Provider::Claude, label, usd, tokens)
}

pub(crate) fn share_of(provider: Provider, label: &str, usd: f64, tokens: u64) -> Share {
    Share {
        label: label.to_string(),
        provider,
        usd,
        tokens,
    }
}

pub(crate) fn idle_snapshot() -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Idle { usd: None },
        live_tokens_per_second: None,
        combined: None,
        period: Period::Today,
        rows: Vec::new(),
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

fn full_row() -> SessionRow {
    SessionRow {
        id: "root".to_string(),
        provider: Provider::Claude,
        name: "Fix \"quotes\"\nand lines".to_string(),
        model: "Opus".to_string(),
        cost_usd: 12.5,
        tokens: u64::MAX,
        tokens_per_second: Some(41.25),
        running_since: Some(at(NOW_MILLIS - 90_000)),
        last_activity: Some(at(NOW_MILLIS)),
        limit_share: LimitShare {
            week: Some(3.5),
            five_hour: Some(17.25),
        },
        machine: None,
        children: vec![
            SessionRow {
                tokens: 7,
                ..SessionRow::new(Provider::Codex, "first-child")
            },
            SessionRow::new(Provider::OpenCode, "second-child"),
        ],
    }
}

pub(crate) fn full_snapshot() -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Running {
            providers: vec![Provider::Claude, Provider::OpenCode, Provider::Codex],
            total_usd: 12.75,
            count: 3,
        },
        live_tokens_per_second: Some(80.5),
        combined: Some(95.75),
        period: Period::Days7,
        rows: vec![
            full_row(),
            SessionRow::new(Provider::Antigravity, "finished"),
        ],
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
        rings: LimitRings::default(),
        today_usd: 1.5,
        week_usd: 2.5,
        month_usd: Some(3.5),
        today_models: vec![share("today model", 1.0, 1)],
        today_agents: vec![share("today agent", 2.0, 2)],
        week_models: vec![share("week model", 3.0, 3)],
        week_agents: vec![share("week agent", 4.0, 4)],
        month_models: vec![share("month model", 5.0, 5)],
        month_agents: vec![share("month agent", 6.0, 6)],
        unpriced_models: words(&["unpriced"]),
        models_seen: words(&["seen", "seen too"]),
        reported_models: words(&["reported"]),
    }
}
