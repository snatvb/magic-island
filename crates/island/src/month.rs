use std::borrow::Cow;
use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_domain::period::day_bounds;
use magic_island_domain::period::{LEDGER_MONTH_DAYS, PeriodWindow, add_days};
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::{
    Ledger, LedgerDay, LedgerRow, LedgerSession, Memory, row_cost_with, summarize_day,
};
use magic_island_pricing::PriceTable;
use magic_island_pricing::model_name::model_label;
use magic_island_pricing::{CacheReads, ModelPricing};

use super::limit_share::{LimitShares, Weigher};
use super::rows::{Candidate, MAX_ROWS, RowKey, RowSpend, cold_candidate, row_order};
use super::{AgentTotals, ModelTotals, Share, agent_shares, model_shares};

#[cfg(test)]
mod tests;

#[cfg(test)]
thread_local! {
    static SUMMARIZE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone, Copy, Default)]
struct SessionSpend {
    usd: f64,
    tokens: u64,
}

pub(super) struct SessionMap<V> {
    providers: BTreeMap<Provider, BTreeMap<String, V>>,
}

impl<V> Default for SessionMap<V> {
    fn default() -> Self {
        SessionMap {
            providers: BTreeMap::new(),
        }
    }
}

impl<V> SessionMap<V> {
    pub(super) fn get(&self, provider: Provider, id: &str) -> Option<&V> {
        self.providers.get(&provider)?.get(id)
    }

    pub(super) fn contains(&self, provider: Provider, id: &str) -> bool {
        self.get(provider, id).is_some()
    }

    pub(super) fn insert(&mut self, provider: Provider, id: &str, value: V) {
        let sessions = self.providers.entry(provider).or_default();
        match sessions.get_mut(id) {
            Some(slot) => *slot = value,
            None => {
                sessions.insert(id.to_string(), value);
            }
        }
    }

    pub(super) fn len(&self) -> usize {
        self.providers.values().map(BTreeMap::len).sum()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (Provider, &str, &V)> {
        self.providers.iter().flat_map(|(provider, sessions)| {
            sessions
                .iter()
                .map(move |(id, value)| (*provider, id.as_str(), value))
        })
    }
}

impl<V: Default> SessionMap<V> {
    fn entry(&mut self, provider: Provider, id: &str) -> &mut V {
        entry_with(self.providers.entry(provider).or_default(), id, V::default)
    }
}

fn entry_with<'m, V>(
    map: &'m mut BTreeMap<String, V>,
    key: &str,
    value: impl FnOnce() -> V,
) -> &'m mut V {
    if !map.contains_key(key) {
        map.insert(key.to_string(), value());
    }
    map.get_mut(key).expect("the key was inserted above")
}

pub(super) struct DayRule<'a, Tz: TimeZone> {
    pub(super) sessions: &'a [&'a Session],
    pub(super) ledger: Option<&'a Ledger>,
    pub(super) memory: Memory,
    pub(super) prices: &'a PriceTable,
    pub(super) tz: &'a Tz,
}

impl<'a, Tz: TimeZone> DayRule<'a, Tz> {
    pub(super) fn day(&self, date: NaiveDate, today: NaiveDate) -> Option<Cow<'a, LedgerDay>> {
        if let Some(day) = self
            .ledger
            .and_then(|ledger| ledger.stored_day(date, self.tz))
        {
            return Some(Cow::Borrowed(day));
        }
        let (start, end) = day_bounds(date, self.tz);
        if date < today && (start < self.memory.since || !self.memory.whole) {
            return None;
        }
        #[cfg(test)]
        SUMMARIZE_CALLS.with(|calls| calls.set(calls.get() + 1));
        Some(Cow::Owned(summarize_day(
            self.sessions.iter().copied(),
            self.prices,
            start,
            end,
        )))
    }
}

pub(super) struct MonthScan {
    complete: bool,
    spends: SessionMap<SessionSpend>,
    weighted_costs: SessionMap<f64>,
    ledger_sessions: SessionMap<LedgerSession>,
    models: Vec<Share>,
    agents: Vec<Share>,
}

#[derive(Default)]
struct Tally<'p> {
    cache_reads: CacheReads,
    spends: SessionMap<SessionSpend>,
    weighted_costs: SessionMap<f64>,
    ledger_sessions: SessionMap<LedgerSession>,
    facts: BTreeMap<String, ModelFacts<'p>>,
    models: ModelTotals,
    agents: AgentTotals,
}

struct ModelFacts<'p> {
    label: String,
    pricing: ModelPricing<'p>,
}

impl<'p> Tally<'p> {
    fn add_day(&mut self, day: &LedgerDay, prices: &'p PriceTable, weigher: Option<&Weigher<'_>>) {
        for session in &day.sessions {
            self.remember(session);
        }
        for row in &day.rows {
            self.add_row(row, prices);
        }
        let Some(weigher) = weigher else {
            return;
        };
        for row in &day.rows {
            *self.weighted_costs.entry(row.provider, &row.session) += weigher.ledger_row(row);
        }
    }

