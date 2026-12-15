use super::*;
use crate::buckets::{BucketScope, usage_buckets};
use crate::usage::usage_report;
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use magic_island_domain::period::{UsagePeriod, day_bounds};
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_ledger::{Ledger, LedgerDay, LedgerRow, Memory};
use magic_island_pricing::{ModelPrice, PriceSettings, PriceTable, Speed, TokenUsage};

const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const HAIKU: &str = "claude-haiku-5-5";

mod report;
mod used;

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn tz(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

fn usage(input: u64, output: u64, cache_read: u64, write_5m: u64, write_1h: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m: write_5m,
        cache_write_1h: write_1h,
    }
}

fn row(model: &str, tokens: TokenUsage, long_context: bool, speed: Speed) -> LedgerRow {
    LedgerRow {
        provider: Provider::Claude,
        session: "s".to_string(),
        model: model.to_string(),
        speed,
        long_context,
        tokens,
        unreported: tokens,
        reported_usd: 0.0,
    }
}

fn compare_prices() -> PriceTable {
    fn entry(input: f64) -> String {
        format!(
            r#"{{"input":{input},"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0,"fast_multiplier":2.0}}"#
        )
    }
    PriceTable::from_json(&format!(
        r#"{{"models":{{"{OPUS}":{},"{SONNET}":{},"{HAIKU}":{}}},"families":{{"opus":"{OPUS}","sonnet":"{SONNET}","haiku":"{HAIKU}"}},"free":["<synthetic>"]}}"#,
        entry(4.0),
        entry(1.0),
        entry(0.25)
    ))
    .expect("valid price table")
}

fn query(period: UsagePeriod, model: Option<&str>, against: &[&str]) -> CompareQuery {
    CompareQuery {
        period,
        model: model.map(str::to_string),
        against: against.iter().map(|x| x.to_string()).collect(),
    }
}

fn day(rows: Vec<LedgerRow>) -> Buckets {
    vec![(utc("2026-12-01T00:00:00Z"), Some(rows))]
}
