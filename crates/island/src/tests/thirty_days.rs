use chrono::TimeDelta;
use magic_island_domain::session::script::{Script, Step};
use std::collections::BTreeSet;

use crate::fixtures::{
    OPUS, assistant, dollars, finished, full_ledger, ledgered_in, push, share_prices, tz, usage,
    utc, within,
};
use crate::*;
use magic_island_domain::period::Period;
use magic_island_domain::period::day_bounds;
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::{Ledger, LedgerDay, LedgerRow};
use magic_island_pricing::Speed;

fn memory_from(since: &str) -> Memory {
    Memory {
        since: utc(since),
        whole: true,
    }
}

fn row<'a>(snapshot: &'a IslandSnapshot, id: &str) -> &'a SessionRow {
    snapshot
        .rows
        .iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id} in {:?}", snapshot.rows))
}

#[test]
fn a_session_known_only_to_the_ledger_is_a_cold_row_on_thirty_days() {
    let now = "2026-12-02T12:00:00Z";
    let old = finished("old", OPUS, utc("2026-11-12T10:00:00Z"), 2);
    let ledger = full_ledger(std::slice::from_ref(&old), now);
    let memory = memory_from("2026-11-26T00:00:00Z");
    let thirty = ledgered_in(&[], Some(&ledger), memory, now, Period::Days30);
    assert_eq!(thirty.rows.len(), 1, "{:?}", thirty.rows);
    let cold = &thirty.rows[0];
    assert_eq!(cold.id, "old");
    assert_eq!(cold.model, "opus");
    assert!(within(cold.cost_usd, 2.0), "{}", cold.cost_usd);
    assert_eq!(cold.running_since, None);
    assert_eq!(cold.tokens_per_second, None);
    assert!(cold.children.is_empty());
    assert_eq!(cold.last_activity, Some(utc("2026-11-12T10:00:00Z")));
    let week = ledgered_in(&[], Some(&ledger), memory, now, Period::Days7);
    assert!(week.rows.is_empty(), "{:?}", week.rows);
}

#[test]
fn a_stored_ledger_day_wins_and_memory_fills_the_days_it_lacks() {
    let now = "2026-12-02T12:00:00Z";
    let mut mixed = Session::new(Provider::Claude, "mixed".to_string());
    let mut mixed_script = Script::default();
    push(
        &mut mixed,
        &mut mixed_script,
        [
            Step::Prompt {
                at: utc("2026-11-20T09:59:00Z"),
            },
            assistant(
                utc("2026-11-20T10:00:00Z"),
                "msg_stored",
                OPUS,
                true,
                dollars(5),
            ),
            Step::Prompt {
                at: utc("2026-12-01T09:59:00Z"),
            },
            assistant(
                utc("2026-12-01T10:00:00Z"),
                "msg_memory",
                OPUS,
                true,
                dollars(1),
            ),
        ],
    );
    let day = utc("2026-11-20T12:00:00Z").date_naive();
    let (start, end) = day_bounds(day, &tz(0));
    let mut ledger = Ledger::new(share_prices().tiers(), Vec::new());
    ledger.insert(
        day,
        LedgerDay {
            start,
            end,
            rows: vec![LedgerRow {
                provider: Provider::Claude,
                session: "mixed".to_string(),
                model: OPUS.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: usage(dollars(3)),
                unreported: usage(dollars(3)),
                reported_usd: 0.0,
            }],
            absent: BTreeSet::new(),
            sessions: Vec::new(),
        },
    );
    let memory = memory_from("2026-11-03T00:00:00Z");
    let thirty = ledgered_in(
        std::slice::from_ref(&mixed),
        Some(&ledger),
        memory,
        now,
        Period::Days30,
    );
    assert!(within(row(&thirty, "mixed").cost_usd, 4.0));
    assert!(within(thirty.month_usd.unwrap(), 4.0));
}

#[test]
fn the_thirty_day_total_counts_every_session_past_the_row_cap() {
    let now = "2026-12-02T12:00:00Z";
    let sessions: Vec<Session> = (0..10)
        .map(|back| {
            finished(
                &format!("s{back}"),
                OPUS,
                utc("2026-12-02T10:00:00Z") - TimeDelta::days(back),
                1,
            )
        })
        .collect();
    let ledger = Ledger::new(share_prices().tiers(), Vec::new());
    let thirty = ledgered_in(
        &sessions,
        Some(&ledger),
        memory_from("2026-11-03T00:00:00Z"),
        now,
        Period::Days30,
    );
    assert_eq!(thirty.rows.len(), MAX_ROWS);
    let listed: f64 = thirty.rows.iter().map(|row| row.cost_usd).sum();
    assert!(within(listed, 8.0), "{listed}");
    match thirty.collapsed {
        Collapsed::Idle { usd } => assert!(within(usd.unwrap(), 10.0), "{usd:?}"),
        other => panic!("expected an idle collapse, got {other:?}"),
    }
    assert!(within(thirty.month_usd.unwrap(), 10.0));
}

#[test]
fn a_hidden_session_known_only_to_the_ledger_counts_without_a_row() {
    let now = "2026-12-02T12:00:00Z";
    let visible = finished("visible", OPUS, utc("2026-12-02T10:00:00Z"), 1);
    let mut secret = finished("secret", OPUS, utc("2026-11-20T10:00:00Z"), 3);
    secret.set_hidden();
    let ledger = full_ledger(std::slice::from_ref(&secret), now);
    let thirty = ledgered_in(
        std::slice::from_ref(&visible),
        Some(&ledger),
        memory_from("2026-11-26T00:00:00Z"),
        now,
        Period::Days30,
    );
    assert!(within(thirty.month_usd.unwrap(), 4.0));
    let ids: Vec<&str> = thirty.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["visible"]);
}

#[test]
fn an_unknown_day_leaves_the_month_empty_and_rows_keep_what_is_known() {
    let now = "2026-12-02T12:00:00Z";
    let mut kept = Session::new(Provider::Claude, "kept".to_string());
    let mut kept_script = Script::default();
    push(
        &mut kept,
        &mut kept_script,
        [
            Step::Prompt {
                at: utc("2026-11-13T09:59:00Z"),
            },
            assistant(
                utc("2026-11-13T10:00:00Z"),
                "msg_old",
                OPUS,
                true,
                dollars(2),
            ),
            Step::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant(
                utc("2026-12-02T10:00:00Z"),
                "msg_today",
                OPUS,
                true,
                dollars(1),
            ),
        ],
    );
    let mut ledger = full_ledger(std::slice::from_ref(&kept), now);
    ledger.remove(utc("2026-11-07T12:00:00Z").date_naive());
    let thirty = ledgered_in(
        std::slice::from_ref(&kept),
        Some(&ledger),
        memory_from("2026-11-26T00:00:00Z"),
        now,
        Period::Days30,
    );
    assert_eq!(thirty.month_usd, None);
    assert!(thirty.month_models.is_empty());
    assert!(within(row(&thirty, "kept").cost_usd, 3.0));
}
