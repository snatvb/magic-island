use super::*;
use magic_island_agent_codex::CodexSpec;
use magic_island_domain::period::UsagePeriod;

const CODEX_SESSION: &str = "0195a1b2-0000-7000-8000-000000000001";

fn snapshots_of_one_usage_request(
    mut source: DataSource<Utc>,
    mut after_first_snapshot: impl FnMut(),
) -> Vec<IslandSnapshot> {
    let _ = source.cold_scan();
    let (events, receiver) = mpsc::channel();
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days7))
        .expect("the loop is listening");
    drop(events);
    let mut snapshots = Vec::new();
    run_loop(
        source,
        receiver,
        ManualTime::new(),
        loop_timings(50, 10_000),
        outputs(
            |_| {},
            |snapshot: IslandSnapshot| {
                if snapshots.is_empty() {
                    after_first_snapshot();
                }
                snapshots.push(snapshot);
            },
            |_| {},
            |_| {},
        ),
    );
    snapshots
}

fn codex_line(second: u32, kind: &str, payload: &str) -> String {
    format!(
        r#"{{"type":"{kind}","timestamp":"2026-12-01T10:00:{second:02}.000Z","payload":{payload}}}"#
    )
}

#[test]
fn a_usage_request_after_midnight_moves_the_island_to_the_new_day() {
    let root = TempRoot::new("report-request-rollover");
    root.write(
        "p/a.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-25T06:05:00.000Z"),
            opus_line("2026-11-25T06:06:00.000Z", "msg_a", "end_turn")
        ),
        None,
    );
    let (seconds, clock) = movable_clock(utc("2026-11-25T23:59:00Z"));
    let snapshots = snapshots_of_one_usage_request(root.source(clock), || {
        seconds.store(utc("2026-11-26T00:01:00Z").timestamp(), Ordering::SeqCst);
    });
    let today: Vec<f64> = snapshots
        .iter()
        .map(|snapshot| snapshot.today_usd)
        .collect();
    assert_eq!(today.len(), 2, "{today:?}");
    assert!(today[0] > 0.0, "{today:?}");
    assert_eq!(today[1], 0.0, "{today:?}");
}

#[test]
fn a_usage_request_shows_a_codex_thread_renamed_meanwhile() {
    let root = TempRoot::new("report-request-codex-rename");
    let rollout = [
        codex_line(
            0,
            "session_meta",
            &format!(r#"{{"id":"{CODEX_SESSION}","cwd":"/work/app","source":"vscode"}}"#),
        ),
        codex_line(2, "turn_context", r#"{"model":"gpt-6.2-sol","service_tier":null}"#),
        codex_line(3, "event_msg", r#"{"type":"task_started"}"#),
        codex_line(
            4,
            "token_usage_record",
            r#"{"response_id":"resp_1","usage":{"input_tokens":1000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":10}}"#,
        ),
    ]
    .join("\n");
    root.write(
        &format!("sessions/rollout-2026-12-01T10-00-00-{CODEX_SESSION}.jsonl"),
        &rollout,
        None,
    );
    let (_, clock) = movable_clock(utc("2026-12-01T10:01:00Z"));
    let source = DataSource::new(PriceTable::embedded(), clock, Utc)
        .with_agent(Arc::new(CodexSpec::new(root.path.clone())));
    let index = root.path.join("session_index.jsonl");
    let snapshots = snapshots_of_one_usage_request(source, || {
        fs::write(
            &index,
            format!(
                "{{\"id\":\"{CODEX_SESSION}\",\"thread_name\":\"Renamed thread\",\"updated_at\":\"2026-12-01T10:00:30Z\"}}\n"
            ),
        )
        .expect("the index is written");
    });
    let names: Vec<Vec<String>> = snapshots
        .iter()
        .map(|snapshot| snapshot.rows.iter().map(|row| row.name.clone()).collect())
        .collect();
    assert_eq!(
        names.last(),
        Some(&vec!["Renamed thread".to_string()]),
        "{names:?}"
    );
}
