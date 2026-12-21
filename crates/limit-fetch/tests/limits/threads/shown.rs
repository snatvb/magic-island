use super::*;

#[test]
fn a_source_not_shown_is_never_run_and_sends_empty_limits() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("thread-hidden");
    let marker = dir.path.join("hidden-ran.txt");
    let hidden = fake(
        &dir,
        "hidden",
        &[Step::WriteFile(marker.clone(), "ran".to_string())],
    );
    let shown = answering(&dir, "shown");
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![
            source(Provider::Claude, move || Some(hidden.clone())),
            source(Provider::OpenCode, move || Some(shown.clone())),
        ],
        schedule: LimitsSchedule {
            every: Duration::from_secs(60),
            timings: quick_timings(),
        },
        sink,
        wake,
        fetching: Box::new(|_| {}),
        shown: Box::new(|provider| provider == Provider::OpenCode),
    })
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the hidden agent's event arrives");
    let second = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the shown agent's event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: Vec::new(),
            problem: None,
        }
    );
    assert_eq!(
        second,
        DataEvent::Limits {
            provider: Provider::OpenCode,
            windows: fixture_windows(),
            problem: None,
        }
    );
    assert!(!marker.exists(), "the hidden agent's CLI was run");
    drop(events);
    handle.join().expect("the thread ends");
}
