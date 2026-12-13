use std::sync::mpsc::Receiver;

use magic_island_island::usage::UsageReport;

use crate::BACKFILL_POLL;
use crate::loop_time::ManualTime;

pub(super) fn next_complete_report(rx: &Receiver<UsageReport>, time: &ManualTime) -> UsageReport {
    let mut complete = None;
    time.keep_pace_until(BACKFILL_POLL, || {
        complete = rx.try_iter().find(|report| report.complete);
        complete.is_some()
    });
    complete.expect("keep_pace_until returns only once a complete report arrived")
}
