use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use magic_island_domain::period::{day_bounds, next_day};
use magic_island_domain::session::{Answer, Provider, Session};
use magic_island_pricing::model_name::model_label;
use magic_island_pricing::{ModelPricing, PriceTable, Speed, TokenUsage};

mod progress;
mod sync;
pub use progress::*;
pub use sync::*;

pub const LEDGER_VERSION: u32 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LedgerRow {
    pub provider: Provider,
    pub session: String,
    pub model: String,
    pub speed: Speed,
    pub long_context: bool,
    pub tokens: TokenUsage,
    pub unreported: TokenUsage,
    pub reported_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LedgerSession {
    pub provider: Provider,
    pub id: String,
    pub name: String,
    pub model: Option<String>,
    pub last_activity: Option<DateTime<Utc>>,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredLedgerDay")]
pub struct LedgerDay {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub rows: Vec<LedgerRow>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub absent: BTreeSet<Provider>,
    #[serde(default)]
    pub sessions: Vec<LedgerSession>,
}

impl LedgerDay {
    pub fn empty(start: DateTime<Utc>, end: DateTime<Utc>) -> LedgerDay {
        LedgerDay {
            start,
            end,
            rows: Vec::new(),
            absent: BTreeSet::new(),
            sessions: Vec::new(),
        }
    }

    pub fn is_absent(&self, provider: Provider) -> bool {
        self.absent.contains(&provider)
    }

    fn only(&self, keep: impl Fn(Provider) -> bool) -> LedgerDay {
        LedgerDay {
            start: self.start,
            end: self.end,
            rows: self
                .rows
                .iter()
                .filter(|row| keep(row.provider))
                .cloned()
                .collect(),
            absent: self.absent.clone(),
            sessions: self
                .sessions
                .iter()
                .filter(|session| keep(session.provider))
                .cloned()
                .collect(),
        }
    }
}

#[derive(Deserialize)]
struct StoredLedgerDay {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    rows: Vec<serde_json::Value>,
    #[serde(default)]
    absent: Vec<String>,
    #[serde(default)]
    claude_absent: bool,
    #[serde(default)]
    sessions: Vec<serde_json::Value>,
}

impl TryFrom<StoredLedgerDay> for LedgerDay {
    type Error = String;

    fn try_from(stored: StoredLedgerDay) -> Result<LedgerDay, String> {
        let mut absent = known_providers(&stored.absent);
        if stored.claude_absent {
            absent.insert(Provider::Claude);
        }
        Ok(LedgerDay {
            start: stored.start,
            end: stored.end,
            rows: parse_known_entries(stored.rows)?,
            absent,
            sessions: parse_known_entries(stored.sessions)?,
        })
    }
}

fn parse_known_entries<T: DeserializeOwned>(
    values: Vec<serde_json::Value>,
) -> Result<Vec<T>, String> {
    let mut entries = Vec::new();
    for value in values {
        if names_unknown_provider(&value) {
            continue;
        }
        entries.push(serde_json::from_value(value).map_err(|error| error.to_string())?);
    }
    Ok(entries)
}

fn names_unknown_provider(value: &serde_json::Value) -> bool {
    match value.get("provider").and_then(serde_json::Value::as_str) {
        Some(name) => provider_named(name).is_none(),
        None => false,
    }
}

fn known_providers(names: &[String]) -> BTreeSet<Provider> {
    names
        .iter()
        .filter_map(|name| provider_named(name))
        .collect()
}

fn provider_named(name: &str) -> Option<Provider> {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.key() == name)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    version: u32,
    tiers: BTreeMap<String, u64>,
    filters: Vec<String>,
    days: BTreeMap<NaiveDate, LedgerDay>,
}

type RowKey = (Provider, String, String, Speed, bool);

pub struct DayTotals {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    rows: BTreeMap<RowKey, LedgerRow>,
    sessions: BTreeMap<(Provider, String), LedgerSession>,
}

impl DayTotals {
    pub fn new(start: DateTime<Utc>, end: DateTime<Utc>) -> DayTotals {
        DayTotals {
            start,
            end,
            rows: BTreeMap::new(),
            sessions: BTreeMap::new(),
        }
    }

    pub fn add<'a>(&mut self, sessions: impl Iterator<Item = &'a Session>, prices: &PriceTable) {
        let mut pricing: BTreeMap<&'a str, ModelPricing<'_>> = BTreeMap::new();
        for session in sessions {
            let mut answers = session.answers_between(self.start, self.end).peekable();
            if answers.peek().is_none() {
                continue;
            }
            self.remember_session(session, prices);
            for (key, group) in group_answers(answers, &mut pricing, prices) {
                self.fold_group(session, key, &group);
            }
        }
    }

    fn remember_session(&mut self, session: &Session, prices: &PriceTable) {
        self.sessions
            .entry((session.provider(), session.id().to_string()))
            .or_insert_with(|| LedgerSession {
                provider: session.provider(),
                id: session.id().to_string(),
                name: session.name(),
                model: session.model().map(|model| model_label(prices, model)),
                last_activity: session.last_activity(),
                hidden: session.hidden(),
            });
    }

    fn fold_group(&mut self, session: &Session, key: GroupKey<'_>, group: &AnswerGroup) {
        let (model, speed, long_context) = key;
        let row_key = (
            session.provider(),
            session.id().to_string(),
            model.to_string(),
            speed,
            long_context,
        );
        let row = self.rows.entry(row_key).or_insert_with(|| LedgerRow {
            provider: session.provider(),
            session: session.id().to_string(),
            model: model.to_string(),
            speed,
            long_context,
            tokens: TokenUsage::default(),
            unreported: TokenUsage::default(),
            reported_usd: 0.0,
        });
        row.tokens = sum_tokens(row.tokens, group.tokens);
        row.unreported = sum_tokens(row.unreported, group.unreported);
        row.reported_usd += group.reported_usd;
    }

    pub fn finish(self) -> LedgerDay {
        LedgerDay {
            start: self.start,
            end: self.end,
            rows: self.rows.into_values().collect(),
            absent: BTreeSet::new(),
            sessions: self.sessions.into_values().collect(),
        }
    }
}

