use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, TimeDelta, TimeZone, Utc};

use crate::day_rows;
use magic_island_domain::period::add_days;
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::{Period, UsagePeriod, hour_start, local_hour_floor};
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::Memory;
use magic_island_ledger::{Ledger, LedgerProgress, LedgerRow, row_cost, summarize_day};
use magic_island_pricing::{PriceTable, TokenUsage};

const HOURS: i64 = 24;

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderUsage {
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsagePoint {
    pub start: DateTime<Utc>,
    pub start_local: NaiveDateTime,
    pub providers: Option<Vec<ProviderUsage>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TokenTotals {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CostByType {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    pub agent_reported: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TypeSplit {
    pub cost: CostByType,
    pub tokens: TokenTotals,
}

impl TokenTotals {
    fn add(&mut self, other: &TokenTotals) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
    }
}

impl CostByType {
    fn add(&mut self, other: &CostByType) {
        self.input += other.input;
        self.output += other.output;
        self.cache_write += other.cache_write;
        self.cache_read += other.cache_read;
        self.agent_reported += other.agent_reported;
    }
}

impl TypeSplit {
    fn add(&mut self, other: &TypeSplit) {
        self.cost.add(&other.cost);
        self.tokens.add(&other.tokens);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderShare {
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
    pub share_percent: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelShare {
    pub label: String,
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
    pub share_percent: f64,
    pub split: TypeSplit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeShare {
    pub start: DateTime<Utc>,
    pub start_local: NaiveDateTime,
    pub usd: f64,
    pub processed_tokens: u64,
    pub split: TypeSplit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageReport {
    pub period: UsagePeriod,
    pub points: Vec<UsagePoint>,
    pub complete: bool,
    pub ledger: LedgerProgress,
    pub usd: f64,
    pub processed_tokens: u64,
    pub providers: Vec<ProviderShare>,
    pub tokens: TokenTotals,
    pub cost_by_type: CostByType,
    pub cache_savings_usd: f64,
    pub models: Vec<ModelShare>,
    pub breakdown: Vec<TimeShare>,
}

#[derive(Default)]
struct ModelTotal {
    usd: f64,
    processed_tokens: u64,
    split: TypeSplit,
}

#[derive(Default)]
struct Totals {
    usd: f64,
    processed_tokens: u64,
    split: TypeSplit,
    cache_savings_usd: f64,
    providers: BTreeMap<Provider, (f64, u64)>,
    models: BTreeMap<(Provider, String), ModelTotal>,
}

impl Totals {
    fn add_rows(&mut self, prices: &PriceTable, rows: &[LedgerRow], costs: &[f64]) -> TypeSplit {
        let mut bucket = TypeSplit::default();
        for (row, &usd) in rows.iter().zip(costs) {
            let tokens = row.tokens.processed_tokens();
            let overridden = prices.priced_by_user(&row.model);
            let split = row_split(prices, row, overridden);
            self.usd += usd;
            self.processed_tokens += tokens;
            self.split.add(&split);
            bucket.add(&split);
            self.cache_savings_usd += cache_savings_usd(prices, row, overridden);
            let provider = self.providers.entry(row.provider).or_default();
            provider.0 += usd;
            provider.1 += tokens;
            let model = self
                .models
                .entry((row.provider, row.model.clone()))
                .or_default();
            model.usd += usd;
            model.processed_tokens += tokens;
            model.split.add(&split);
        }
        bucket
    }
}

fn row_split(prices: &PriceTable, row: &LedgerRow, overridden: bool) -> TypeSplit {
    let priced = if overridden {
        &row.tokens
    } else {
        &row.unreported
    };
    let [input, output, cache_write, cache_read] = piece_costs(prices, row, overridden, priced);
    TypeSplit {
        cost: CostByType {
            input,
            output,
            cache_write,
            cache_read,
            agent_reported: if overridden { 0.0 } else { row.reported_usd },
        },
        tokens: TokenTotals {
            input: row.tokens.input,
            output: row.tokens.output,
            cache_write: row.tokens.cache_write_5m + row.tokens.cache_write_1h,
            cache_read: row.tokens.cache_read,
        },
    }
}

fn cache_savings_usd(prices: &PriceTable, row: &LedgerRow, overridden: bool) -> f64 {
    if row.tokens.cache_read == 0 {
        return 0.0;
    }
    let at_rate = |as_input: bool| TokenUsage {
        input: if as_input { row.tokens.cache_read } else { 0 },
        cache_read: if as_input { 0 } else { row.tokens.cache_read },
        ..TokenUsage::default()
    };
    piece_cost(prices, row, overridden, at_rate(true))
        - piece_cost(prices, row, overridden, at_rate(false))
}

fn piece_cost(prices: &PriceTable, row: &LedgerRow, overridden: bool, piece: TokenUsage) -> f64 {
    if overridden {
        return prices.cost_of_row(&row.model, &piece, &piece, row.speed, row.long_context, 0.0);
    }
    prices
        .cost_of_tokens(&row.model, &piece, row.speed, row.long_context)
        .unwrap_or_default()
}

fn piece_costs(
    prices: &PriceTable,
    row: &LedgerRow,
    overridden: bool,
    priced: &TokenUsage,
) -> [f64; 4] {
    let single = |piece: TokenUsage| piece_cost(prices, row, overridden, piece);
    [
        single(TokenUsage {
            input: priced.input,
            ..TokenUsage::default()
        }),
        single(TokenUsage {
            output: priced.output,
            ..TokenUsage::default()
        }),
        single(TokenUsage {
            cache_write_5m: priced.cache_write_5m,
            cache_write_1h: priced.cache_write_1h,
            ..TokenUsage::default()
        }),
        single(TokenUsage {
            cache_read: priced.cache_read,
            ..TokenUsage::default()
        }),
    ]
}

pub fn usage_report<'a, Tz: TimeZone>(
    sessions: impl Iterator<Item = &'a Session>,
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    period: UsagePeriod,
    now: DateTime<Utc>,
    tz: &Tz,
) -> UsageReport {
    let sessions: Vec<&Session> = sessions.collect();
    let buckets = match period {
        UsagePeriod::Hours24 => hour_buckets(&sessions, prices, memory, now, tz),
        UsagePeriod::Days7 => {
            day_buckets(&sessions, ledger, prices, memory, Period::Days7, now, tz)
        }
        UsagePeriod::Days30 => {
            day_buckets(&sessions, ledger, prices, memory, Period::Days30, now, tz)
        }
    };
    build_report(prices, period, buckets, tz)
}

fn build_report<Tz: TimeZone>(
    prices: &PriceTable,
    period: UsagePeriod,
    buckets: Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)>,
    tz: &Tz,
) -> UsageReport {
    let mut totals = Totals::default();
    let mut points = Vec::new();
    let mut breakdown = Vec::new();
    let mut complete = true;
    for (start, rows) in buckets {
        let start_local = start.with_timezone(tz).naive_local();
        let providers = match &rows {
            Some(rows) => {
                let costs: Vec<f64> = rows.iter().map(|row| row_cost(prices, row)).collect();
                let split = totals.add_rows(prices, rows, &costs);
                breakdown.push(TimeShare {
                    start,
                    start_local,
                    usd: costs.iter().sum(),
                    processed_tokens: rows.iter().map(|row| row.tokens.processed_tokens()).sum(),
                    split,
                });
                Some(provider_usages(rows, &costs))
            }
            None => {
                complete = false;
                None
            }
        };
        points.push(UsagePoint {
            start,
            start_local,
            providers,
        });
    }
    breakdown.reverse();
    let providers = provider_shares(&totals.providers, totals.usd);
    let models = model_shares(&totals.models, totals.usd);
    UsageReport {
        period,
        points,
        complete,
        ledger: LedgerProgress::default(),
        usd: totals.usd,
        processed_tokens: totals.processed_tokens,
        providers,
        tokens: totals.split.tokens,
        cost_by_type: totals.split.cost,
        cache_savings_usd: totals.cache_savings_usd,
        models,
        breakdown,
    }
}

fn provider_usages(rows: &[LedgerRow], costs: &[f64]) -> Vec<ProviderUsage> {
    let mut totals: BTreeMap<Provider, (f64, u64)> = BTreeMap::new();
    for (row, &usd) in rows.iter().zip(costs) {
        let entry = totals.entry(row.provider).or_default();
        entry.0 += usd;
        entry.1 += row.tokens.processed_tokens();
    }
    totals
        .into_iter()
        .filter(|(_, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|(provider, (usd, processed_tokens))| ProviderUsage {
            provider,
            usd,
            processed_tokens,
        })
        .collect()
}

fn provider_shares(totals: &BTreeMap<Provider, (f64, u64)>, total_usd: f64) -> Vec<ProviderShare> {
    let mut shares: Vec<ProviderShare> = totals
        .iter()
        .filter(|(_, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|(provider, (usd, processed_tokens))| ProviderShare {
            provider: *provider,
            usd: *usd,
            processed_tokens: *processed_tokens,
            share_percent: percent(*usd, total_usd),
        })
        .collect();
    shares.sort_by(|a, b| {
        b.usd
            .total_cmp(&a.usd)
            .then_with(|| a.provider.cmp(&b.provider))
    });
    shares
}

fn model_shares(
    totals: &BTreeMap<(Provider, String), ModelTotal>,
    total_usd: f64,
) -> Vec<ModelShare> {
    let mut shares: Vec<ModelShare> = totals
        .iter()
        .filter(|(_, model)| model.usd > 0.0 || model.processed_tokens > 0)
        .map(|((provider, label), model)| ModelShare {
            label: label.clone(),
            provider: *provider,
            usd: model.usd,
            processed_tokens: model.processed_tokens,
            share_percent: percent(model.usd, total_usd),
            split: model.split,
        })
        .collect();
    shares.sort_by(|a, b| b.usd.total_cmp(&a.usd).then_with(|| a.label.cmp(&b.label)));
    shares
}

fn percent(part: f64, total: f64) -> f64 {
    if total > 0.0 {
        part / total * 100.0
    } else {
        0.0
    }
}

fn day_buckets<Tz: TimeZone>(
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    period: Period,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)> {
    let today = now.with_timezone(tz).date_naive();
    let first = period.window(now, tz).start.with_timezone(tz).date_naive();
    let days = (today - first).num_days() + 1;
    (0..days)
        .map(|offset| {
            let date = add_days(first, offset);
            let (start, _) = day_bounds(date, tz);
            (
                start,
                day_rows(sessions, ledger, prices, memory, date, today, tz),
            )
        })
        .collect()
}

fn hour_buckets<Tz: TimeZone>(
    sessions: &[&Session],
    prices: &PriceTable,
    memory: Memory,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)> {
    let current = local_hour_floor(now, tz);
    (0..HOURS)
        .rev()
        .map(|back| {
            let label = current - TimeDelta::hours(back);
            let start = hour_start(tz, label);
            let end = if back == 0 {
                now
            } else {
                hour_start(tz, label + TimeDelta::hours(1))
            };
            let known = back == 0 || (memory.whole && start >= memory.since);
            let rows =
                known.then(|| summarize_day(sessions.iter().copied(), prices, start, end).rows);
            (start, rows)
        })
        .collect()
}

#[cfg(test)]
mod tests;
