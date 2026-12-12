use std::collections::BTreeSet;

use crate::fixtures::{
    OPUS, assistant, dollars, finished, full_ledger, ledgered_reads, link, linked, month_snapshot,
    prices, push, push_subagent, running, token_sum, tokens, tz, utc, within,
};
use crate::rows::*;
use crate::*;
use chrono::TimeDelta;
use magic_island_domain::period::Period;
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, SessionEvent};
use magic_island_domain::turn::TurnEvent;
use magic_island_ledger::{LedgerDay, LedgerRow, LedgerSession};
use magic_island_pricing::CacheReads;
use magic_island_pricing::{Speed, TokenUsage};
use magic_island_settings::ShareWindow;

const WORK: u64 = 10_500;
const PROCESSED: u64 = 1_010_500;

fn answer(at: DateTime<Utc>, key: &str, usage: TokenUsage) -> Step {
    Step::Reply(Reply {
        at,
        key: key.to_string(),
        model: OPUS.to_string(),
        closes: false,
        usage,
        speed: Speed::Standard,
    })
}

fn session_with(id: &str, answers: &[(DateTime<Utc>, TokenUsage)]) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    let mut script = Script::default();
    for (index, (at, usage)) in answers.iter().enumerate() {
        push(
            &mut session,
            &mut script,
            [
                Step::Prompt {
                    at: *at - TimeDelta::seconds(1),
                },
                answer(*at, &format!("msg_{index}"), *usage),
            ],
        );
    }
    session
}

fn snapshot_reads(
    sessions: &[Session],
    now: &str,
    period: Period,
    cache_reads: CacheReads,
    share_window: ShareWindow,
) -> IslandSnapshot {
    let table = prices();
    let zone = tz(0);
    let limits = SnapshotLimits {
        share_window,
        ..SnapshotLimits::default()
    };
    build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices: &table,
            limits,
            now: utc(now),
            tz: &zone,
            windows: SpeedWindows::default(),
            period,
            ledger: None,
            memory: Memory::empty(),
            cache_reads,
        },
    )
}

fn row<'a>(snapshot: &'a IslandSnapshot, id: &str) -> &'a SessionRow {
    snapshot
        .rows
        .iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id} in {:?}", snapshot.rows))
}