type GroupKey<'a> = (&'a str, Speed, bool);

#[derive(Default)]
struct AnswerGroup {
    tokens: TokenUsage,
    unreported: TokenUsage,
    reported_usd: f64,
}

impl AnswerGroup {
    fn add(&mut self, answer: &Answer<'_>) {
        self.tokens = sum_tokens(self.tokens, *answer.usage);
        match answer.reported {
            Some(reported) => self.reported_usd += reported,
            None => self.unreported = sum_tokens(self.unreported, *answer.usage),
        }
    }
}

fn group_answers<'a, 'p>(
    answers: impl Iterator<Item = Answer<'a>>,
    pricing: &mut BTreeMap<&'a str, ModelPricing<'p>>,
    prices: &'p PriceTable,
) -> BTreeMap<GroupKey<'a>, AnswerGroup> {
    let mut groups: BTreeMap<GroupKey<'a>, AnswerGroup> = BTreeMap::new();
    for answer in answers {
        let model_pricing = *pricing
            .entry(answer.model)
            .or_insert_with(|| prices.model_pricing(answer.model));
        let long_context = model_pricing.long_context(answer.usage);
        groups
            .entry((answer.model, answer.speed, long_context))
            .or_default()
            .add(&answer);
    }
    groups
}

pub fn summarize_day<'a>(
    sessions: impl Iterator<Item = &'a Session>,
    prices: &PriceTable,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> LedgerDay {
    let mut totals = DayTotals::new(start, end);
    totals.add(sessions, prices);
    totals.finish()
}

fn sum_tokens(left: TokenUsage, right: TokenUsage) -> TokenUsage {
    TokenUsage {
        input: left.input + right.input,
        output: left.output + right.output,
        cache_read: left.cache_read + right.cache_read,
        cache_write_5m: left.cache_write_5m + right.cache_write_5m,
        cache_write_1h: left.cache_write_1h + right.cache_write_1h,
    }
}

pub fn row_cost(prices: &PriceTable, row: &LedgerRow) -> f64 {
    row_cost_with(prices.model_pricing(&row.model), row)
}

