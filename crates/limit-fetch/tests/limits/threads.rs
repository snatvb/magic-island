use super::fake_cli::{Step, TempDir, fake, one_fake_at_a_time};
use super::*;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod reporting;
mod shown;
mod spawn;
mod wake;

fn answering(dir: &TempDir, name: &str) -> ProbeCommand {
    fake(
        dir,
        name,
        &[Step::ReadRequest, Step::Print(ANSWER.to_string())],
    )
}

fn quick_timings() -> FetchTimings {
    FetchTimings {
        response: Duration::from_secs(5),
        exit_grace: Duration::from_millis(500),
        exit_poll: FAKE_EXIT_POLL,
    }
}
