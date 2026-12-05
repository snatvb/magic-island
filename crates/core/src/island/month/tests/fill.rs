use crate::island::fixtures::{
    OPUS, assistant, dollars, finished, full_ledger, labels, month_sessions, push, share_prices,
    share_snapshot, share_sum, snapshot, token_sum, tokens, tz, usage, utc, within,
};
use crate::island::month::*;
use crate::island::*;
use crate::ledger::{LedgerDay, LedgerRow};
use crate::pricing::{Speed, TokenUsage};

#[test]
fn fill_month_adds_complete_ledger_days_to_the_week_money() {
    let sessions = month_sessions();
    let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    let ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
    fill_month(
        &mut snapshot,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    let expected = snapshot.week_usd
        + ledger.cost(
            &share_prices(),
            add_days(utc("2026-12-02T12:00:00Z").date_naive(), -29),
            utc("2026-11-30T00:00:00Z").date_naive(),
        );
    assert!(within(snapshot.month_usd.unwrap(), expected));
    assert!(within(
        share_sum(&snapshot.month_models),
        snapshot.month_usd.unwrap()
    ));
    assert!(within(
        share_sum(&snapshot.month_agents),
        snapshot.month_usd.unwrap()
    ));
    assert_eq!(labels(&snapshot.month_agents), ["Claude", "OpenCode"]);
}

#[test]
fn fill_month_merges_week_model_labels_with_ledger_model_labels() {
    let sessions = month_sessions();
    let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    let ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
    fill_month(
        &mut snapshot,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    let mut labels_of_month = labels(&snapshot.month_models);
    labels_of_month.sort_unstable();
    let mut labels_of_week = labels(&snapshot.week_models);
    labels_of_week.sort_unstable();
    assert_eq!(labels_of_month, labels_of_week);
}

#[test]
fn fill_month_clears_the_month_when_one_day_is_missing() {
    let sessions = month_sessions();
    let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
    ledger.remove(utc("2026-11-24T12:00:00Z").date_naive());
    fill_month(
        &mut snapshot,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    assert_eq!(snapshot.month_usd, None);
    assert!(snapshot.month_models.is_empty());
    assert!(snapshot.month_agents.is_empty());
}

#[test]
fn fill_month_ignores_days_outside_the_month_window() {
    let sessions = month_sessions();
    let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
    let outside = LedgerDay {
        start: utc("2020-01-01T00:00:00Z"),
        end: utc("2020-01-02T00:00:00Z"),
        rows: vec![LedgerRow {
            provider: Provider::Claude,
            session: "s1".to_string(),
            model: OPUS.to_string(),
            speed: Speed::Standard,
            long_context: false,
            tokens: usage(dollars(100)),
            unreported: TokenUsage::default(),
            reported_usd: 0.0,
        }],
        claude_absent: false,
        sessions: Vec::new(),
    };
    ledger.insert(utc("2026-11-02T12:00:00Z").date_naive(), outside.clone());
    ledger.insert(utc("2026-12-01T12:00:00Z").date_naive(), outside.clone());
    fill_month(
        &mut snapshot,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    let expected = snapshot.week_usd
        + ledger.cost(
            &share_prices(),
            add_days(utc("2026-12-02T12:00:00Z").date_naive(), -29),
            utc("2026-11-30T00:00:00Z").date_naive(),
        );
    assert!(within(snapshot.month_usd.unwrap(), expected));
}

#[test]
fn fill_month_dashes_the_month_while_the_memory_is_not_whole() {
    let sessions = month_sessions();
    let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
    ledger.remove(utc("2026-11-30T12:00:00Z").date_naive());
    let mut whole = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    fill_month(
        &mut whole,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    assert!(whole.month_usd.is_some());
    let mut partial = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    fill_month(
        &mut partial,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: false,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    assert_eq!(partial.month_usd, None);
    assert!(partial.month_models.is_empty());
    assert!(partial.month_agents.is_empty());
}

#[test]
fn fill_month_counts_thirty_local_days_including_the_oldest_one() {
    let now = utc("2026-12-02T18:00:00Z");
    let today = now.date_naive();
    let mut daily = Session::new(Provider::Claude, "daily".to_string());
    for offset in 0..30 {
        let date = add_days(today, -offset);
        let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
        push(
            &mut daily,
            [assistant(
                noon,
                &format!("msg_{offset}"),
                OPUS,
                true,
                dollars(1),
            )],
        );
    }
    for offset in 30..32 {
        let date = add_days(today, -offset);
        let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
        push(
            &mut daily,
            [assistant(
                noon,
                &format!("msg_old_{offset}"),
                OPUS,
                true,
                dollars(50),
            )],
        );
    }
    let sessions = vec![daily];
    let mut snapshot = share_snapshot(&sessions, "2026-12-02T18:00:00Z");
    let ledger = Ledger::new(share_prices().tiers(), Vec::new());
    let window_start = day_bounds(add_days(today, -(LEDGER_MONTH_DAYS - 1)), &tz(0)).0;
    fill_month(
        &mut snapshot,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: window_start,
            whole: true,
        },
        now,
        &tz(0),
    );
    let month = snapshot.month_usd.expect("memory holds the whole month");
    assert!(
        within(month, 30.0),
        "the month must hold every one of the thirty local days: {month}"
    );
}

#[test]
fn fill_month_stops_pricing_days_it_will_discard() {
    let sessions = month_sessions();
    let ledger = Ledger::new(share_prices().tiers(), Vec::new());
    let for_memory = |whole: bool| {
        SUMMARIZE_CALLS.with(|calls| calls.set(0));
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-03T00:00:00Z"),
                whole,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        SUMMARIZE_CALLS.with(|calls| calls.get())
    };
    assert_eq!(
        for_memory(false),
        1,
        "the scan must stop at the first day it cannot price"
    );
    assert_eq!(for_memory(true), LEDGER_MONTH_DAYS as usize);
}

#[test]
fn the_month_stays_unknown_until_the_ledger_is_filled() {
    let busy = finished("busy", OPUS, utc("2026-12-02T09:00:00Z"), 3);
    let snapshot = snapshot(&[busy], &[], "2026-12-02T12:00:00Z", 0);
    assert!(within(snapshot.week_usd, 3.0));
    assert_eq!(snapshot.month_usd, None);
    assert!(snapshot.month_models.is_empty());
    assert!(snapshot.month_agents.is_empty());
}

#[test]
fn month_token_shares_follow_stored_ledger_rows_and_memory_days() {
    let sessions = month_sessions();
    let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
    let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
    let stored_day = LedgerDay {
        start: utc("2026-11-24T00:00:00Z"),
        end: utc("2026-11-25T00:00:00Z"),
        rows: vec![LedgerRow {
            provider: Provider::Claude,
            session: "s1".to_string(),
            model: OPUS.to_string(),
            speed: Speed::Standard,
            long_context: false,
            tokens: tokens(500, 0, 0, 0, 0),
            unreported: TokenUsage::default(),
            reported_usd: 0.0,
        }],
        claude_absent: false,
        sessions: Vec::new(),
    };
    ledger.insert(utc("2026-11-24T12:00:00Z").date_naive(), stored_day);
    fill_month(
        &mut snapshot,
        sessions.iter(),
        &ledger,
        &share_prices(),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
    );
    let opus = snapshot
        .month_models
        .iter()
        .find(|share| share.label == "opus")
        .expect("opus");
    let sonnet = snapshot
        .month_models
        .iter()
        .find(|share| share.label == "sonnet")
        .expect("sonnet");
    assert_eq!(opus.tokens, 500 + dollars(1));
    assert_eq!(sonnet.tokens, dollars(1));
    assert_eq!(token_sum(&snapshot.month_agents), 500 + dollars(2));
}
