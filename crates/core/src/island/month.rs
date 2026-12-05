use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use crate::ledger::{
    Ledger, LedgerDay, LedgerRow, LedgerSession, day_bounds, row_cost, summarize_day,
};
use crate::model_name::short_model;
use crate::period::PeriodWindow;
use crate::pricing::PriceTable;
use crate::session::{Provider, Session};

use super::rows::{Candidate, cold_candidate};
use super::{Share, add_days, sorted_shares};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub since: DateTime<Utc>,
    pub whole: bool,
}

impl Memory {
    pub fn empty() -> Memory {
        Memory {
            since: DateTime::<Utc>::MIN_UTC,
            whole: false,
        }
    }
}

#[cfg(test)]
thread_local! {
    static SUMMARIZE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) type MonthKey = (Provider, String);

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
    costs: BTreeMap<MonthKey, f64>,
    ledger_sessions: BTreeMap<MonthKey, LedgerSession>,
    models: Vec<Share>,
    agents: Vec<Share>,
}

#[derive(Default)]
struct Tally {
    costs: BTreeMap<MonthKey, f64>,
    ledger_sessions: BTreeMap<MonthKey, LedgerSession>,
    models: BTreeMap<String, (f64, u64)>,
    agents: BTreeMap<String, (f64, u64)>,
}

impl Tally {
    fn add_day(&mut self, day: &LedgerDay, prices: &PriceTable) {
        for session in &day.sessions {
            self.remember(session);
        }
        for row in &day.rows {
            self.add_row(row, prices);
        }
    }

    fn remember(&mut self, session: &LedgerSession) {
        let key = (session.provider, session.id.clone());
        let newer = self
            .ledger_sessions
            .get(&key)
            .is_none_or(|known| known.last_activity < session.last_activity);
        if newer {
            self.ledger_sessions.insert(key, session.clone());
        }
    }

    fn add_row(&mut self, row: &LedgerRow, prices: &PriceTable) {
        let usd = row_cost(prices, row);
        let tokens = row.tokens.work_tokens();
        *self
            .costs
            .entry((row.provider, row.session.clone()))
            .or_default() += usd;
        add_share(
            &mut self.models,
            short_model(prices, &row.model),
            usd,
            tokens,
        );
        add_share(
            &mut self.agents,
            provider_label(row.provider).to_string(),
            usd,
            tokens,
        );
    }
}

fn add_share(totals: &mut BTreeMap<String, (f64, u64)>, label: String, usd: f64, tokens: u64) {
    let entry = totals.entry(label).or_default();
    entry.0 += usd;
    entry.1 += tokens;
}

impl MonthScan {
    pub(super) fn new<Tz: TimeZone>(rule: DayRule<'_, Tz>, now: DateTime<Utc>) -> MonthScan {
        let today = now.with_timezone(rule.tz).date_naive();
        let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
        let mut tally = Tally::default();
        let mut complete = true;
        for offset in 0..LEDGER_MONTH_DAYS {
            let date = add_days(window_start, offset);
            match rule.day(date, today) {
                Some(day) => tally.add_day(&day, rule.prices),
                None => complete = false,
            }
        }
        let (models, agents) = if complete {
            (sorted_shares(tally.models), sorted_shares(tally.agents))
        } else {
            (Vec::new(), Vec::new())
        };
        MonthScan {
            complete,
            costs: tally.costs,
            ledger_sessions: tally.ledger_sessions,
            models,
            agents,
        }
    }

    pub(super) fn total_usd(&self) -> Option<f64> {
        self.complete.then(|| self.costs.values().sum::<f64>())
    }

    pub(super) fn cost_of(&self, provider: Provider, id: &str) -> f64 {
        self.costs
            .get(&(provider, id.to_string()))
            .copied()
            .unwrap_or(0.0)
    }

    pub(super) fn models(&self) -> &[Share] {
        &self.models
    }

    pub(super) fn agents(&self) -> &[Share] {
        &self.agents
    }

    pub(super) fn cold_candidates(
        &self,
        remembered: &BTreeSet<MonthKey>,
        window: PeriodWindow,
    ) -> Vec<Candidate> {
        self.ledger_sessions
            .iter()
            .filter(|(key, session)| !session.hidden && !remembered.contains(*key))
            .map(|(key, session)| cold_candidate(session, self.cost_of(key.0, &key.1)))
            .filter(|candidate| candidate.listed_in(window))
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

fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::OpenCode => "OpenCode",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerSyncPlan {
    pub memory_forget: DateTime<Utc>,
    pub ledger_prune_before: NaiveDate,
    pub capture_dates: Vec<NaiveDate>,
    pub backfill_dates: Vec<NaiveDate>,
}

pub fn ledger_sync_plan<Tz: TimeZone>(
    now: DateTime<Utc>,
    tz: &Tz,
    ledger: &Ledger,
    memory_since: DateTime<Utc>,
    memory_floor: DateTime<Utc>,
    running_turns: &[DateTime<Utc>],
    memory_whole: bool,
) -> LedgerSyncPlan {
    let today = now.with_timezone(tz).date_naive();
    let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
    let mut capture_dates = Vec::new();
    let mut backfill_dates = Vec::new();
    let mut first_open = None;
    for date in ledger.missing(window_start, today, tz) {
        let (start, end) = day_bounds(date, tz);
        if end.timestamp() + LEDGER_GRACE_SECONDS > now.timestamp() {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else if start < memory_since {
            backfill_dates.push(date);
        } else if !memory_whole || running_turns.iter().any(|started| *started < end) {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else {
            capture_dates.push(date);
        }
    }
    LedgerSyncPlan {
        memory_forget: match first_open {
            Some(date) => day_bounds(date, tz).0.min(memory_floor),
            None => memory_floor,
        },
        ledger_prune_before: add_days(today, -LEDGER_RETENTION_DAYS),
        capture_dates,
        backfill_dates,
    }
}

pub const LEDGER_GRACE_SECONDS: i64 = 30 * 60;

pub const LEDGER_MONTH_DAYS: i64 = 30;

const LEDGER_RETENTION_DAYS: i64 = 35;
