use super::*;
use chrono::{FixedOffset, NaiveDateTime};
use magic_island_domain::session::AnswerRecord;
use magic_island_domain::session::Lane;
use magic_island_domain::session::script::reported_events;
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_pricing::{ModelPrice, Tier};
use std::collections::BTreeSet;

const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const HAIKU: &str = "claude-haiku-5-5";
const QWEN: &str = "gateway/qwen3.8-flash-next";

mod json;

use json::json_ledger;

mod costs;
mod day_bounds;
mod day_totals;
mod days;
mod fits;
mod sessions;
mod sync_plan;

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
}

fn offset(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

fn tz(hours: i32) -> FixedOffset {
    offset(hours)
}

fn usage(input: u64, output: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read: 0,
        cache_write_5m: 0,
        cache_write_1h: 0,
    }
}

fn claude(
    session: &mut Session,
    script: &mut Script,
    at: DateTime<Utc>,
    message_id: &str,
    model: &str,
    speed: Speed,
    tokens: TokenUsage,
) {
    session.apply_events(script.events(
        &Lane::Main,
        Step::Reply(Reply {
            at,
            key: message_id.to_string(),
            model: model.to_string(),
            closes: false,
            usage: tokens,
            speed,
        }),
    ));
}

fn opencode(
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

fn sessions() -> Vec<Session> {
    let mut claude_session = Session::new(Provider::Claude, "s1".to_string());
    let mut claude_session_script = Script::default();
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-11-30T00:00:00Z"),
        "msg_6",
        OPUS,
        Speed::Standard,
        usage(500_000, 0),
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-11-30T10:00:00Z"),
        "msg_1",
        OPUS,
        Speed::Standard,
        usage(1_000_000, 10_000),
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-11-30T11:00:00Z"),
        "msg_2",
        OPUS,
        Speed::Fast,
        usage(0, 100_000),
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-11-30T12:00:00Z"),
        "msg_3",
        HAIKU,
        Speed::Standard,
        usage(120_000, 1_000),
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-01T09:00:00Z"),
        "msg_4",
        HAIKU,
        Speed::Standard,
        usage(50_000, 2_000),
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-01T10:00:00Z"),
        "msg_5",
        SONNET,
        Speed::Standard,
        usage(0, 5),
    );
    claude(
        &mut claude_session,
        &mut claude_session_script,
        utc("2026-12-01T10:00:01Z"),
        "msg_5",
        SONNET,
        Speed::Standard,
        usage(0, 9),
    );
    let mut opencode_session = Session::new(Provider::OpenCode, "oc1".to_string());
    opencode(
        &mut opencode_session,
        utc("2026-11-30T13:00:00Z"),
        "omsg_1",
        QWEN,
        usage(1_000, 500),
        0.0123,
    );
    opencode(
        &mut opencode_session,
        utc("2026-11-30T13:30:00Z"),
        "omsg_2",
        QWEN,
        usage(2_000, 700),
        0.0,
    );
    opencode(
        &mut opencode_session,
        utc("2026-12-01T09:30:00Z"),
        "omsg_3",
        SONNET,
        usage(3_000, 400),
        0.02,
    );
    opencode(
        &mut opencode_session,
        utc("2026-12-01T00:00:00Z"),
        "omsg_4",
        QWEN,
        usage(100, 100),
        0.05,
    );
    vec![claude_session, opencode_session]
}

fn ledger_for(prices: &PriceTable, sessions: &[Session]) -> Ledger {
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    for date in [naive(2026, 11, 30), naive(2026, 12, 1)] {
        let (start, end) = day_bounds(date, &tz(0));
        let day = summarize_day(sessions.iter(), prices, start, end);
        ledger.insert(date, day);
    }
    ledger
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
}

fn absent_day() -> LedgerDay {
    let (start, end) = day_bounds(naive(2026, 12, 2), &tz(0));
    LedgerDay {
        absent: BTreeSet::from([Provider::Claude]),
        ..LedgerDay::empty(start, end)
    }
}
