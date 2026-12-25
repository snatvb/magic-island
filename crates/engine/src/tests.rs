mod agent_switches;
mod agents;
mod claude_scan;
mod compare;
mod data_loop;
mod ingest;
mod island_speed;
mod limits;
mod loop_files;
mod maintenance;
mod notify_filter;
mod opencode;
mod opencode_history;
mod opencode_mid_read;
mod opencode_poll;
mod opencode_totals;
mod peer_view;
mod peers;
mod prices;
mod report_requests;
mod reports;
mod snapshot_spacing;
pub(crate) mod support;
mod t3_links;
mod t3_updates;
mod temp_root;
mod usage;
use super::*;
use crate::loop_time::ManualTime;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_domain::limits::LimitKind;
use magic_island_domain::period::memory_floor;
use magic_island_island::IslandSnapshot;
use magic_island_island::{Collapsed, LimitRings};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) const LOCK_WAIT: Duration = Duration::from_millis(50);
pub(crate) use support::*;
pub(super) use temp_root::TempRoot;

pub(crate) fn claude_specs(root: &Path) -> Vec<Arc<dyn AgentSpec>> {
    let claude: Arc<dyn AgentSpec> = Arc::new(ClaudeSpec::new(root.to_path_buf(), Vec::new()));
    vec![claude]
}

pub(super) fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

pub(super) fn epoch(instant: &str) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(utc(instant).timestamp() as u64)
}

pub(super) fn movable_clock(initial: DateTime<Utc>) -> (Arc<AtomicI64>, Clock) {
    let seconds = Arc::new(AtomicI64::new(initial.timestamp()));
    let shared = Arc::clone(&seconds);
    let clock: Clock = Box::new(move || {
        DateTime::from_timestamp(shared.load(Ordering::SeqCst), 0)
            .expect("test timestamps are inside the chrono range")
    });
    (seconds, clock)
}

pub(super) fn prompt(seconds: &str) -> String {
    format!(
        r#"{{"type":"user","timestamp":"{seconds}","message":{{"role":"user","content":"Go"}}}}"#
    )
}

pub(super) fn assistant(
    seconds: &str,
    message_id: &str,
    model: &str,
    stop_reason: &str,
    input: u64,
    output: u64,
) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{seconds}","requestId":"req_1","message":{{"id":"{message_id}","model":"{model}","stop_reason":"{stop_reason}","usage":{{"input_tokens":{input},"output_tokens":{output}}}}}}}"#
    )
}

pub(super) fn opus_line(seconds: &str, message_id: &str, stop_reason: &str) -> String {
    assistant(
        seconds,
        message_id,
        "claude-opus-5-5",
        stop_reason,
        1_000_000,
        0,
    )
}

pub(super) fn within(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

pub(super) fn usage_fixture_root(name: &str) -> (TempRoot, Clock) {
    let root = TempRoot::new(name);
    let content = format!(
        "{}\n{}",
        prompt("2026-11-25T06:05:00.000Z"),
        opus_line("2026-11-25T06:06:00.000Z", "msg_a", "end_turn")
    );
    root.write("p/a.jsonl", &content, None);
    let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
    (root, clock)
}

struct LinkedFixture {
    root: TempRoot,
    opencode: PathBuf,
    t3: PathBuf,
}

fn linked_fixture(name: &str) -> LinkedFixture {
    let root = TempRoot::new(name);
    root.write(
        "p/parent.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_p", "end_turn")
        ),
        None,
    );
    let opencode = opencode_db_in(&root);
    let connection = magic_island_agent_opencode::fixtures::create_fixture_db(&opencode, true);
    magic_island_agent_opencode::fixtures::insert_session(
        &connection,
        "ses_qwen",
        ms("2026-11-25T10:02:00Z"),
        Some(ms("2026-11-25T10:04:00Z")),
        ms("2026-11-25T10:04:00Z"),
    );
    completed_opus_answer(
        &connection,
        "m1",
        "ses_qwen",
        "2026-11-25T10:02:00Z",
        "2026-11-25T10:03:00Z",
    );
    let t3 = root.path.join("statev2.sqlite");
    LinkedFixture { root, opencode, t3 }
}

