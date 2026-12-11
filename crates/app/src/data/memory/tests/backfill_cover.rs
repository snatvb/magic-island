use super::*;
use magic_island_core::period::memory_floor;
use magic_island_core::pricing::PriceTable;
#[cfg(unix)]
use std::fs;

const OPUS: &str = "claude-opus-5-5";
const NOW: &str = "2026-12-02T12:00:00Z";
const OLD_DAY_TIME: &str = "2026-11-22T10:01:00.000Z";
const FRESH: &str = "2026-12-02T11:00:00Z";
const BEFORE_MEMORY_WINDOW: &str = "2026-11-23T10:00:00Z";

fn old_day_answer(message_id: &str, input: u64) -> String {
    format!(
        "{}\n{}",
        prompt("2026-11-22T10:00:00.000Z"),
        assistant(OLD_DAY_TIME, message_id, OPUS, "end_turn", input, 0)
    )
}

fn backfilling_source(root: &TempRoot) -> DataSource<Utc> {
    let now = utc(NOW);
    let (_, clock) = movable_clock(now);
    root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    })
}

fn far_day_cost_after_backfill(source: &mut DataSource<Utc>) -> f64 {
    source.run_ledger_backfill_sync();
    let next_day = far_day().succ_opt().expect("the day after exists");
    let ledger = source.ledger.as_ref().expect("the ledger is loaded");
    ledger.cost(&PriceTable::embedded(), far_day(), next_day)
}

#[test]
fn a_file_the_memory_holds_is_not_read_again_by_the_backfill() {
    let root = TempRoot::new("cover-held-file");
    root.write(
        "p/mem.jsonl",
        &old_day_answer("msg_mem", 1_000_000),
        Some(epoch(FRESH)),
    );
    let mut source = backfilling_source(&root);
    source.cold_scan().expect("the scan succeeds");
    root.write(
        "p/mem.jsonl",
        &old_day_answer("msg_mem", 3_000_000),
        Some(epoch(FRESH)),
    );
    assert!(within(far_day_cost_after_backfill(&mut source), 4.0));
}

#[test]
fn a_response_the_memory_holds_is_counted_once_when_an_old_file_repeats_it() {
    let root = TempRoot::new("cover-repeated-response");
    root.write(
        "p/mem.jsonl",
        &old_day_answer("msg_shared", 1_000_000),
        Some(epoch(FRESH)),
    );
    root.write(
        "q/old.jsonl",
        &old_day_answer("msg_shared", 1_000_000),
        Some(epoch(BEFORE_MEMORY_WINDOW)),
    );
    let mut source = backfilling_source(&root);
    source.cold_scan().expect("the scan succeeds");
    assert!(within(far_day_cost_after_backfill(&mut source), 4.0));
}

#[cfg(unix)]
#[test]
fn a_file_the_memory_could_not_read_is_read_by_the_backfill() {
    use std::os::unix::fs::PermissionsExt;
    let root = TempRoot::new("cover-failed-read");
    root.write(
        "p/mem.jsonl",
        &old_day_answer("msg_mem", 1_000_000),
        Some(epoch(FRESH)),
    );
    let path = root.path.join("p/mem.jsonl");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("unreadable");
    let mut source = backfilling_source(&root);
    source.cold_scan().expect("the scan succeeds");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("readable again");
    assert!(within(far_day_cost_after_backfill(&mut source), 4.0));
}
