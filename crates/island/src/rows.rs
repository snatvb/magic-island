use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};

use magic_island_domain::period::PeriodWindow;
use magic_island_domain::session::{AnswerSpeed, Provider, Session, SubagentRunning};
use magic_island_ledger::LedgerSession;
use magic_island_pricing::CacheReads;
use magic_island_pricing::model_name::model_label;
use magic_island_pricing::{PriceTable, TokenUsage};
use magic_island_settings::SpeedWindow;

use super::SessionRow;
use super::limit_share::{LimitShare, LimitShares};
use super::month::MonthScan;
use super::speed::{running_speed, window_delta};
use super::threads::session_key;

#[cfg(test)]
mod tests;

pub const MAX_ROWS: usize = 8;

#[derive(Clone, Copy)]
pub(super) enum RowCost<'a> {
    Window(PeriodWindow),
    Month(&'a MonthScan),
}

#[derive(Clone, Copy, Default)]
pub(super) struct RowSpend {
    pub(super) usd: f64,
    pub(super) tokens: u64,
    pub(super) share: LimitShare,
}

impl RowSpend {
    fn plus(self, other: RowSpend) -> RowSpend {
        RowSpend {
            usd: self.usd + other.usd,
            tokens: self.tokens + other.tokens,
            share: self.share.plus(other.share),
        }
    }
}

impl RowCost<'_> {
    fn of(self, session: &Session, context: RowContext<'_>) -> RowSpend {
        match self {
            Self::Window(window) => window_spend(session, window, context),
            Self::Month(month) => month.spend_of(session, context.limit_shares),
        }
    }
}

fn window_spend(session: &Session, window: PeriodWindow, context: RowContext<'_>) -> RowSpend {
    let prices = context.prices;
    let cache_reads = context.cache_reads;
    let Some(weigher) = context.limit_shares.weigher() else {
        return RowSpend {
            usd: session.cost_between(prices, window.start, window.end),
            tokens: session
                .answers_between(window.start, window.end)
                .map(|answer| cache_reads.tokens(answer.usage))
                .sum(),
            share: LimitShare::default(),
        };
    };
    let mut usd = 0.0;
    let mut weighted_usd = 0.0;
    let mut tokens = 0;
    for answer in session.answers_between(window.start, window.end) {
        let cost = weigher.answer_cost(&answer);
        usd += cost.plain;
        weighted_usd += cost.weighted;
        tokens += cache_reads.tokens(answer.usage);
    }
    RowSpend {
        usd,
        tokens,
        share: context
            .limit_shares
            .of_spend(session.provider(), weighted_usd),
    }
}

#[derive(Clone, Copy)]
pub(super) struct RowContext<'a> {
    pub(super) prices: &'a PriceTable,
    pub(super) now: DateTime<Utc>,
    pub(super) speed: SpeedWindow,
    pub(super) cost: RowCost<'a>,
    pub(super) limit_shares: &'a LimitShares<'a>,
    pub(super) cache_reads: CacheReads,
}

pub(super) struct Candidate {
    pub(super) row: SessionRow,
    pub(super) running: bool,
    pub(super) running_agents: usize,
    pub(super) running_providers: BTreeSet<Provider>,
}

#[derive(Clone, Copy)]
pub(super) struct RowKey<'a> {
    running: bool,
    cost_usd: f64,
    last_activity: Option<DateTime<Utc>>,
    name: &'a str,
}

