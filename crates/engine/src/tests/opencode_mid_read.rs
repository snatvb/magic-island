use super::*;
use std::thread;

const LATE_READ_SESSIONS: i64 = 20;
const LATE_READ_ANSWERS_PER_SESSION: i64 = 500;
const LATE_COMMIT_ATTEMPTS: i64 = 2;
const LATE_COMMIT_DELAY: Duration = Duration::from_millis(20);

fn many_finished_opencode_sessions(writer: &rusqlite::Connection) {
    writer.execute_batch("begin").expect("the batch starts");
    for session in 0..LATE_READ_SESSIONS {
        let id = format!("s{session}");
        magic_island_agent_opencode::fixtures::insert_session(
            writer,
            &id,
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:01:00Z")),
            ms("2026-11-25T10:01:00Z"),
        );
        for answer in 0..LATE_READ_ANSWERS_PER_SESSION {
            magic_island_agent_opencode::fixtures::insert_answer(
                writer,
                &format!("m{session}_{answer:04}"),
                &id,
                "assistant",
                ms("2026-11-25T10:00:00Z"),
                ms("2026-11-25T10:00:30Z"),
                &magic_island_agent_opencode::fixtures::answer_data(
                    ms("2026-11-25T10:00:00Z"),
                    Some(ms("2026-11-25T10:00:30Z")),
                    "claude-opus-5-5",
                    1,
                    0,
                ),
            );
        }
    }
    writer.execute_batch("commit").expect("the batch commits");
}

#[test]
fn a_commit_landing_during_an_opencode_read_is_picked_up_by_the_next_poll() {
    let root = TempRoot::new("opencode-poll-mid-read");
    let db = opencode_db_in(&root);
    let writer = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    many_finished_opencode_sessions(&writer);
    let mut landed_inside_a_read = 0;
    let mut missed = Vec::new();
    for attempt in 0..LATE_COMMIT_ATTEMPTS {
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        let late_db = db.clone();
        let (go, gate) = mpsc::channel::<()>();
        let late = thread::spawn(move || {
            let late_writer = rusqlite::Connection::open(&late_db).expect("the late writer opens");
            gate.recv().expect("the read starts");
            thread::sleep(LATE_COMMIT_DELAY);
            numbered_answer(&late_writer, "s0", LATE_READ_ANSWERS_PER_SESSION + attempt);
            Instant::now()
        });
        go.send(()).unwrap();
        source.cold_scan().expect("the scan succeeds");
        let read_end = Instant::now();
        let committed = late.join().expect("the late writer ends");
        if committed < read_end {
            landed_inside_a_read += 1;
        }
        poll_agents(&mut source, poll_timings(50), &RealTime);
        let week = source.snapshot().week_usd;
        if week < 4.0 * (attempt + 1) as f64 - 0.01 {
            missed.push((attempt, week));
        }
    }
    assert!(
        landed_inside_a_read > 0,
        "no commit landed inside a read, the test proves nothing"
    );
    assert!(
        missed.is_empty(),
        "a commit made during a read was not picked up by the next poll: {missed:?}"
    );
}
