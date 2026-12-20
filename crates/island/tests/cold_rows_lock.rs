use chrono::{DateTime, Duration, Utc};
use magic_island_domain::period::{Period, add_days, day_bounds};
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_island::{SessionRow, SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::{Ledger, LedgerDay, LedgerSession, Memory};
use magic_island_pricing::{CacheReads, PriceTable, Speed, TokenUsage};
use magic_island_settings::SpeedWindows;

const NOW: &str = "2026-12-16T12:00:00Z";
const HAIKU: &str = "claude-haiku-5-5";

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(NOW)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn finished_session(id: &str, at: DateTime<Utc>) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    session.apply_events(Script::default().events(
        &Lane::Main,
        Step::Reply(Reply {
            at,
            key: "m0".to_string(),
            model: HAIKU.to_string(),
            closes: true,
            usage: TokenUsage {
                input: 1_000,
                output: 100,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
        }),
    ));
    session
}

fn running_session(id: &str, since: DateTime<Utc>) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    session.apply_events(Script::default().events(&Lane::Main, Step::Prompt { at: since }));
    session
}

fn ledger_session(
    id: &str,
    name: &str,
    last_activity: DateTime<Utc>,
    hidden: bool,
) -> LedgerSession {
    LedgerSession {
        provider: Provider::Claude,
        id: id.to_string(),
        name: name.to_string(),
        model: None,
        last_activity: Some(last_activity),
        hidden,
    }
}

fn ledger_with_cold_sessions() -> Ledger {
    let prices = PriceTable::embedded();
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    let date = add_days(now().date_naive(), -1);
    let (start, end) = day_bounds(date, &Utc);
    let mut day = LedgerDay::empty(start, end);
    let days_ago = |days: i64| now() - Duration::days(days);
    day.sessions = vec![
        ledger_session("L1", "x", days_ago(1), false),
        ledger_session("late", "x", days_ago(1), false),
        ledger_session("hidden", "x", days_ago(1), true),
        ledger_session("old", "x", days_ago(40), false),
    ];
    for index in 1..=10 {
        day.sessions.push(ledger_session(
            &format!("k{index:02}"),
            "same",
            days_ago(2),
            false,
        ));
    }
    ledger.insert(date, day);
    ledger
}

#[test]
fn days30_rows_keep_running_then_latest_then_the_first_ties_of_the_cold_sessions() {
    let prices = PriceTable::embedded();
    let ledger = ledger_with_cold_sessions();
    let sessions = [
        finished_session("L1", now() - Duration::hours(3)),
        running_session("R1", now() - Duration::hours(1)),
    ];
    let snapshot = build_snapshot(
        sessions.iter(),
        SnapshotInput {
            links: &[],
            prices: &prices,
            limits: SnapshotLimits::default(),
            now: now(),
            tz: &Utc,
            windows: SpeedWindows::default(),
            period: Period::Days30,
            ledger: Some(&ledger),
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    );
    let ids: Vec<&str> = snapshot.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["R1", "L1", "late", "k01", "k02", "k03", "k04", "k05"]);
}

const LIST_ROWS: usize = 8;

fn days30_rows(sessions: &[Session], ledger: &Ledger) -> Vec<SessionRow> {
    let prices = PriceTable::embedded();
    build_snapshot(
        sessions.iter(),
        SnapshotInput {
            links: &[],
            prices: &prices,
            limits: SnapshotLimits::default(),
            now: now(),
            tz: &Utc,
            windows: SpeedWindows::default(),
            period: Period::Days30,
            ledger: Some(ledger),
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    )
    .rows
}

fn ledger_with_tied_cold_sessions() -> Ledger {
    let prices = PriceTable::embedded();
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    let date = add_days(now().date_naive(), -1);
    let (start, end) = day_bounds(date, &Utc);
    let mut day = LedgerDay::empty(start, end);
    let tied_at = now() - Duration::days(2);
    day.sessions = (0..10)
        .map(|index| {
            ledger_session(
                &format!("id{index}"),
                &format!("name{}", 9 - index),
                tied_at,
                false,
            )
        })
        .collect();
    ledger.insert(date, day);
    ledger
}

#[test]
fn cold_ties_are_listed_by_name_before_the_list_is_cut() {
    let rows = days30_rows(&[], &ledger_with_tied_cold_sessions());
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        ["id9", "id8", "id7", "id6", "id5", "id4", "id3", "id2"]
    );
}

#[test]
fn the_list_fills_to_eight_rows_without_live_sessions() {
    let rows = days30_rows(&[], &ledger_with_tied_cold_sessions());
    assert_eq!(rows.len(), LIST_ROWS);
}

#[test]
fn a_newer_ledger_session_replaces_the_older_name() {
    let prices = PriceTable::embedded();
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    for (days_back, name) in [(3, "old name"), (2, "new name")] {
        let date = add_days(now().date_naive(), -days_back);
        let (start, end) = day_bounds(date, &Utc);
        let mut day = LedgerDay::empty(start, end);
        day.sessions = vec![ledger_session(
            "same",
            name,
            end - Duration::hours(1),
            false,
        )];
        ledger.insert(date, day);
    }
    let rows = days30_rows(&[], &ledger);
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["new name"]);
}
