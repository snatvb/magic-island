use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use magic_island_island::usage::UsageReport;

pub(super) fn next_complete_report(rx: &Receiver<UsageReport>, wait: Duration) -> UsageReport {
    let deadline = Instant::now() + wait;
    loop {
        let report = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("a complete report arrives");
        if report.complete {
            return report;
        }
    }
}