fn link_qwen_to_parent(t3: &Path) {
    use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
    let connection = create_t3_db(t3);
    insert_link(
        &connection,
        &Thread {
            thread: "t-parent",
            provider: "claudeAgent",
            native_id: Some("parent"),
        },
        &Thread {
            thread: "t-qwen",
            provider: "opencode",
            native_id: Some("ses_qwen"),
        },
        "2026-11-25T10:02:00.000Z",
    );
}

fn linked_source(fixture: &LinkedFixture) -> DataSource<Utc> {
    opencode_source(&fixture.root, &fixture.opencode, "2026-11-25T10:05:00Z")
        .with_t3_busy_timeout(fixture.t3.clone(), LOCK_WAIT)
}

fn assert_one_folded_row(snapshot: &IslandSnapshot) {
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "parent");
    assert_eq!(snapshot.rows[0].provider, Provider::Claude);
    assert!(
        within(snapshot.rows[0].cost_usd, 8.0),
        "{:?}",
        snapshot.rows[0].cost_usd
    );
    assert!(within(snapshot.today_usd, 8.0), "{:?}", snapshot.today_usd);
}

fn linked_source_without_the_child(name: &str) -> (LinkedFixture, rusqlite::Connection) {
    let fixture = linked_fixture(name);
    fs::remove_file(&fixture.opencode).unwrap();
    let connection =
        magic_island_agent_opencode::fixtures::create_fixture_db(&fixture.opencode, true);
    (fixture, connection)
}

fn add_the_child(connection: &rusqlite::Connection) {
    magic_island_agent_opencode::fixtures::insert_session(
        connection,
        "ses_qwen",
        ms("2026-11-25T10:02:00Z"),
        Some(ms("2026-11-25T10:04:00Z")),
        ms("2026-11-25T10:04:00Z"),
    );
    completed_opus_answer(
        connection,
        "m1",
        "ses_qwen",
        "2026-11-25T10:02:00Z",
        "2026-11-25T10:03:00Z",
    );
}

fn claude_thread(
    thread: &'static str,
    id: &'static str,
) -> crate::t3_source::fixtures::Thread<'static> {
    crate::t3_source::fixtures::Thread {
        thread,
        provider: "claudeAgent",
        native_id: Some(id),
    }
}

pub(super) fn streaming(name: &str, last_line: &str, captured: &str) {
    let root = TempRoot::new(name);
    let path = root.path.join("p/s.jsonl");
    root.write(
        "p/s.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-29T23:59:00.000Z"),
            assistant(
                "2026-11-29T23:59:30.000Z",
                "msg_s",
                "claude-opus-5-5",
                "",
                1_000_000,
                10
            )
        ),
        Some(epoch("2026-11-29T23:59:30Z")),
    );
    let evening = utc("2026-11-29T23:59:40Z");
    let (seconds, clock) = movable_clock(evening);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-23T00:00:00Z"),
            &[],
        ),
        memory_since: memory_floor(evening, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let finish = |source: &mut DataSource<Utc>| {
        append_line(
            &path,
            &assistant(
                last_line,
                "msg_s",
                "claude-opus-5-5",
                "end_turn",
                1_000_000,
                200_000,
            ),
        );
        source.read_changed(Provider::Claude, vec![path.clone()]);
    };
    let early = last_line < captured;
    if early {
        finish(&mut source);
    }
    seconds.store(utc(captured).timestamp(), Ordering::SeqCst);
    source.maintain_ledger();
    if !early {
        finish(&mut source);
    }
    let now = utc("2026-11-30T00:35:00Z");
    seconds.store(now.timestamp(), Ordering::SeqCst);
    source.maintain_ledger();

    let expected = month_truth(&root.path, None, &Utc, now);
    let month = source.snapshot().month_usd.expect("the month is known");
    assert!(
        within(month, expected),
        "Sunday was frozen while its last answer was still streaming: month {month} vs truth {expected}"
    );
}
