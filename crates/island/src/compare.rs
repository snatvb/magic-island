use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};

use crate::buckets::Buckets;
use magic_island_ledger::{LedgerRow, row_cost};
use magic_island_pricing::PriceTable;
use magic_island_pricing::model_name::model_label;

pub use magic_island_domain::compare::CompareQuery;

#[derive(Clone, Debug, PartialEq)]
pub struct CompareModel {
    pub model: String,
    pub usd: Option<f64>,
    pub diff_percent: Option<i64>,
    pub variants: usize,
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
    pub built_for: Option<String>,
    pub complete: bool,
    pub used: Vec<(String, f64)>,
    pub used_recently: Vec<String>,
    pub actual_usd: Option<f64>,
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
    let used = ordered_by_cost(used_totals(&buckets, prices));
    let built_for = query
        .model
        .clone()
        .filter(|model| used.iter().any(|(id, _)| id == model))
        .or_else(|| used.first().map(|(id, _)| id.clone()));
    let priced: Vec<bool> = query.against.iter().map(|x| prices.has_price(x)).collect();
    let actual_priced = built_for.as_ref().is_none_or(|id| prices.has_price(id));
    let mut totals = BucketTotals {
        actual_usd: 0.0,
        model: built_for.clone(),
    };
    let mut running_actual = 0.0;
    let mut running_models = vec![0.0; query.against.len()];
    let mut complete = true;
    let mut cumulative = Vec::new();
    for (start, rows) in buckets {
        let start_local = start.with_timezone(tz).naive_local();
        let bucket = rows.map(|rows| totals.add_rows(&rows, prices, query));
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
            actual: (actual_priced && bucket.is_some()).then_some(running_actual),
            models: (0..query.against.len())
                .map(|i| (bucket.is_some() && priced[i]).then_some(running_models[i]))
                .collect(),
        });
    }
    let actual_usd = actual_priced.then_some(totals.actual_usd);
    CompareReport {
        query: query.clone(),
        built_for,
        complete,
        used,
        used_recently: used_recently.to_vec(),
        actual_usd,
        models: query
            .against
            .iter()
            .enumerate()
            .map(|(i, x)| {
                compare_model(
                    x,
                    priced[i],
                    running_models[i],
                    actual_usd,
                    variants_of(prices, x),
                )
            })
            .collect(),
        cumulative,
    }
}

fn used_totals(buckets: &Buckets, prices: &PriceTable) -> BTreeMap<String, f64> {
    let mut totals = BTreeMap::new();
    for (_, rows) in buckets {
        if let Some(rows) = rows {
            for row in rows {
                *totals.entry(model_label(prices, &row.model)).or_default() +=
                    row_cost(prices, row);
            }
        }
    }
    totals
}

pub fn used_recently(buckets: &Buckets, prices: &PriceTable) -> Vec<String> {
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for (_, rows) in buckets {
        if let Some(rows) = rows {
            for row in rows {
                if row.tokens.processed_tokens() > 0 {
                    *totals.entry(model_label(prices, &row.model)).or_default() +=
                        row_cost(prices, row);
                }
            }
        }
    }
    ordered_by_cost(totals)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

struct BucketTotals {
    actual_usd: f64,
    model: Option<String>,
}

impl BucketTotals {
    fn add_rows(
        &mut self,
        rows: &[LedgerRow],
        prices: &PriceTable,
        query: &CompareQuery,
    ) -> (f64, Vec<f64>) {
        let mut bucket_actual = 0.0;
        let mut bucket_models = vec![0.0; query.against.len()];
        for row in rows {
            let cost = row_cost(prices, row);
            if self
                .model
                .as_ref()
                .is_none_or(|m| model_label(prices, &row.model) == *m)
            {
                self.actual_usd += cost;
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
}

fn compare_model(
    x: &str,
    priced: bool,
    usd: f64,
    actual: Option<f64>,
    variants: usize,
) -> CompareModel {
    let usd = priced.then_some(usd);
    let diff_percent = match (usd, actual) {
        (Some(usd), Some(actual)) if actual > 0.0 => {
            Some(((usd - actual) / actual * 100.0).round() as i64)
        }
        _ => None,
    };
    CompareModel {
        model: x.to_string(),
        usd,
        diff_percent,
        variants,
    }
}

fn variants_of(prices: &PriceTable, name: &str) -> usize {
    prices.group_members(name).count().max(1)
}

fn ordered_by_cost(totals: BTreeMap<String, f64>) -> Vec<(String, f64)> {
    let mut ordered: Vec<(String, f64)> = totals.into_iter().collect();
    ordered.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ordered
}

#[cfg(test)]
mod tests;
