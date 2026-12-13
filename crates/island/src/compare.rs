use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};

use crate::buckets::Buckets;
use magic_island_ledger::{LedgerRow, row_cost};
use magic_island_pricing::{PriceTable, Speed, TokenUsage};

pub use magic_island_domain::compare::CompareQuery;

#[derive(Clone, Debug, PartialEq)]
pub struct CompareModel {
    pub model: String,
    pub usd: Option<f64>,
    pub diff_percent: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComparePoint {
    pub start: DateTime<Utc>,
    pub start_local: NaiveDateTime,
    pub actual: Option<f64>,
    pub models: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompareReport {
    pub query: CompareQuery,
    pub complete: bool,
    pub used: Vec<(String, f64)>,
    pub used_recently: Vec<String>,
    pub actual_usd: f64,
    pub models: Vec<CompareModel>,
    pub cumulative: Vec<ComparePoint>,
}

pub fn compare_report<Tz: TimeZone>(
    buckets: Buckets,
    prices: &PriceTable,
    query: &CompareQuery,
    used_recently: &[String],
    tz: &Tz,
) -> CompareReport {
    let priced: Vec<bool> = query
        .against
        .iter()
        .map(|x| {
            prices
                .cost_as(x, &TokenUsage::default(), Speed::Standard, false)
                .is_some()
        })
        .collect();
    let mut actual_usd = 0.0;
    let mut used_totals: BTreeMap<String, f64> = BTreeMap::new();
    let mut running_actual = 0.0;
    let mut running_models = vec![0.0; query.against.len()];
    let mut complete = true;
    let mut cumulative = Vec::new();
    for (start, rows) in buckets {
        let start_local = start.with_timezone(tz).naive_local();
        let bucket =
            rows.map(|rows| bucket_sums(&rows, prices, query, &mut actual_usd, &mut used_totals));
        if let Some((bucket_actual, bucket_models)) = &bucket {
            running_actual += bucket_actual;
            for (i, value) in bucket_models.iter().enumerate() {
                running_models[i] += value;
            }
        } else {
            complete = false;
        }
        cumulative.push(ComparePoint {
            start,
            start_local,
            actual: bucket.is_some().then_some(running_actual),
            models: (0..query.against.len())
                .map(|i| (bucket.is_some() && priced[i]).then_some(running_models[i]))
                .collect(),
        });
    }
    CompareReport {
        query: query.clone(),
        complete,
        used: ordered_by_cost(used_totals),
        used_recently: used_recently.to_vec(),
        actual_usd,
        models: query
            .against
            .iter()
            .enumerate()
            .map(|(i, x)| compare_model(x, priced[i], running_models[i], actual_usd))
            .collect(),
        cumulative,
    }
}

pub fn used_recently(buckets: &Buckets, prices: &PriceTable) -> Vec<String> {
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for (_, rows) in buckets {
        if let Some(rows) = rows {
            for row in rows {
                if row.tokens.processed_tokens() > 0 {
                    *totals.entry(row.model.clone()).or_default() += row_cost(prices, row);
                }
            }
        }
    }
    ordered_by_cost(totals)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

fn bucket_sums(
    rows: &[LedgerRow],
    prices: &PriceTable,
    query: &CompareQuery,
    actual_usd: &mut f64,
    used_totals: &mut BTreeMap<String, f64>,
) -> (f64, Vec<f64>) {
    let mut bucket_actual = 0.0;
    let mut bucket_models = vec![0.0; query.against.len()];
    for row in rows {
        let cost = row_cost(prices, row);
        *used_totals.entry(row.model.clone()).or_default() += cost;
        if query.model.as_ref().is_none_or(|m| row.model == *m) {
            *actual_usd += cost;
            bucket_actual += cost;
            for (i, x) in query.against.iter().enumerate() {
                if let Some(c) = prices.cost_as(x, &row.tokens, row.speed, row.long_context) {
                    bucket_models[i] += c;
                }
            }
        }
    }
    (bucket_actual, bucket_models)
}

fn compare_model(x: &str, priced: bool, usd: f64, actual_usd: f64) -> CompareModel {
    let usd = priced.then_some(usd);
    let diff_percent = match usd {
        Some(usd) if actual_usd > 0.0 => {
            Some(((usd - actual_usd) / actual_usd * 100.0).round() as i64)
        }
        _ => None,
    };
    CompareModel {
        model: x.to_string(),
        usd,
        diff_percent,
    }
}

fn ordered_by_cost(totals: BTreeMap<String, f64>) -> Vec<(String, f64)> {
    let mut ordered: Vec<(String, f64)> = totals.into_iter().collect();
    ordered.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ordered
}

#[cfg(test)]
mod tests;
