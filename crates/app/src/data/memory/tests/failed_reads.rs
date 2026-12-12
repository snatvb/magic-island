#[cfg(windows)]
use super::*;
#[cfg(windows)]
use chrono::TimeDelta;
#[cfg(windows)]
use magic_island_domain::period::memory_floor;
#[cfg(windows)]
use notify::event::RemoveKind;
#[cfg(windows)]
use std::fs;
#[cfg(windows)]
use std::sync::atomic::Ordering;

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq)]
enum LiveRead {
    Open,
    LockedOnce,
    LockedThenDeleted,
    LockedThenVanishedOnAModify,
    LockedThenWrittenAgain,
}

#[cfg(windows)]
struct LiveOutcome {
    month: Option<f64>,
    truth: f64,
    sessions: usize,
    tuesday_stored: bool,
}

#[cfg(windows)]
fn ledger_has_day(source: &DataSource<Utc>, instant: &str) -> bool {
    source
        .ledger
        .as_ref()
        .is_some_and(|ledger| ledger.contains_day(utc(instant).date_naive(), &Utc))
}

#[cfg(windows)]
fn live_read(name: &str, mode: LiveRead, days: i64) -> LiveOutcome {
    use std::os::windows::fs::OpenOptionsExt;
    let root = TempRoot::new(name);
    root.write(
        "p/mon.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-11-30T10:00:00.000Z"),
            opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
        ),
        Some(epoch("2026-11-30T10:01:00Z")),
    );
    let start = utc("2026-12-01T12:00:00Z");
    let (seconds, clock) = movable_clock(start);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-30T00:00:00Z"),
            &[],
        ),
        memory_since: memory_floor(start, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    seconds.store(utc("2026-12-01T13:00:00Z").timestamp(), Ordering::SeqCst);
    root.write(
        "p/tue.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-12-01T12:59:00.000Z"),
            opus_line("2026-12-01T13:00:00.000Z", "msg_tue", "end_turn")
        ),
        Some(epoch("2026-12-01T13:00:00Z")),
    );
    let tuesday = root.path.join("p/tue.jsonl");
    let exclusive = || {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&tuesday)
            .expect("the exclusive open succeeds")
    };
    let locked_first = mode != LiveRead::Open;
    let lock = locked_first.then(exclusive);
    source.read_changed(Provider::Claude, vec![tuesday.clone()]);
    drop(lock);
    if mode == LiveRead::LockedThenDeleted {
        fs::remove_file(&tuesday).expect("the log is deleted");
        let event = notify::Event::new(notify::EventKind::Remove(RemoveKind::File))
            .add_path(tuesday.clone());
        source.read_changed(Provider::Claude, claude_kept_paths(&event));
    }
    if mode == LiveRead::LockedThenVanishedOnAModify {
        fs::remove_file(&tuesday).expect("the log is deleted");
        source.read_changed(Provider::Claude, vec![tuesday.clone()]);
    }
    if mode == LiveRead::LockedThenWrittenAgain {
        root.write(
            "p/tue.jsonl",
            &format!(
                "{}\n{}\n{}",
                prompt("2026-12-01T12:59:00.000Z"),
                opus_line("2026-12-01T13:00:00.000Z", "msg_tue", "end_turn"),
                opus_line("2026-12-01T13:05:00.000Z", "msg_tue_2", "end_turn")
            ),
            Some(epoch("2026-12-01T13:05:00Z")),
        );
        source.read_changed(Provider::Claude, vec![tuesday.clone()]);
    }
    let mut now = utc("2026-12-01T13:00:00Z");
    for step in 0..days * 4 {
        now += TimeDelta::hours(6);
        seconds.store(now.timestamp(), Ordering::SeqCst);
        if step % 4 == 1 {
            let day = now.format("%Y-%m-%d").to_string();
            let relative = format!("p/d{step}.jsonl");
            root.write(
                &relative,
                &format!(
                    "{}\n{}",
                    prompt(&format!("{day}T11:00:00.000Z")),
                    opus_line(
                        &format!("{day}T11:01:00.000Z"),
                        &format!("msg_{step}"),
                        "end_turn"
                    )
                ),
                Some(epoch(&format!("{day}T11:01:00Z"))),
            );
            source.read_changed(Provider::Claude, vec![root.path.join(relative)]);
        }
        source.maintain_ledger();
    }
    let snapshot = source.snapshot();
    LiveOutcome {
        month: snapshot.month_usd,
        truth: month_truth(&root.path, None, &Utc, now),
        sessions: source.sessions().count(),
        tuesday_stored: ledger_has_day(&source, "2026-12-01T00:00:00Z"),
    }
}

#[cfg(windows)]
#[test]
fn a_log_locked_once_during_a_live_read_does_not_dash_the_month_for_good() {
    let outcome = live_read("live-locked", LiveRead::LockedOnce, 21);
    assert!(
        outcome.month.is_some(),
        "one failed read of a log that is never written again keeps the 30 days a dash for 21 days"
    );
}

#[cfg(windows)]
#[test]
fn a_deleted_log_after_a_failed_read_does_not_dash_the_month() {
    let outcome = live_read("live-deleted", LiveRead::LockedThenDeleted, 21);
    assert!(
        outcome.month.is_some_and(|usd| within(usd, outcome.truth)),
        "a deleted log stays a failed read: 30 days {:?}, truth {}",
        outcome.month,
        outcome.truth
    );
}

#[cfg(windows)]
#[test]
fn a_failed_live_read_is_not_counted_short() {
    let outcome = live_read("live-short", LiveRead::LockedOnce, 3);
    assert!(
        outcome.month.is_none_or(|usd| within(usd, outcome.truth)),
        "a log the live read could not open was counted short: 30 days {:?}, truth {}",
        outcome.month,
        outcome.truth
    );
}

#[cfg(windows)]
#[test]
fn a_failed_log_written_again_brings_the_month_back() {
    let outcome = live_read("live-rewritten", LiveRead::LockedThenWrittenAgain, 3);
    assert!(
        outcome.month.is_some_and(|usd| within(usd, outcome.truth)) && outcome.tuesday_stored,
        "a successful re-read did not clear the failure: 30 days {:?}, truth {}",
        outcome.month,
        outcome.truth
    );
}

#[cfg(windows)]
#[test]
fn a_failed_log_that_vanishes_before_its_next_read_brings_the_month_back() {
    let outcome = live_read("live-vanished", LiveRead::LockedThenVanishedOnAModify, 3);
    assert!(
        outcome.month.is_some_and(|usd| within(usd, outcome.truth)),
        "a vanished log stayed a failed read: 30 days {:?}, truth {}",
        outcome.month,
        outcome.truth
    );
}

#[cfg(windows)]
#[test]
fn a_failed_read_does_not_keep_old_sessions_in_memory() {
    let open = live_read("live-open-mem", LiveRead::Open, 21);
    let locked = live_read("live-locked-mem", LiveRead::LockedOnce, 21);
    assert!(
        locked.sessions <= open.sessions + 1,
        "a failed read holds {} sessions in memory against {}",
        locked.sessions,
        open.sessions
    );
}
