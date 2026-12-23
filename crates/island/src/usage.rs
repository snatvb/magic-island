use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};

use crate::buckets::{BucketScope, usage_buckets};
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::Memory;
use magic_island_ledger::{Ledger, LedgerProgress, LedgerRow, row_cost};
use magic_island_pricing::model_name::model_label;
use magic_island_pricing::{PriceTable, TokenUsage};

mod sum;

pub use sum::{ModelUsage, UsageParts, added_up};

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderUsage {
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
    pub split: TypeSplit,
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
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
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

fn summed_splits<'a>(splits: impl Iterator<Item = &'a TypeSplit>) -> TypeSplit {
    let mut total = TypeSplit::default();
    for split in splits {
        total.add(split);
    }
    total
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
struct UsageTotal {
    usd: f64,
    processed_tokens: u64,
    split: TypeSplit,
}

impl UsageTotal {
    fn add(&mut self, usd: f64, processed_tokens: u64, split: &TypeSplit) {
        self.usd += usd;
        self.processed_tokens = self.processed_tokens.saturating_add(processed_tokens);
        self.split.add(split);
    }

    fn is_used(&self) -> bool {
        self.usd > 0.0 || self.processed_tokens > 0
    }
}

#[derive(Default)]
struct Totals {
    all: UsageTotal,
    cache_savings_usd: f64,
    providers: BTreeMap<Provider, UsageTotal>,
    models: BTreeMap<(Provider, String), UsageTotal>,
}

impl Totals {
    fn add_rows(
        &mut self,
        prices: &PriceTable,
        rows: &[LedgerRow],
        costs: &[f64],
    ) -> Vec<TypeSplit> {
        let mut splits = Vec::with_capacity(rows.len());
        for (row, &usd) in rows.iter().zip(costs) {
            let tokens = row.tokens.processed_tokens();
            let overridden = prices.priced_by_user(&row.model);
            let split = row_split(prices, row, overridden);
            self.cache_savings_usd += cache_savings_usd(prices, row, overridden);
            self.add_used(row.provider, usd, tokens, &split);
            self.add_model(
                row.provider,
                model_label(prices, &row.model),
                usd,
                tokens,
                &split,
            );
            splits.push(split);
        }
        splits
    }

    fn add_used(&mut self, provider: Provider, usd: f64, tokens: u64, split: &TypeSplit) {
        self.all.add(usd, tokens, split);
        let used = self.providers.entry(provider).or_default();
        used.add(usd, tokens, split);
    }

    fn add_model(
        &mut self,
        provider: Provider,
        label: String,
        usd: f64,
        tokens: u64,
        split: &TypeSplit,
    ) {
        let model = self.models.entry((provider, label)).or_default();
        model.add(usd, tokens, split);
    }

    fn into_report(
        self,
        period: UsagePeriod,
        points: Vec<UsagePoint>,
        oldest_first: Vec<TimeShare>,
        complete: bool,
    ) -> UsageReport {
        UsageReport {
            period,
            points,
            complete,
            ledger: LedgerProgress::default(),
            usd: self.all.usd,
            processed_tokens: self.all.processed_tokens,
            providers: provider_shares(&self.providers, self.all.usd),
            tokens: self.all.split.tokens,
            cost_by_type: self.all.split.cost,
            cache_savings_usd: self.cache_savings_usd,
            models: model_shares(&self.models, self.all.usd),
            breakdown: oldest_first.into_iter().rev().collect(),
        }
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
    let scope = BucketScope {
        sessions: sessions.collect(),
        ledger,
        prices,
        memory,
        now,
        tz,
    };
    let buckets = usage_buckets(&scope, period);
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
                let splits = totals.add_rows(prices, rows, &costs);
                breakdown.push(TimeShare {
                    start,
                    start_local,
                    usd: costs.iter().sum(),
                    processed_tokens: rows.iter().map(|row| row.tokens.processed_tokens()).sum(),
                    split: summed_splits(splits.iter()),
                });
                Some(provider_usages(rows, &costs, &splits))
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
    totals.into_report(period, points, breakdown, complete)
}

fn provider_usages(rows: &[LedgerRow], costs: &[f64], splits: &[TypeSplit]) -> Vec<ProviderUsage> {
    let mut totals = BTreeMap::new();
    for ((row, &usd), split) in rows.iter().zip(costs).zip(splits) {
        let entry: &mut UsageTotal = totals.entry(row.provider).or_default();
        entry.add(usd, row.tokens.processed_tokens(), split);
    }
    used_providers(totals)
}

fn used_providers(totals: BTreeMap<Provider, UsageTotal>) -> Vec<ProviderUsage> {
    totals
        .into_iter()
        .filter(|(_, total)| total.is_used())
        .map(|(provider, total)| ProviderUsage {
            provider,
            usd: total.usd,
            processed_tokens: total.processed_tokens,
            split: total.split,
        })
        .collect()
}

fn provider_shares(totals: &BTreeMap<Provider, UsageTotal>, total_usd: f64) -> Vec<ProviderShare> {
    let mut shares: Vec<ProviderShare> = totals
        .iter()
        .filter(|(_, used)| used.is_used())
        .map(|(provider, used)| ProviderShare {
            provider: *provider,
            usd: used.usd,
            processed_tokens: used.processed_tokens,
            share_percent: percent(used.usd, total_usd),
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
    totals: &BTreeMap<(Provider, String), UsageTotal>,
    total_usd: f64,
) -> Vec<ModelShare> {
    let mut shares: Vec<ModelShare> = totals
        .iter()
        .filter(|(_, model)| model.is_used())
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

#[cfg(test)]
mod tests;
