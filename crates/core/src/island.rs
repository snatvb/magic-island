use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};

use crate::limits::{LimitKind, LimitWindow, PaceVerdict, most_spent, pace};
use crate::period::{Period, PeriodWindow};
use crate::pricing::PriceTable;
use crate::session::{Provider, Session};
use crate::settings::SpeedWindows;

#[cfg(test)]
mod fixtures;
mod month;
mod rows;
mod speed;
#[cfg(test)]
mod tests;
mod threads;

pub use month::*;
pub use rows::*;
use rows::{Candidate, RowContext, ordered_rows, thread_candidate};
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
    pub tokens_per_second: Option<f64>,
    pub running_since: Option<DateTime<Utc>>,
    pub last_activity: Option<DateTime<Utc>>,
    pub children: Vec<SessionRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitBar {
    pub kind: LimitKind,
    pub remaining_percent: f64,
    pub time_left_percent: f64,
    pub verdict: PaceVerdict,
    pub resets_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitRing {
    pub kind: LimitKind,
    pub used_percent: f64,
    pub time_left_percent: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitRings {
    pub five_hour: Option<LimitRing>,
    pub week: Option<LimitRing>,
    pub fuller: Option<LimitRing>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub label: String,
    pub usd: f64,
    pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandSnapshot {
    pub collapsed: Collapsed,
    pub live_tokens_per_second: Option<f64>,
    pub combined: Option<f64>,
    pub period: Period,
    pub rows: Vec<SessionRow>,
    pub bars: Vec<LimitBar>,
    pub model_bars: Vec<LimitBar>,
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

pub fn short_model(prices: &PriceTable, model_id: &str) -> String {
    if let Some(family) = prices.family_of(model_id) {
        return family.to_string();
    }
    model_id
        .rsplit_once('/')
        .map_or_else(|| model_id.to_string(), |(_, tail)| tail.to_string())
}

pub struct SnapshotInput<'a, Tz: TimeZone> {
    pub links: &'a [SessionLink],
    pub prices: &'a PriceTable,
    pub limits: &'a [LimitWindow],
    pub now: DateTime<Utc>,
    pub tz: &'a Tz,
    pub windows: SpeedWindows,
    pub period: Period,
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
    } = input;
    let today_window = Period::Today.window(now, tz);
    let week_window = Period::Days7.window(now, tz);
    let selected_window = period.window(now, tz);
    let row_window = row_period(period).window(now, tz);
    let mut candidates: Vec<Candidate> = Vec::new();

    let mut today_usd = 0.0;
    let mut week_usd = 0.0;
    let mut unpriced_models = BTreeSet::new();
    let mut models_seen = BTreeSet::new();
    let mut reported_models = BTreeSet::new();
    let mut today_by_model: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut week_by_model: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut today_by_agent: BTreeMap<&'static str, (f64, u64)> = BTreeMap::new();
    let mut week_by_agent: BTreeMap<&'static str, (f64, u64)> = BTreeMap::new();

    let all: Vec<&Session> = sessions.into_iter().collect();
    let visible: Vec<&Session> = all
        .iter()
        .copied()
        .filter(|session| !session.hidden())
        .collect();
    let roots = thread_roots(&visible, links, week_window.start, now);
    let mut members: Vec<Vec<&Session>> = vec![Vec::new(); visible.len()];
    for session in &all {
        let today_shares =
            session.cost_by_model_between(prices, today_window.start, today_window.end);
        let week_shares = session.cost_by_model_between(prices, week_window.start, week_window.end);
        let today_tokens = session.tokens_by_model_between(today_window.start, today_window.end);
        let week_tokens = session.tokens_by_model_between(week_window.start, week_window.end);
        let today: f64 = today_shares.iter().map(|(_, usd)| usd).sum();
        let week: f64 = week_shares.iter().map(|(_, usd)| usd).sum();
        let today_agent_tokens: u64 = today_tokens.iter().map(|(_, tokens)| tokens).sum();
        let week_agent_tokens: u64 = week_tokens.iter().map(|(_, tokens)| tokens).sum();
        today_usd += today;
        week_usd += week;
        let agent = match session.provider() {
            Provider::Claude => "Claude",
            Provider::OpenCode => "OpenCode",
        };
        add_agent_share(&mut today_by_agent, agent, today, today_agent_tokens);
        add_agent_share(&mut week_by_agent, agent, week, week_agent_tokens);
        add_model_shares(&mut today_by_model, prices, &today_shares);
        add_model_shares(&mut week_by_model, prices, &week_shares);
        add_model_tokens(&mut today_by_model, prices, &today_tokens);
        add_model_tokens(&mut week_by_model, prices, &week_tokens);
        unpriced_models.extend(session.unpriced_models(prices, week_window.start));
        models_seen.extend(session.models_seen());
        reported_models.extend(session.reported_models(week_window.start));
    }
    for (session, root) in visible.iter().zip(roots) {
        if let Some(root) = root {
            members[root].push(session);
        }
    }
    let context = RowContext {
        prices,
        now,
        speed: windows.row,
        cost: row_window,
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
            usd: idle_usd(period, today_usd, week_usd, || {
                window_usd(&all, prices, selected_window)
            }),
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

    let bars = [LimitKind::FiveHour, LimitKind::SevenDay]
        .into_iter()
        .filter_map(|kind| {
            limits
                .iter()
                .find(|window| window.kind == kind)
                .map(|window| limit_bar(window, now))
        })
        .collect();
    let model_bars = limits
        .iter()
        .filter(|window| matches!(window.kind, LimitKind::SevenDayModel(_)))
        .map(|window| limit_bar(window, now))
        .collect();

    let ring_of = |kind: LimitKind| -> Option<LimitRing> {
        let same_kind: Vec<LimitWindow> = limits
            .iter()
            .filter(|window| window.kind == kind)
            .cloned()
            .collect();
        most_spent(&same_kind).map(|window| limit_ring(window, now))
    };
    let rings = LimitRings {
        five_hour: ring_of(LimitKind::FiveHour),
        week: ring_of(LimitKind::SevenDay),
        fuller: most_spent(limits).map(|window| limit_ring(window, now)),
    };

    IslandSnapshot {
        collapsed,
        live_tokens_per_second,
        combined,
        rows,
        bars,
        model_bars,
        rings,
        period,
        today_usd,
        week_usd,
        month_usd: None,
        today_models: sorted_shares(today_by_model),
        today_agents: sorted_shares(today_by_agent),
        week_models: sorted_shares(week_by_model),
        week_agents: sorted_shares(week_by_agent),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models,
        models_seen,
        reported_models,
    }
}

impl IslandSnapshot {
    pub fn apply_month_pill(&mut self) {
        if self.period != Period::Days30 {
            return;
        }
        if let Collapsed::Idle { usd } = &mut self.collapsed {
            *usd = self.month_usd;
        }
    }
}

fn row_period(period: Period) -> Period {
    match period {
        Period::Days30 => Period::Days7,
        other => other,
    }
}

fn idle_usd(
    period: Period,
    today_usd: f64,
    week_usd: f64,
    selected_usd: impl FnOnce() -> f64,
) -> Option<f64> {
    match period {
        Period::Today => Some(today_usd),
        Period::Days7 => Some(week_usd),
        Period::Hours24 => Some(selected_usd()),
        Period::Days30 => None,
    }
}

fn window_usd(sessions: &[&Session], prices: &PriceTable, window: PeriodWindow) -> f64 {
    sessions
        .iter()
        .map(|session| session.cost_between(prices, window.start, window.end))
        .sum()
}

fn limit_bar(window: &LimitWindow, now: DateTime<Utc>) -> LimitBar {
    let computed = pace(window, now);
    LimitBar {
        kind: window.kind.clone(),
        remaining_percent: computed.remaining_percent,
        time_left_percent: computed.time_left_percent,
        verdict: computed.verdict,
        resets_at: window.resets_at,
    }
}

fn limit_ring(window: &LimitWindow, now: DateTime<Utc>) -> LimitRing {
    LimitRing {
        kind: window.kind.clone(),
        used_percent: window.used_percent,
        time_left_percent: pace(window, now).time_left_percent,
    }
}

impl IslandSnapshot {
    pub fn usage_window_bars(&self) -> Vec<LimitBar> {
        self.bars.iter().chain(&self.model_bars).cloned().collect()
    }
}

fn add_model_shares(
    totals: &mut BTreeMap<String, (f64, u64)>,
    prices: &PriceTable,
    shares: &[(String, f64)],
) {
    for (model, usd) in shares {
        let entry = totals.entry(short_model(prices, model)).or_default();
        entry.0 += usd;
    }
}

fn add_model_tokens(
    totals: &mut BTreeMap<String, (f64, u64)>,
    prices: &PriceTable,
    shares: &[(String, u64)],
) {
    for (model, tokens) in shares {
        let entry = totals.entry(short_model(prices, model)).or_default();
        entry.1 += tokens;
    }
}

fn add_agent_share(
    totals: &mut BTreeMap<&'static str, (f64, u64)>,
    agent: &'static str,
    usd: f64,
    tokens: u64,
) {
    let entry = totals.entry(agent).or_default();
    entry.0 += usd;
    entry.1 += tokens;
}

fn sorted_shares<K>(totals: BTreeMap<K, (f64, u64)>) -> Vec<Share>
where
    K: Ord + AsRef<str>,
{
    let mut shares: Vec<Share> = totals
        .into_iter()
        .filter(|(_label, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|(label, (usd, tokens))| Share {
            label: label.as_ref().to_string(),
            usd,
            tokens,
        })
        .collect();
    shares.sort_by(|a, b| b.usd.total_cmp(&a.usd).then_with(|| a.label.cmp(&b.label)));
    shares
}

pub(crate) fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(TimeDelta::days(days))
        .expect("date stays inside the chrono range")
}
