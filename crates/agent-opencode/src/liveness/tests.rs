use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{Liveness, ProcessProbe, is_opencode_executable};

#[test]
fn only_an_executable_named_opencode_matches() {
    let cases = [
        ("opencode", true),
        ("OpenCode", true),
        ("opencode.exe", true),
        ("/usr/local/bin/opencode", true),
        ("opencode-helper", false),
        ("myopencode", false),
    ];
    for (path, expected) in cases {
        assert_eq!(is_opencode_executable(path), expected, "{path}");
    }
}

#[test]
fn a_probe_answer_is_reused_for_two_seconds() {
    let asks = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&asks);
    let probe: ProcessProbe = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        Some(false)
    });
    let mut liveness = Liveness::new(Some(probe));
    let start = Instant::now();
    assert_eq!(liveness.running(start), Some(false));
    assert_eq!(
        liveness.running(start + Duration::from_millis(1_999)),
        Some(false)
    );
    assert_eq!(asks.load(Ordering::SeqCst), 1);
    assert_eq!(
        liveness.running(start + Duration::from_secs(2)),
        Some(false)
    );
    assert_eq!(asks.load(Ordering::SeqCst), 2);
}