#[test]
fn a_row_counts_its_answer_tokens_with_cache_reads_when_they_are_counted() {
    let session = session_with(
        "s",
        &[(
            utc("2026-11-30T10:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let snapshot = snapshot_reads(
        &[session],
        "2026-11-30T12:00:00Z",
        Period::Days7,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].tokens, PROCESSED);
}

#[test]
fn a_row_counts_its_answer_tokens_without_cache_reads_when_they_are_skipped() {
    let session = session_with(
        "s",
        &[(
            utc("2026-11-30T10:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let snapshot = snapshot_reads(
        &[session],
        "2026-11-30T12:00:00Z",
        Period::Days7,
        CacheReads::Skipped,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].tokens, WORK);
}

#[test]
fn row_tokens_are_the_same_with_and_without_the_weigher() {
    for (cache_reads, expected) in [
        (CacheReads::Counted, PROCESSED),
        (CacheReads::Skipped, WORK),
    ] {
        for share_window in [ShareWindow::Off, ShareWindow::Week] {
            let session = session_with(
                "s",
                &[(
                    utc("2026-11-30T10:00:00Z"),
                    tokens(500, 0, 1_000_000, 5_000, 5_000),
                )],
            );
            let snapshot = snapshot_reads(
                &[session],
                "2026-11-30T12:00:00Z",
                Period::Days7,
                cache_reads,
                share_window,
            );
            assert_eq!(snapshot.rows.len(), 1, "{share_window:?}");
            assert_eq!(snapshot.rows[0].tokens, expected, "{share_window:?}");
        }
    }
}

#[test]
fn a_rows_tokens_match_the_share_oracle_of_every_period() {
    let session = session_with(
        "s",
        &[(
            utc("2026-11-30T10:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let sessions = [session];
    let now = "2026-11-30T12:00:00Z";
    for period in [Period::Today, Period::Hours24, Period::Days7] {
        let snapshot = snapshot_reads(
            &sessions,
            now,
            period,
            CacheReads::Counted,
            ShareWindow::Off,
        );
        assert_eq!(snapshot.rows.len(), 1, "{period:?}");
        let oracle = match period {
            Period::Today => token_sum(&snapshot.today_agents),
            _ => token_sum(&snapshot.week_agents),
        };
        assert_eq!(snapshot.rows[0].tokens, oracle, "{period:?}");
        assert_eq!(snapshot.rows[0].tokens, PROCESSED, "{period:?}");
    }
    let ledger = full_ledger(&sessions, now);
    let snapshot = month_snapshot(
        &sessions,
        Some(&ledger),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        now,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].tokens, token_sum(&snapshot.month_agents));
    assert_eq!(snapshot.rows[0].tokens, PROCESSED);
}

#[test]
fn an_answer_from_yesterday_counts_over_24h_but_not_over_today() {
    let answer = || {
        session_with(
            "night",
            &[(
                utc("2026-12-01T23:58:00Z"),
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            )],
        )
    };
    let today = snapshot_reads(
        std::slice::from_ref(&answer()),
        "2026-12-02T00:03:00Z",
        Period::Today,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(today.rows.len(), 1);
    assert_eq!(row(&today, "night").tokens, 0);
    let day = snapshot_reads(
        std::slice::from_ref(&answer()),
        "2026-12-02T00:03:00Z",
        Period::Hours24,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(day.rows.len(), 1);
    assert_eq!(row(&day, "night").tokens, PROCESSED);
}

#[test]
fn an_answer_at_the_period_start_is_counted_and_one_second_earlier_is_not() {
    let exact = session_with(
        "exact",
        &[(
            utc("2026-12-02T00:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let earlier = session_with(
        "earlier",
        &[(
            utc("2026-12-01T23:59:59Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let snapshot = snapshot_reads(
        &[exact, earlier],
        "2026-12-02T00:03:00Z",
        Period::Today,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(row(&snapshot, "exact").tokens, PROCESSED);
    assert_eq!(row(&snapshot, "earlier").tokens, 0);
}

#[test]
fn a_thread_row_sums_its_members_tokens_and_keeps_its_cost() {
    let parent = finished("parent", OPUS, utc("2026-11-30T10:00:00Z"), 2);
    let worker = finished("worker", OPUS, utc("2026-11-30T10:05:00Z"), 1);
    let links = [link(
        (Provider::Claude, "worker"),
        (Provider::Claude, "parent"),
    )];
    let snapshot = linked(&[parent, worker], &links, "2026-11-30T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert!(
        within(snapshot.rows[0].cost_usd, 3.0),
        "{:?}",
        snapshot.rows[0].cost_usd
    );
    assert_eq!(snapshot.rows[0].tokens, 3_000_000);
}

#[test]
fn a_subagent_child_row_shows_its_own_tokens_and_the_parent_counts_them() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
    let mut parent_script = Script::default();
    push_subagent(
        &mut parent,
        &mut parent_script,
        "agent-a1",
        [
            Step::Prompt {
                at: now - TimeDelta::minutes(2),
            },
            assistant(
                utc("2026-12-02T11:59:00Z"),
                "msg_sub",
                OPUS,
                false,
                dollars(3),
            ),
        ],
    );
    let snapshot = snapshot_reads(
        &[parent],
        "2026-12-02T12:00:00Z",
        Period::Days7,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert!(
        within(snapshot.rows[0].cost_usd, 5.0),
        "{:?}",
        snapshot.rows[0].cost_usd
    );
    assert_eq!(snapshot.rows[0].tokens, 5_000_000);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].tokens, 3_000_000);
}

#[test]
fn a_subagent_child_row_follows_the_cache_reads_choice() {
    let now = utc("2026-12-02T12:00:00Z");
    for (cache_reads, expected) in [
        (CacheReads::Counted, PROCESSED),
        (CacheReads::Skipped, WORK),
    ] {
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        push_subagent(
            &mut parent,
            &mut Script::default(),
            "agent-a1",
            [
                Step::Prompt {
                    at: now - TimeDelta::minutes(2),
                },
                answer(
                    now - TimeDelta::minutes(1),
                    "msg_sub",
                    tokens(500, 0, 1_000_000, 5_000, 5_000),
                ),
            ],
        );
        let snapshot = snapshot_reads(
            &[parent],
            "2026-12-02T12:00:00Z",
            Period::Today,
            cache_reads,
            ShareWindow::Off,
        );
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert_eq!(children[0].tokens, expected, "{cache_reads:?}");
    }
}

#[test]
fn a_cold_month_row_shows_ledger_tokens_for_both_cache_reads_choices() {
    let ghost = session_with(
        "ghost",
        &[(
            utc("2026-12-01T12:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    for (cache_reads, expected) in [
        (CacheReads::Counted, PROCESSED),
        (CacheReads::Skipped, WORK),
    ] {
        let ledger = full_ledger(std::slice::from_ref(&ghost), "2026-12-02T12:00:00Z");
        let snapshot = ledgered_reads(
            &[],
            Some(&ledger),
            Memory {
                since: utc("2026-12-01T00:00:00Z"),
                whole: true,
            },
            "2026-12-02T12:00:00Z",
            Period::Days30,
            cache_reads,
        );
        assert_eq!(snapshot.rows.len(), 1, "{cache_reads:?}");
        assert_eq!(row(&snapshot, "ghost").tokens, expected, "{cache_reads:?}");
    }
}

#[test]
fn a_month_row_sums_its_ledger_rows_of_two_days() {
    let ghost = session_with(
        "ghost",
        &[
            (
                utc("2026-12-01T12:00:00Z"),
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
            (
                utc("2026-11-29T12:00:00Z"),
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
        ],
    );
    let ledger = full_ledger(std::slice::from_ref(&ghost), "2026-12-02T12:00:00Z");
    let snapshot = ledgered_reads(
        &[],
        Some(&ledger),
        Memory {
            since: utc("2026-11-29T00:00:00Z"),
            whole: true,
        },
        "2026-12-02T12:00:00Z",
        Period::Days30,
        CacheReads::Counted,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(row(&snapshot, "ghost").tokens, 2 * PROCESSED);
}

#[test]
fn month_rows_keep_their_tokens_per_provider_when_ids_repeat() {
    let ledger_row = |provider: Provider, usage: TokenUsage| LedgerRow {
        provider,
        session: "dup".to_string(),
        model: OPUS.to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: usage,
        unreported: TokenUsage::default(),
        reported_usd: 0.0,
    };
    let ledger_session = |provider: Provider| LedgerSession {
        provider,
        id: "dup".to_string(),
        name: "dup".to_string(),
        model: Some("opus".to_string()),
        last_activity: Some(utc("2026-12-01T12:00:00Z")),
        hidden: false,
    };
    let mut ledger = full_ledger(&[], "2026-12-02T12:00:00Z");
    ledger.insert(
        utc("2026-12-01T12:00:00Z").date_naive(),
        LedgerDay {
            start: utc("2026-12-01T00:00:00Z"),
            end: utc("2026-12-02T00:00:00Z"),
            rows: vec![
                ledger_row(Provider::Claude, tokens(500, 0, 1_000_000, 5_000, 5_000)),
                ledger_row(Provider::OpenCode, tokens(700, 0, 0, 0, 0)),
            ],
            absent: BTreeSet::new(),
            sessions: vec![
                ledger_session(Provider::Claude),
                ledger_session(Provider::OpenCode),
            ],
        },
    );
    let snapshot = ledgered_reads(
        &[],
        Some(&ledger),
        Memory {
            since: utc("2026-12-01T00:00:00Z"),
            whole: true,
        },
        "2026-12-02T12:00:00Z",
        Period::Days30,
        CacheReads::Counted,
    );
    assert_eq!(snapshot.rows.len(), 2, "{:?}", snapshot.rows);
    let claude = snapshot
        .rows
        .iter()
        .find(|r| r.provider == Provider::Claude)
        .expect("the Claude dup");
    let opencode = snapshot
        .rows
        .iter()
        .find(|r| r.provider == Provider::OpenCode)
        .expect("the OpenCode dup");
    assert_eq!(claude.tokens, PROCESSED);
    assert_eq!(opencode.tokens, 700);
}

#[test]
fn a_running_thread_member_child_row_shows_its_own_tokens() {
    let parent = finished("parent", OPUS, utc("2026-11-30T10:00:00Z"), 2);
    let worker = running("worker", OPUS, utc("2026-11-30T11:59:00Z"), 1);
    let links = [link(
        (Provider::Claude, "worker"),
        (Provider::Claude, "parent"),
    )];
    let snapshot = linked(&[parent, worker], &links, "2026-11-30T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    let children = &snapshot.rows[0].children;
    let worker = children
        .iter()
        .find(|child| child.id == "worker")
        .expect("the worker child row");
    assert_eq!(worker.tokens, 1_000_000);
}

#[test]
fn a_busy_opencode_sub_session_child_row_shows_only_its_own_tokens() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut session = Session::new(Provider::OpenCode, "ses_main".to_string());
    let mut script = Script::default();
    push(
        &mut session,
        &mut script,
        [
            Step::Prompt {
                at: now - TimeDelta::minutes(2),
            },
            answer(
                now - TimeDelta::seconds(20),
                "msg_0",
                tokens(700, 0, 0, 0, 0),
            ),
            answer(
                now - TimeDelta::seconds(10),
                "msg_1",
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
        ],
    );
    session.apply_event(SessionEvent::SubSessionAnswer {
        child: "ses_c1".to_string(),
        key: "msg_1".to_string(),
    });
    session.apply_event(SessionEvent::Turn {
        lane: Lane::Child("ses_c1".to_string()),
        event: TurnEvent::Open(now - TimeDelta::seconds(40)),
    });
    let snapshot = snapshot_reads(
        &[session],
        "2026-12-02T12:00:00Z",
        Period::Today,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].id, "ses_main/ses_c1");
    assert_eq!(children[0].tokens, PROCESSED);
}
