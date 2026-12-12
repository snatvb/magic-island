use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, TimeDelta, TimeZone, Utc};

use crate::day_rows;
use magic_island_domain::period::add_days;
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::{Period, PeriodWindow, hour_start, local_hour_floor};
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::Memory;
use magic_island_ledger::{Ledger, LedgerProgress, LedgerRow, row_cost, summarize_day};
use magic_island_pricing::{PriceLookup, PriceSource, PriceTable, TokenUsage};

const HOURS: i64 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsagePeriod {
    Hours24,
    Days7,
    Days30,
}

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
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeShare {
    pub start: DateTime<Utc>,
    pub start_local: NaiveDateTime,
    pub usd: f64,
    pub processed_tokens: u64,
}

impl UsagePeriod {
    pub fn window<Tz: TimeZone>(self, now: DateTime<Utc>, tz: &Tz) -> PeriodWindow {
        let period = match self {
            UsagePeriod::Hours24 => Period::Hours24,
            UsagePeriod::Days7 => Period::Days7,
            UsagePeriod::Days30 => Period::Days30,
        };
        period.window(now, tz)
    }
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
struct Totals {
    usd: f64,
    processed_tokens: u64,
    tokens: TokenTotals,
    cost: CostByType,
    cache_savings_usd: f64,
    providers: BTreeMap<Provider, (f64, u64)>,
    models: BTreeMap<(Provider, String), (f64, u64)>,
}

impl Totals {
    fn add_rows(&mut self, prices: &PriceTable, rows: &[LedgerRow], costs: &[f64]) {
        for (row, &usd) in rows.iter().zip(costs) {
            let tokens = row.tokens.processed_tokens();
            self.usd += usd;
            self.processed_tokens += tokens;
            self.tokens.input += row.tokens.input;
            self.tokens.output += row.tokens.output;
            self.tokens.cache_write += row.tokens.cache_write_5m + row.tokens.cache_write_1h;
            self.tokens.cache_read += row.tokens.cache_read;
            let overridden = matches!(
                prices.lookup(&row.model, &TokenUsage::default()),
                PriceLookup::Priced {
                    source: PriceSource::Override,
                    ..
                }
            );
            let priced = if overridden {
                &row.tokens
            } else {
                &row.unreported
            };
            self.add_cost(prices, row, overridden, priced);
            self.cache_savings_usd += cache_savings_usd(prices, row, overridden);
            let provider = self.providers.entry(row.provider).or_default();
            provider.0 += usd;
            provider.1 += tokens;
            let model = self
                .models
                .entry((row.provider, row.model.clone()))
                .or_default();
            model.0 += usd;
            model.1 += tokens;
        }
    }

    fn add_cost(
        &mut self,
        prices: &PriceTable,
        row: &LedgerRow,
        overridden: bool,
        priced: &TokenUsage,
    ) {
        if !overridden {
            self.cost.agent_reported += row.reported_usd;
        }
        let costs = piece_costs(prices, row, overridden, priced);
        self.cost.input += costs[0];
        self.cost.output += costs[1];
        self.cost.cache_write += costs[2];
        self.cost.cache_read += costs[3];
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
    let value = |usage: TokenUsage| {
        if overridden {
            prices
                .cost_usd(&row.model, &usage, row.speed)
                .unwrap_or_default()
        } else {
            prices
                .cost_of_tokens(&row.model, &usage, row.speed, row.long_context)
                .unwrap_or_default()
        }
    };
    value(at_rate(true)) - value(at_rate(false))
}

fn piece_costs(
    prices: &PriceTable,
    row: &LedgerRow,
    overridden: bool,
    priced: &TokenUsage,
) -> [f64; 4] {
    let single = |piece: TokenUsage| {
        if overridden {
            prices
                .cost_usd(&row.model, &piece, row.speed)
                .unwrap_or_default()
        } else {
            prices
                .cost_of_tokens(&row.model, &piece, row.speed, row.long_context)
                .unwrap_or_default()
        }
    };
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
                totals.add_rows(prices, rows, &costs);
                breakdown.push(TimeShare {
                    start,
                    start_local,
                    usd: costs.iter().sum(),
                    processed_tokens: rows.iter().map(|row| row.tokens.processed_tokens()).sum(),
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
        tokens: totals.tokens,
        cost_by_type: totals.cost,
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
    totals: &BTreeMap<(Provider, String), (f64, u64)>,
    total_usd: f64,
) -> Vec<ModelShare> {
    let mut shares: Vec<ModelShare> = totals
        .iter()
        .filter(|(_, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|((provider, label), (usd, processed_tokens))| ModelShare {
            label: label.clone(),
            provider: *provider,
            usd: *usd,
            processed_tokens: *processed_tokens,
            share_percent: percent(*usd, total_usd),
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
