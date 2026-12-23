use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, TimeZone, Utc};

use magic_island_domain::period::{Period, PeriodWindow};
use magic_island_domain::session::{LabelSpend, Provider, Session, Spend, TallyWindows};
use magic_island_ledger::{Ledger, Memory};
use magic_island_pricing::CacheReads;
use magic_island_pricing::PriceTable;
use magic_island_settings::{MachineIcon, SpeedWindows};

pub mod buckets;
pub mod compare;
#[cfg(test)]
mod fixtures;
pub mod limit_alerts;
mod limit_bars;
mod limit_share;
mod limit_switches;
mod month;
mod rows;
mod speed;
#[cfg(test)]
mod tests;
mod threads;
pub mod usage;

pub use limit_bars::*;
pub use limit_share::LimitShare;
use limit_share::{LimitShares, ShareInput};
pub use limit_switches::*;
pub(crate) use month::day_rows;
use month::{DayRule, MonthScan, SessionMap};
pub use rows::*;
use rows::{Candidate, RowContext, RowCost, ordered_rows, thread_candidate};
use speed::{member_speeds, window_delta};
use threads::thread_roots;

#[derive(Clone, Debug, PartialEq)]
pub enum Collapsed {
    Running {
        providers: Vec<Provider>,
        total_usd: f64,
        count: usize,
    },
    Idle {
        usd: Option<f64>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub provider: Provider,
    pub name: String,
    pub model: String,
    pub cost_usd: f64,
    pub tokens: u64,
    pub tokens_per_second: Option<f64>,
    pub running_since: Option<DateTime<Utc>>,
    pub last_activity: Option<DateTime<Utc>>,
    pub limit_share: LimitShare,
    pub machine: Option<String>,
    pub children: Vec<SessionRow>,
}

impl SessionRow {
    pub fn new(provider: Provider, id: &str) -> SessionRow {
        SessionRow {
            id: id.to_string(),
            provider,
            name: id.to_string(),
            model: String::new(),
            cost_usd: 0.0,
            tokens: 0,
            tokens_per_second: None,
            running_since: None,
            last_activity: None,
            limit_share: LimitShare::default(),
            machine: None,
            children: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub label: String,
    pub provider: Provider,
    pub usd: f64,
    pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeenMachine {
    pub name: String,
    pub icon: MachineIcon,
    pub running: usize,
    pub today_usd: f64,
    pub gone_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandSnapshot {
    pub collapsed: Collapsed,
    pub live_tokens_per_second: Option<f64>,
    pub combined: Option<f64>,
    pub period: Period,
    pub rows: Vec<SessionRow>,
    pub machines: Vec<SeenMachine>,
    pub limit_groups: Vec<LimitGroup>,
    pub own_machine: Option<String>,
    pub other_limits: Vec<OtherLimits>,
    pub rings: LimitRings,
    pub today_usd: f64,
    pub week_usd: f64,
    pub month_usd: Option<f64>,
    pub today_models: Vec<Share>,
    pub today_agents: Vec<Share>,
    pub week_models: Vec<Share>,
    pub week_agents: Vec<Share>,
    pub month_models: Vec<Share>,
    pub month_agents: Vec<Share>,
    pub unpriced_models: BTreeSet<String>,
    pub models_seen: BTreeSet<String>,
    pub reported_models: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionLink {
    pub child: (Provider, String),
    pub parent: (Provider, String),
}

pub struct SnapshotInput<'a, Tz: TimeZone> {
    pub links: &'a [SessionLink],
    pub prices: &'a PriceTable,
    pub limits: SnapshotLimits<'a>,
    pub now: DateTime<Utc>,
    pub tz: &'a Tz,
    pub windows: SpeedWindows,
    pub period: Period,
    pub ledger: Option<&'a Ledger>,
    pub memory: Memory,
    pub cache_reads: CacheReads,
}

pub fn build_snapshot<'a, Tz: TimeZone>(
    sessions: impl IntoIterator<Item = &'a Session>,
    input: SnapshotInput<'_, Tz>,
) -> IslandSnapshot {
    let SnapshotInput {
        links,
        prices,
        limits,
        now,
        tz,
        windows,
        period,
        ledger,
        memory,
        cache_reads,
    } = input;
    let today_window = Period::Today.window(now, tz);
    let week_window = Period::Days7.window(now, tz);
    let row_window = period.window(now, tz);
    let mut candidates: Vec<Candidate> = Vec::new();

    let mut today_usd = 0.0;
    let mut week_usd = 0.0;
    let mut unpriced_models = BTreeSet::new();
    let mut models_seen = BTreeSet::new();
    let mut reported_models = BTreeSet::new();
    let mut today_by_model = ModelTotals::new();
    let mut week_by_model = ModelTotals::new();
    let mut today_by_agent = AgentTotals::new();
    let mut week_by_agent = AgentTotals::new();

    let all: Vec<&Session> = sessions.into_iter().collect();
    let limit_shares = LimitShares::new(
        &all,
        ShareInput {
            limits,
            prices,
            now,
            memory,
        },
    );
    let month = MonthScan::new(
        DayRule {
            sessions: &all,
            ledger,
            memory,
            prices,
            tz,
        },
        now,
        limit_shares.weigher(),
        cache_reads,
    );
    let visible: Vec<&Session> = all
        .iter()
        .copied()
        .filter(|session| !session.hidden())
        .collect();
    let roots = thread_roots(
        &visible,
        links,
        week_window.start.min(row_window.start),
        now,
    );
    let mut members: Vec<Vec<&Session>> = vec![Vec::new(); visible.len()];
    for session in &all {
        let tally = session.window_tally(
            prices,
            TallyWindows {
                today: today_window,
                week: week_window,
            },
            cache_reads,
        );
        today_usd += tally.today.usd;
        week_usd += tally.week.usd;
        let agent = session.provider();
        add_agent_share(&mut today_by_agent, agent, tally.today);
        add_agent_share(&mut week_by_agent, agent, tally.week);
        add_label_shares(
            today_by_model.entry(agent).or_default(),
            &tally.today_labels,
        );
        add_label_shares(week_by_model.entry(agent).or_default(), &tally.week_labels);
        unpriced_models.extend(tally.unpriced_models);
        models_seen.extend(tally.models_seen);
        reported_models.extend(tally.reported_models);
    }
    for (session, root) in visible.iter().zip(roots) {
        if let Some(root) = root {
            members[root].push(session);
        }
    }
    let row_cost = if period == Period::Days30 {
        RowCost::Month(&month)
    } else {
        RowCost::Window(row_window)
    };
    let context = RowContext {
        prices,
        now,
        speed: windows.row,
        cost: row_cost,
        limit_shares: &limit_shares,
        cache_reads,
    };
    let mut combined: Option<f64> = None;
    for (root, thread) in visible.iter().zip(&members) {
        if thread.is_empty() {
            continue;
        }
        let candidate = thread_candidate(root, thread, context);
        if candidate.listed_in(row_window) {
            for &member in thread {
                for speed in member_speeds(member, now, windows.island, windows.row) {
                    combined = Some(combined.unwrap_or(0.0) + speed);
                }
            }
            candidates.push(candidate);
        }
    }

    let running_count: usize = candidates
        .iter()
        .filter(|candidate| candidate.running)
        .map(|candidate| candidate.running_agents)
        .sum();
    if period == Period::Days30 {
        let mut remembered = SessionMap::default();
        for session in &all {
            remembered.insert(session.provider(), session.id(), ());
        }
        candidates.extend(month.cold_candidates(&remembered, row_window, &limit_shares));
    }
    let collapsed = if running_count > 0 {
        Collapsed::Running {
            providers: candidates
                .iter()
                .filter(|candidate| candidate.running)
                .flat_map(|candidate| candidate.running_providers.iter().copied())
                .collect::<BTreeSet<Provider>>()
                .into_iter()
                .collect(),
            total_usd: candidates
                .iter()
                .filter(|candidate| candidate.running)
                .map(|candidate| candidate.row.cost_usd)
                .sum(),
            count: running_count,
        }
    } else {
        Collapsed::Idle {
            usd: match period {
                Period::Today => Some(today_usd),
                Period::Days7 => Some(week_usd),
                Period::Hours24 => Some(window_usd(&all, prices, row_window)),
                Period::Days30 => month.total_usd(),
            },
        }
    };

    let live_tokens_per_second = (running_count > 0)
        .then(|| {
            let window = window_delta(windows.island);
            visible
                .iter()
                .map(|session| session.overlap_weighted_output_tokens_between(now - window, now))
                .sum::<f64>()
        })
        .filter(|tokens| *tokens > 0.0)
        .map(|tokens| tokens / windows.island.seconds() as f64);

    let rows = ordered_rows(candidates);

    IslandSnapshot {
        collapsed,
        live_tokens_per_second,
        combined,
        rows,
        machines: Vec::new(),
        limit_groups: limits.groups(now),
        own_machine: None,
        other_limits: Vec::new(),
        rings: limits.rings(now),
        period,
        today_usd,
        week_usd,
        month_usd: month.total_usd(),
        today_models: model_shares(today_by_model),
        today_agents: agent_shares(today_by_agent),
        week_models: model_shares(week_by_model),
        week_agents: agent_shares(week_by_agent),
        month_models: month.models().to_vec(),
        month_agents: month.agents().to_vec(),
        unpriced_models,
        models_seen,
        reported_models,
    }
}

fn window_usd(sessions: &[&Session], prices: &PriceTable, window: PeriodWindow) -> f64 {
    sessions
        .iter()
        .map(|session| session.cost_between(prices, window.start, window.end))
        .sum()
}

type ModelTotals = BTreeMap<Provider, BTreeMap<String, (f64, u64)>>;
type AgentTotals = BTreeMap<Provider, (f64, u64)>;

fn add_label_shares(totals: &mut BTreeMap<String, (f64, u64)>, shares: &[LabelSpend]) {
    for share in shares {
        let entry = totals.entry(share.label.clone()).or_default();
        entry.0 += share.spend.usd;
        entry.1 += share.spend.tokens;
    }
}

fn add_agent_share(totals: &mut AgentTotals, agent: Provider, spend: Spend) {
    let entry = totals.entry(agent).or_default();
    entry.0 += spend.usd;
    entry.1 += spend.tokens;
}

fn model_shares(totals: ModelTotals) -> Vec<Share> {
    let shares = totals.into_iter().flat_map(|(provider, labels)| {
        labels.into_iter().map(move |(label, (usd, tokens))| Share {
            label,
            provider,
            usd,
            tokens,
        })
    });
    sorted_shares(shares)
}

fn agent_shares(totals: AgentTotals) -> Vec<Share> {
    let shares = totals.into_iter().map(|(provider, (usd, tokens))| Share {
        label: provider.name().to_string(),
        provider,
        usd,
        tokens,
    });
    sorted_shares(shares)
}

pub fn sorted_shares(shares: impl Iterator<Item = Share>) -> Vec<Share> {
    let mut shares: Vec<Share> = shares
        .filter(|share| share.usd > 0.0 || share.tokens > 0)
        .collect();
    shares.sort_by(|a, b| b.usd.total_cmp(&a.usd).then_with(|| a.label.cmp(&b.label)));
    shares
}