impl<'a> RowKey<'a> {
    fn of(row: &'a SessionRow) -> RowKey<'a> {
        RowKey {
            running: row.running_since.is_some(),
            cost_usd: row.cost_usd,
            last_activity: row.last_activity,
            name: &row.name,
        }
    }

    pub(super) fn idle(session: &'a LedgerSession) -> RowKey<'a> {
        RowKey {
            running: false,
            cost_usd: 0.0,
            last_activity: session.last_activity,
            name: &session.name,
        }
    }

    pub(super) fn listed_in(self, window: PeriodWindow) -> bool {
        self.running
            || self
                .last_activity
                .is_some_and(|at| at >= window.start && at < window.end)
    }
}

impl Candidate {
    pub(super) fn listed_in(&self, window: PeriodWindow) -> bool {
        RowKey::of(&self.row).listed_in(window)
    }
}

pub(super) fn thread_candidate(
    root: &Session,
    members: &[&Session],
    context: RowContext<'_>,
) -> Candidate {
    let RowContext {
        prices,
        now,
        speed: row_window,
        cost,
        ..
    } = context;
    let spend = members.iter().fold(RowSpend::default(), |total, member| {
        total.plus(cost.of(member, context))
    });
    let running_since = members
        .iter()
        .filter_map(|member| member.running_since(now))
        .min();
    let running_providers = members
        .iter()
        .filter(|member| member.running_since(now).is_some())
        .map(|member| member.provider())
        .collect();
    let thread_speed = members
        .iter()
        .fold(AnswerSpeed::default(), |total, member| {
            total.joined(&member.answer_speed_between(now - window_delta(row_window), now))
        });
    let children = running_children(root, members, context);
    let own_turns = members
        .iter()
        .filter(|member| member.turn().running_since(now).is_some())
        .count();
    let sub_sessions = members
        .iter()
        .map(|member| member.running_sub_sessions(now).len())
        .sum::<usize>();
    let subagents = members
        .iter()
        .map(|member| member.running_subagents(now).len())
        .sum::<usize>();
    let running_agents =
        (own_turns + sub_sessions + subagents).max(usize::from(running_since.is_some()));
    Candidate {
        row: SessionRow {
            id: root.id().to_string(),
            provider: root.provider(),
            name: root.name(),
            model: root
                .model()
                .map_or_else(String::new, |model| model_label(prices, model)),
            cost_usd: spend.usd,
            tokens: spend.tokens,
            tokens_per_second: running_since.and(thread_speed.tokens_per_second()),
            running_since,
            last_activity: members
                .iter()
                .filter_map(|member| member.last_activity())
                .max(),
            limit_share: spend.share,
            machine: None,
            children,
        },
        running: running_since.is_some(),
        running_agents,
        running_providers,
    }
}

fn running_children(
    root: &Session,
    members: &[&Session],
    context: RowContext<'_>,
) -> Vec<SessionRow> {
    let root_key = session_key(root);
    let mut children: Vec<SessionRow> = members
        .iter()
        .filter(|member| session_key(member) != root_key)
        .filter(|member| member.running_since(context.now).is_some())
        .map(|member| member_row(member, context))
        .collect();
    for member in members {
        children.extend(
            member
                .running_subagents(context.now)
                .into_iter()
                .map(|subagent| subagent_row(member, subagent, context)),
        );
        children.extend(
            member
                .running_sub_sessions(context.now)
                .into_iter()
                .map(|sub_session| sub_session_row(member, sub_session, context)),
        );
    }
    children.sort_by(|a, b| {
        a.running_since
            .cmp(&b.running_since)
            .then_with(|| (&a.provider, a.id.as_str()).cmp(&(&b.provider, b.id.as_str())))
    });
    children
}

fn subagent_row(
    member: &Session,
    subagent: SubagentRunning<'_>,
    context: RowContext<'_>,
) -> SessionRow {
    SessionRow {
        id: format!("{}/{}", member.id(), subagent.agent),
        provider: member.provider(),
        name: subagent.name,
        model: subagent
            .model
            .map_or_else(String::new, |model| model_label(context.prices, model)),
        cost_usd: member.subagent_cost(subagent.agent, context.prices),
        tokens: usage_tokens(member.subagent_usages(subagent.agent), context.cache_reads),
        tokens_per_second: member
            .subagent_answer_speed(
                subagent.agent,
                context.now - window_delta(context.speed),
                context.now,
            )
            .tokens_per_second(),
        running_since: Some(subagent.running_since),
        last_activity: subagent.last_activity,
        limit_share: LimitShare::default(),
        machine: None,
        children: Vec::new(),
    }
}

fn sub_session_row(
    member: &Session,
    sub_session: SubagentRunning<'_>,
    context: RowContext<'_>,
) -> SessionRow {
    SessionRow {
        id: format!("{}/{}", member.id(), sub_session.agent),
        provider: member.provider(),
        name: sub_session.name,
        model: sub_session
            .model
            .map_or_else(String::new, |model| model_label(context.prices, model)),
        cost_usd: member.sub_session_cost(sub_session.agent),
        tokens: usage_tokens(
            member.sub_session_usages(sub_session.agent),
            context.cache_reads,
        ),
        tokens_per_second: None,
        running_since: Some(sub_session.running_since),
        last_activity: sub_session.last_activity,
        limit_share: LimitShare::default(),
        machine: None,
        children: Vec::new(),
    }
}

fn member_row(member: &Session, context: RowContext<'_>) -> SessionRow {
    SessionRow {
        id: member.id().to_string(),
        provider: member.provider(),
        name: member.name(),
        model: member
            .model()
            .map_or_else(String::new, |model| model_label(context.prices, model)),
        cost_usd: member.cost_total(context.prices),
        tokens: usage_tokens(member.usages(), context.cache_reads),
        tokens_per_second: running_speed(member, context.now, context.speed),
        running_since: member.running_since(context.now),
        last_activity: member.last_activity(),
        limit_share: LimitShare::default(),
        machine: None,
        children: Vec::new(),
    }
}

fn usage_tokens<'a>(usages: impl Iterator<Item = &'a TokenUsage>, cache_reads: CacheReads) -> u64 {
    usages.map(|usage| cache_reads.tokens(usage)).sum()
}

pub(super) fn cold_candidate(session: &LedgerSession, spend: RowSpend) -> Candidate {
    Candidate {
        row: SessionRow {
            id: session.id.clone(),
            provider: session.provider,
            name: session.name.clone(),
            model: session.model.clone().unwrap_or_default(),
            cost_usd: spend.usd,
            tokens: spend.tokens,
            tokens_per_second: None,
            running_since: None,
            last_activity: session.last_activity,
            limit_share: spend.share,
            machine: None,
            children: Vec::new(),
        },
        running: false,
        running_agents: 0,
        running_providers: BTreeSet::new(),
    }
}

pub(super) fn ordered_rows(candidates: Vec<Candidate>) -> Vec<SessionRow> {
    listed(
        candidates
            .into_iter()
            .map(|candidate| candidate.row)
            .collect(),
    )
}

pub fn listed(mut rows: Vec<SessionRow>) -> Vec<SessionRow> {
    rows.sort_by(|a, b| row_order(RowKey::of(a), RowKey::of(b)));
    if rows.len() <= MAX_ROWS {
        return rows;
    }
    let guaranteed = guaranteed_rows(&rows);
    let mut free = MAX_ROWS - guaranteed.iter().filter(|kept| **kept).count();
    let mut guaranteed = guaranteed.into_iter();
    rows.retain(|_| {
        if guaranteed.next() == Some(true) {
            return true;
        }
        let fits = free > 0;
        free = free.saturating_sub(1);
        fits
    });
    rows
}

fn guaranteed_rows(rows: &[SessionRow]) -> Vec<bool> {
    let machines: BTreeSet<Option<&str>> = rows.iter().map(|row| row.machine.as_deref()).collect();
    let share = MAX_ROWS / machines.len().max(1);
    let mut seen: BTreeMap<Option<&str>, usize> = BTreeMap::new();
    rows.iter()
        .map(|row| {
            let place = seen.entry(row.machine.as_deref()).or_default();
            *place += 1;
            *place <= share
        })
        .collect()
}

pub(super) fn row_order(a: RowKey<'_>, b: RowKey<'_>) -> Ordering {
    match (a.running, b.running) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (true, true) => b.cost_usd.total_cmp(&a.cost_usd),
        (false, false) => b.last_activity.cmp(&a.last_activity),
    }
    .then_with(|| a.name.cmp(b.name))
}