pub fn row_cost_with(pricing: ModelPricing<'_>, row: &LedgerRow) -> f64 {
    pricing.cost_of_row(
        &row.tokens,
        &row.unreported,
        row.speed,
        row.long_context,
        row.reported_usd,
    )
}

impl Ledger {
    pub fn new(tiers: BTreeMap<String, u64>, filters: Vec<String>) -> Ledger {
        Ledger {
            version: LEDGER_VERSION,
            tiers,
            filters,
            days: BTreeMap::new(),
        }
    }

    pub fn fits(&self, tiers: &BTreeMap<String, u64>, filters: &[String]) -> bool {
        self.version == LEDGER_VERSION && self.tiers == *tiers && self.filters == *filters
    }

    pub fn emptied_for(&self, tiers: BTreeMap<String, u64>) -> Ledger {
        Ledger::new(tiers, self.filters.clone())
    }

    pub fn absorb(&mut self, newer: Ledger) {
        self.days.extend(newer.days);
    }

    pub fn insert(&mut self, date: NaiveDate, day: LedgerDay) {
        self.days.insert(date, day);
    }

    pub fn only(&self, keep: impl Fn(Provider) -> bool) -> Ledger {
        Ledger {
            version: self.version,
            tiers: self.tiers.clone(),
            filters: self.filters.clone(),
            days: self
                .days
                .iter()
                .map(|(date, day)| (*date, day.only(&keep)))
                .collect(),
        }
    }

    pub fn remove(&mut self, date: NaiveDate) {
        self.days.remove(&date);
    }

    pub fn stored_day<Tz: TimeZone>(&self, date: NaiveDate, tz: &Tz) -> Option<&LedgerDay> {
        let (start, end) = day_bounds(date, tz);
        self.days
            .get(&date)
            .filter(|day| day.start == start && day.end == end)
    }

    pub fn contains_day<Tz: TimeZone>(&self, date: NaiveDate, tz: &Tz) -> bool {
        self.stored_day(date, tz).is_some()
    }

    pub fn prune_before(&mut self, date: NaiveDate) {
        self.days.retain(|kept, _| *kept >= date);
    }

    pub fn drop_absent(&mut self, provider: Provider) -> bool {
        let kept = self.days.len();
        self.days.retain(|_, day| !day.is_absent(provider));
        self.days.len() != kept
    }

    pub fn len(&self) -> usize {
        self.days.len()
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    pub fn missing<Tz: TimeZone>(&self, from: NaiveDate, to: NaiveDate, tz: &Tz) -> Vec<NaiveDate> {
        let mut missing = Vec::new();
        let mut date = from;
        while date < to {
            let (start, end) = day_bounds(date, tz);
            let stored = self.days.get(&date);
            if !stored.is_some_and(|day| day.start == start && day.end == end) {
                missing.push(date);
            }
            date = next_day(date);
        }
        missing
    }

    pub fn cost(&self, prices: &PriceTable, from: NaiveDate, to: NaiveDate) -> f64 {
        self.rows_between(from, to)
            .map(|row| row_cost(prices, row))
            .sum()
    }

    pub fn costs_by_model(
        &self,
        prices: &PriceTable,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<(String, f64)> {
        let mut totals: BTreeMap<String, f64> = BTreeMap::new();
        for row in self.rows_between(from, to) {
            *totals.entry(row.model.clone()).or_default() += row_cost(prices, row);
        }
        totals.into_iter().collect()
    }

    pub fn costs_by_provider(
        &self,
        prices: &PriceTable,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<(Provider, f64)> {
        let mut totals: BTreeMap<Provider, f64> = BTreeMap::new();
        for row in self.rows_between(from, to) {
            *totals.entry(row.provider).or_default() += row_cost(prices, row);
        }
        totals.into_iter().collect()
    }

    fn rows_between(&self, from: NaiveDate, to: NaiveDate) -> impl Iterator<Item = &LedgerRow> {
        self.days
            .iter()
            .filter(move |(date, _)| **date >= from && **date < to)
            .flat_map(|(_, day)| &day.rows)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a ledger always serializes")
    }

    pub fn from_json(json: &str) -> Result<Ledger, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests;