    fn remember(&mut self, session: &LedgerSession) {
        let newer = self
            .ledger_sessions
            .get(session.provider, &session.id)
            .is_none_or(|known| known.last_activity < session.last_activity);
        if newer {
            self.ledger_sessions
                .insert(session.provider, &session.id, session.clone());
        }
    }

    fn add_row(&mut self, row: &LedgerRow, prices: &'p PriceTable) {
        let facts = entry_with(&mut self.facts, &row.model, || ModelFacts {
            label: model_label(prices, &row.model),
            pricing: prices.model_pricing(&row.model),
        });
        let usd = row_cost_with(facts.pricing, row);
        let tokens = self.cache_reads.tokens(&row.tokens);
        let spend = self.spends.entry(row.provider, &row.session);
        spend.usd += usd;
        spend.tokens += tokens;
        add_share(
            entry_with(
                self.models.entry(row.provider).or_default(),
                &facts.label,
                || (0.0, 0),
            ),
            usd,
            tokens,
        );
        add_share(self.agents.entry(row.provider).or_default(), usd, tokens);
    }
}

fn add_share(share: &mut (f64, u64), usd: f64, tokens: u64) {
    share.0 += usd;
    share.1 += tokens;
}

impl MonthScan {
    pub(super) fn new<Tz: TimeZone>(
        rule: DayRule<'_, Tz>,
        now: DateTime<Utc>,
        weigher: Option<&Weigher<'_>>,
        cache_reads: CacheReads,
    ) -> MonthScan {
        let today = now.with_timezone(rule.tz).date_naive();
        let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
        let mut tally = Tally {
            cache_reads,
            ..Tally::default()
        };
        let mut complete = true;
        for offset in 0..LEDGER_MONTH_DAYS {
            let date = add_days(window_start, offset);
            match rule.day(date, today) {
                Some(day) => tally.add_day(&day, rule.prices, weigher),
                None => complete = false,
            }
        }
        let (models, agents) = if complete {
            (model_shares(tally.models), agent_shares(tally.agents))
        } else {
            (Vec::new(), Vec::new())
        };
        MonthScan {
            complete,
            spends: tally.spends,
            weighted_costs: tally.weighted_costs,
            ledger_sessions: tally.ledger_sessions,
            models,
            agents,
        }
    }

    pub(super) fn total_usd(&self) -> Option<f64> {
        self.complete
            .then(|| self.spends.iter().map(|(_, _, spend)| spend.usd).sum())
    }

    pub(super) fn spend_of(&self, session: &Session, shares: &LimitShares<'_>) -> RowSpend {
        self.spend_of_parts(session.provider(), session.id(), shares)
    }

    fn spend_of_parts(&self, provider: Provider, id: &str, shares: &LimitShares<'_>) -> RowSpend {
        let weighted_usd = self
            .weighted_costs
            .get(provider, id)
            .copied()
            .unwrap_or(0.0);
        let spend = self.spends.get(provider, id).copied().unwrap_or_default();
        RowSpend {
            usd: spend.usd,
            tokens: spend.tokens,
            share: shares.of_spend(provider, weighted_usd),
        }
    }

    pub(super) fn models(&self) -> &[Share] {
        &self.models
    }

    pub(super) fn agents(&self) -> &[Share] {
        &self.agents
    }

    pub(super) fn cold_candidates(
        &self,
        remembered: &SessionMap<()>,
        window: PeriodWindow,
        shares: &LimitShares<'_>,
    ) -> Vec<Candidate> {
        let mut listed: Vec<(Provider, &str, &LedgerSession)> =
            Vec::with_capacity(self.ledger_sessions.len());
        listed.extend(
            self.ledger_sessions
                .iter()
                .filter(|(provider, id, session)| {
                    !session.hidden
                        && !remembered.contains(*provider, id)
                        && RowKey::idle(session).listed_in(window)
                }),
        );
        listed.sort_by(|a, b| row_order(RowKey::idle(a.2), RowKey::idle(b.2)));
        listed.truncate(MAX_ROWS);
        listed
            .into_iter()
            .map(|(provider, id, session)| {
                cold_candidate(session, self.spend_of_parts(provider, id, shares))
            })
            .collect()
    }
}

pub(crate) fn day_rows<Tz: TimeZone>(
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    date: NaiveDate,
    today: NaiveDate,
    tz: &Tz,
) -> Option<Vec<LedgerRow>> {
    let rule = DayRule {
        sessions,
        ledger: Some(ledger),
        memory,
        prices,
        tz,
    };
    rule.day(date, today).map(|day| day.into_owned().rows)
}
