mod breakdown;
mod cache_savings;
mod days;
mod hours;
mod links;
mod split;
mod sum;
mod totals;

use super::*;
use crate::{SnapshotInput, SnapshotLimits, build_snapshot};
use chrono::{FixedOffset, NaiveDate, TimeDelta};
use magic_island_domain::period::LEDGER_MONTH_DAYS;
use magic_island_domain::period::Period;
use magic_island_domain::period::{add_days, day_bounds};
use magic_island_domain::session::script::{Reply, Script, Step, reported_events};
use magic_island_domain::session::{AnswerRecord, Lane};
use magic_island_ledger::LedgerDay;
use magic_island_pricing::CacheReads;
use magic_island_pricing::{ModelPrice, PriceSettings, Speed};
use magic_island_settings::SpeedWindows;
use magic_island_testkit::Seasonal;

pub(super) const OPUS: &str = "claude-opus-5-5";
pub(super) const SONNET: &str = "claude-sonnet-5-5";
pub(super) const HAIKU: &str = "claude-haiku-5-5";
pub(super) const QWEN: &str = "qwen3.8-flash-next";

pub(super) fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

pub(super) fn tz(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

pub(super) fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
}

pub(super) fn within(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

pub(super) fn flat_prices() -> PriceTable {
    fn entry() -> &'static str {
        r#"{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}"#
    }
    PriceTable::from_json(&format!(
        r#"{{"models":{{"claude-opus-5-5":{},"claude-sonnet-5-5":{},"claude-haiku-5-5":{}}},"families":{{"opus":"claude-opus-5-5","sonnet":"claude-sonnet-5-5","haiku":"claude-haiku-5-5"}}}}"#,
        entry(),
        entry(),
        entry()
    ))
    .expect("valid price table")
}

pub(super) fn usage(
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write_5m: u64,
    cache_write_1h: u64,
) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m,
        cache_write_1h,
    }
}

pub(super) fn empty_ledger(prices: &PriceTable) -> Ledger {
    Ledger::new(prices.tiers(), Vec::new())
}

pub(super) fn holding(since: &str, whole: bool) -> Memory {
    Memory {
        since: utc(since),
        whole,
    }
}

pub(super) fn claude(
    session: &mut Session,
    script: &mut Script,
    at: DateTime<Utc>,
    message_id: &str,
    model: &str,
    dollars_in: u64,
) {
    session.apply_events(script.events(
        &Lane::Main,
        Step::Reply(Reply {
            at,
            key: message_id.to_string(),
            model: model.to_string(),
            closes: false,
            usage: usage(dollars_in * 1_000_000, 0, 0, 0, 0),
            speed: Speed::Standard,
        }),
    ));
}

pub(super) fn opencode(
    session: &mut Session,
    at: DateTime<Utc>,
    message_id: &str,
    model: &str,
    tokens: TokenUsage,
    reported: f64,
) {
    session.apply_events(reported_events(
        AnswerRecord {
            lane: Lane::Main,
            key: message_id.to_string(),
            at,
            model: model.to_string(),
            speed: Speed::Standard,
            usage: tokens,
            reported_cost: Some(reported).filter(|cost| *cost > 0.0),
            started: Some(at),
            completed: None,
        },
        None,
    ));
}

pub(super) fn ledger_row(
    provider: Provider,
    model: &str,
    tokens: TokenUsage,
    unreported: TokenUsage,
    reported_usd: f64,
    long_context: bool,
) -> LedgerRow {
    LedgerRow {
        provider,
        session: "usage-session".to_string(),
        model: model.to_string(),
        speed: Speed::Standard,
        long_context,
        tokens,
        unreported,
        reported_usd,
    }
}

pub(super) fn stored_day(ledger: &mut Ledger, date: NaiveDate, rows: Vec<LedgerRow>) {
    let (start, end) = day_bounds(date, &tz(0));
    ledger.insert(
        date,
        LedgerDay {
            rows,
            ..LedgerDay::empty(start, end)
        },
    );
}

pub(super) fn store_empty_days(ledger: &mut Ledger, from: NaiveDate, to: NaiveDate) {
    let mut date = from;
    while date <= to {
        stored_day(ledger, date, Vec::new());
        date = add_days(date, 1);
    }
}

pub(super) fn daily_session(log: &mut Script, now: DateTime<Utc>, days: i64) -> Session {
    let today = now.date_naive();
    let mut session = Session::new(Provider::Claude, "daily".to_string());
    for offset in 0..days {
        let date = add_days(today, -offset);
        let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
        claude(&mut session, log, noon, &format!("msg_{offset}"), OPUS, 1);
    }
    session
}

pub(super) fn point_at<'r>(report: &'r UsageReport, start: &str) -> &'r UsagePoint {
    report
        .points
        .iter()
        .find(|point| point.start == utc(start))
        .expect("a point at that start")
}

pub(super) fn provider_usd(point: &UsagePoint, provider: Provider) -> f64 {
    point
        .providers
        .as_ref()
        .and_then(|providers| {
            providers
                .iter()
                .find(|used| used.provider == provider)
                .map(|used| used.usd)
        })
        .unwrap_or_default()
}

pub(super) fn hour_report(sessions: &[Session], memory: Memory) -> UsageReport {
    usage_report(
        sessions.iter(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        memory,
        UsagePeriod::Hours24,
        utc("2026-12-02T12:15:00Z"),
        &tz(0),
    )
}

pub(super) fn hourly_sessions() -> Vec<Session> {
    let mut claude_session = Session::new(Provider::Claude, "s1".to_string());
    let mut claude_session_script = Script::default();
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-01T13:30:00Z"),
        "msg_c",
        OPUS,
        4,
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-11-30T23:30:00Z"),
        "msg_d",
        OPUS,
        8,
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-02T11:30:00Z"),
        "msg_a",
        OPUS,
        1,
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-02T12:05:00Z"),
        "msg_b",
        OPUS,
        2,
    );
    let mut oc = Session::new(Provider::OpenCode, "oc".to_string());
    opencode(
        &mut oc,
        utc("2026-12-02T11:45:00Z"),
        "omsg_1",
        "gateway/qwen3.8-flash-next",
        usage(1_000, 500, 0, 0, 0),
        0.0123,
    );
    vec![claude_session, oc]
}

pub(super) fn stored_report(prices: &PriceTable, rows: Vec<LedgerRow>) -> UsageReport {
    let mut ledger = empty_ledger(prices);
    store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
    stored_day(&mut ledger, naive(2026, 12, 1), rows);
    usage_report(
        std::iter::empty::<&Session>(),
        &ledger,
        prices,
        holding("2026-12-02T00:00:00Z", true),
        UsagePeriod::Days7,
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    )
}
