use super::*;

fn missing_claude() -> String {
    format!("claude{} not found", std::env::consts::EXE_SUFFIX)
}

#[test]
fn the_limits_thread_reports_the_answer_and_keeps_refreshing() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("thread-answer");
    let command = answering(&dir, "answer");
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, move || Some(command.clone()))],
        schedule: LimitsSchedule {
            every: Duration::from_millis(50),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: fixture_windows(),
            problem: None,
        }
    );
    let second = events
        .recv_timeout(Duration::from_secs(15))
        .expect("a second event arrives");
    assert!(matches!(second, DataEvent::Limits { .. }), "{second:?}");
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn a_lost_cli_keeps_the_last_good_answer() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("thread-cache");
    let command = answering(&dir, "answer");
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, move || {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                Some(command.clone())
            } else {
                None
            }
        })],
        schedule: LimitsSchedule {
            every: Duration::from_millis(50),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: fixture_windows(),
            problem: None,
        }
    );
    let second = events
        .recv_timeout(Duration::from_secs(15))
        .expect("a second event arrives");
    assert_eq!(
        second,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: fixture_windows(),
            problem: Some(missing_claude()),
        }
    );
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn a_thread_without_a_cli_sends_empty_limits() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, || None)],
        schedule: LimitsSchedule {
            every: Duration::from_millis(50),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(5))
        .expect("an event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: Vec::new(),
            problem: Some(missing_claude()),
        }
    );
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn two_sources_send_one_event_each_after_one_fetching_pass() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let seen = reports.clone();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![
            source(Provider::Claude, || None),
            source(Provider::OpenCode, || None),
        ],
        schedule: LimitsSchedule {
            every: Duration::from_millis(100),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(move |state| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(state);
            }
        }),
    })
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(5))
        .expect("the first event arrives");
    let second = events
        .recv_timeout(Duration::from_secs(5))
        .expect("the second event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: Vec::new(),
            problem: Some(missing_claude()),
        }
    );
    assert_eq!(
        second,
        DataEvent::Limits {
            provider: Provider::OpenCode,
            windows: Vec::new(),
            problem: Some(missing_claude()),
        }
    );
    assert_eq!(
        *reports.lock().expect("reports"),
        vec![
            FetchState::Pending(FetchTrigger::Background),
            FetchState::Idle
        ]
    );
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn the_thread_reports_each_fetch_before_sending_its_result() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));
    let seen = reports.clone();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, || None)],
        schedule: LimitsSchedule {
            every: Duration::from_millis(50),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(move |state| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(state);
            }
        }),
    })
    .expect("the thread starts");

    events
        .recv_timeout(Duration::from_secs(5))
        .expect("an event arrives");
    assert!(
        reports.lock().expect("reports").starts_with(&[
            FetchState::Pending(FetchTrigger::Background),
            FetchState::Idle
        ]),
        "a fetch is reported as started and finished before its result is sent"
    );
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn the_first_attempt_happens_before_the_first_wait() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("thread-first");
    let command = answering(&dir, "first");
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, move || Some(command.clone()))],
        schedule: LimitsSchedule {
            every: Duration::from_secs(60),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives without waiting for the interval");
    assert!(
        matches!(&first, DataEvent::Limits { windows, .. } if !windows.is_empty()),
        "{first:?}"
    );
    drop(events);
    drop(handle);
}

#[test]
fn the_thread_returns_when_the_receiver_is_gone() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("thread-drop");
    let command = answering(&dir, "answer");
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let timings = quick_timings();
    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, move || Some(command.clone()))],
        schedule: LimitsSchedule {
            every: Duration::from_millis(50),
            timings,
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives");
    drop(events);

    let started = Instant::now();
    handle.join().expect("the thread ends");
    assert!(
        started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn the_limits_thread_is_named_limits() {
    let (names, names_rx) = mpsc::channel();
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, move || {
            let _ = names.send(thread::current().name().unwrap_or_default().to_string());
            None
        })],
        schedule: LimitsSchedule {
            every: Duration::from_millis(50),
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    let name = names_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("a name arrives");
    assert_eq!(name, "limits");
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn the_limits_thread_waits_the_interval_between_attempts() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::clone(&attempts);

    let every = Duration::from_millis(50);
    let handle = spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, move || {
            started.lock().expect("attempts").push(Instant::now());
            None
        })],
        schedule: LimitsSchedule {
            every,
            timings: quick_timings(),
        },
        sink,
        wake,
        shown: Box::new(|_| true),
        fetching: Box::new(|_| {}),
    })
    .expect("the thread starts");

    for _ in 0..3 {
        events
            .recv_timeout(Duration::from_secs(15))
            .expect("an event arrives");
    }
    let instants = attempts.lock().expect("attempts").clone();
    assert!(instants.len() >= 3, "{}", instants.len());
    for pair in instants.windows(2) {
        let gap = pair[1].duration_since(pair[0]);
        assert!(gap >= every && gap < every * 10, "{gap:?}");
    }
    drop(events);
    handle.join().expect("the thread ends");
}
