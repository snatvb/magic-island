use super::fake_cli::{Step, TempDir, fake, one_fake_at_a_time};
use super::*;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

fn quick_timings() -> FetchTimings {
    FetchTimings {
        response: Duration::from_secs(5),
        exit_grace: Duration::from_millis(500),
    }
}

fn answering(dir: &TempDir, name: &str) -> ProbeCommand {
    fake(
        dir,
        name,
        &[Step::ReadRequest, Step::Print(ANSWER.to_string())],
    )
}

#[test]
fn the_limits_thread_reports_the_answer_and_keeps_refreshing() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("thread-answer");
    let command = answering(&dir, "answer");
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, move || Some(command.clone()))],
        LimitsSchedule {
            every: Duration::from_millis(200),
            timings: quick_timings(),
        },
        sink,
        wake,
        |_| {},
    )
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: fixture_windows(),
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

    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, move || {
            if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                Some(command.clone())
            } else {
                None
            }
        })],
        LimitsSchedule {
            every: Duration::from_millis(200),
            timings: quick_timings(),
        },
        sink,
        wake,
        |_| {},
    )
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: fixture_windows(),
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
        }
    );
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn a_thread_without_a_cli_sends_empty_limits() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();

    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, || None)],
        LimitsSchedule {
            every: Duration::from_millis(200),
            timings: quick_timings(),
        },
        sink,
        wake,
        |_| {},
    )
    .expect("the thread starts");

    let first = events
        .recv_timeout(Duration::from_secs(5))
        .expect("an event arrives");
    assert_eq!(
        first,
        DataEvent::Limits {
            provider: Provider::Claude,
            windows: Vec::new(),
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

    let handle = spawn_limits_thread(
        vec![
            source(Provider::Claude, || None),
            source(Provider::OpenCode, || None),
        ],
        LimitsSchedule {
            every: Duration::from_secs(1),
            timings: quick_timings(),
        },
        sink,
        wake,
        move |state| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(state);
            }
        },
    )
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
        }
    );
    assert_eq!(
        second,
        DataEvent::Limits {
            provider: Provider::OpenCode,
            windows: Vec::new(),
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

    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, || None)],
        LimitsSchedule {
            every: Duration::from_millis(200),
            timings: quick_timings(),
        },
        sink,
        wake,
        move |state| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(state);
            }
        },
    )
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

    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, move || Some(command.clone()))],
        LimitsSchedule {
            every: Duration::from_secs(60),
            timings: quick_timings(),
        },
        sink,
        wake,
        |_| {},
    )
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
    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, move || Some(command.clone()))],
        LimitsSchedule {
            every: Duration::from_millis(200),
            timings,
        },
        sink,
        wake,
        |_| {},
    )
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

    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, move || {
            let _ = names.send(thread::current().name().unwrap_or_default().to_string());
            None
        })],
        LimitsSchedule {
            every: Duration::from_millis(200),
            timings: quick_timings(),
        },
        sink,
        wake,
        |_| {},
    )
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

    let every = Duration::from_millis(300);
    let handle = spawn_limits_thread(
        vec![source(Provider::Claude, || None)],
        LimitsSchedule {
            every,
            timings: quick_timings(),
        },
        sink,
        wake,
        |_| {},
    )
    .expect("the thread starts");

    events
        .recv_timeout(Duration::from_secs(15))
        .expect("the first event arrives");
    events
        .recv_timeout(Duration::from_secs(15))
        .expect("the second event arrives");
    let after_second = Instant::now();
    events
        .recv_timeout(Duration::from_secs(15))
        .expect("the third event arrives");
    let gap = after_second.elapsed();
    assert!(
        gap >= Duration::from_millis(250) && gap < every + Duration::from_secs(3),
        "{gap:?}"
    );
    drop(events);
    handle.join().expect("the thread ends");
}

#[test]
fn a_queued_wake_returns_the_wait_immediately() {
    let (sender, wake) = mpsc::channel();
    sender.send(()).expect("the receiver is alive");

    let started = Instant::now();
    wait_for_wake(&wake, Duration::from_secs(2));

    assert!(
        started.elapsed() < Duration::from_millis(200),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn five_queued_wakes_return_one_wait() {
    let (sender, wake) = mpsc::channel();
    for _ in 0..5 {
        sender.send(()).expect("the receiver is alive");
    }

    let started = Instant::now();
    wait_for_wake(&wake, Duration::from_secs(2));
    let elapsed = started.elapsed();

    assert!(elapsed < Duration::from_millis(200), "{elapsed:?}");
    assert!(
        matches!(wake.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "the queue still holds wakes"
    );
}

#[test]
fn an_absent_wake_waits_the_full_interval() {
    let (_sender, wake) = mpsc::channel();

    let started = Instant::now();
    wait_for_wake(&wake, Duration::from_millis(300));

    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_wake_from_another_thread_ends_the_wait() {
    let (sender, wake) = mpsc::channel();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        let _ = sender.send(());
    });

    let started = Instant::now();
    wait_for_wake(&wake, Duration::from_secs(5));

    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_gone_sender_still_waits_the_interval() {
    let (sender, wake) = mpsc::channel();
    drop(sender);

    let started = Instant::now();
    wait_for_wake(&wake, Duration::from_millis(300));

    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_queued_wake_is_reported_as_an_explicit_trigger() {
    let (sender, wake) = mpsc::channel();
    sender.send(()).expect("the receiver is alive");

    let trigger = wait_for_wake(&wake, Duration::from_secs(2));

    assert_eq!(trigger, FetchTrigger::Explicit);
}

#[test]
fn three_queued_wakes_are_drained_as_one_explicit_trigger() {
    let (sender, wake) = mpsc::channel();
    for _ in 0..3 {
        sender.send(()).expect("the receiver is alive");
    }

    let trigger = wait_for_wake(&wake, Duration::from_secs(2));

    assert_eq!(trigger, FetchTrigger::Explicit);
    assert!(
        matches!(wake.try_recv(), Err(mpsc::TryRecvError::Empty)),
        "the queue still holds wakes"
    );
}

#[test]
fn an_absent_wake_is_reported_as_a_background_trigger() {
    let (_sender, wake) = mpsc::channel();

    let trigger = wait_for_wake(&wake, Duration::from_millis(50));

    assert_eq!(trigger, FetchTrigger::Background);
}

#[test]
fn a_gone_sender_is_reported_as_a_background_trigger() {
    let (sender, wake) = mpsc::channel();
    drop(sender);

    let trigger = wait_for_wake(&wake, Duration::from_millis(50));

    assert_eq!(trigger, FetchTrigger::Background);
}

fn reporting_thread(
    every: Duration,
    wake: mpsc::Receiver<()>,
    sink: mpsc::Sender<DataEvent>,
    reports: Arc<Mutex<Vec<FetchState>>>,
) -> thread::JoinHandle<()> {
    let seen = reports.clone();
    spawn_limits_thread(
        vec![source(Provider::Claude, || None)],
        LimitsSchedule {
            every,
            timings: quick_timings(),
        },
        sink,
        wake,
        move |state| {
            if let Ok(mut seen) = seen.lock() {
                seen.push(state);
            }
        },
    )
    .expect("the thread starts")
}

#[test]
fn the_first_fetch_reports_pending_background_before_its_event() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));

    let handle = reporting_thread(Duration::from_secs(1), wake, sink, reports.clone());

    events
        .recv_timeout(Duration::from_secs(5))
        .expect("the first event arrives");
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
fn a_wake_makes_the_next_fetch_report_pending_explicit() {
    let (sink, events) = mpsc::channel();
    let (wake_sender, wake) = mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));

    let handle = reporting_thread(Duration::from_secs(60), wake, sink, reports.clone());

    events
        .recv_timeout(Duration::from_secs(5))
        .expect("the first event arrives");
    wake_sender.send(()).expect("the thread is listening");
    events
        .recv_timeout(Duration::from_secs(5))
        .expect("the second event arrives");
    assert!(
        reports.lock().expect("reports").starts_with(&[
            FetchState::Pending(FetchTrigger::Background),
            FetchState::Idle,
            FetchState::Pending(FetchTrigger::Explicit),
            FetchState::Idle,
        ]),
        "{:?}",
        *reports.lock().expect("reports")
    );
    drop(events);
    wake_sender
        .send(())
        .expect("the thread wakes up to notice the sink is gone");
    handle.join().expect("the thread ends");
}

#[test]
fn a_timed_out_pass_reports_pending_background() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));

    let handle = reporting_thread(Duration::from_millis(200), wake, sink, reports.clone());

    events
        .recv_timeout(Duration::from_secs(5))
        .expect("the first event arrives");
    events
        .recv_timeout(Duration::from_secs(5))
        .expect("the second event arrives");
    assert!(
        reports.lock().expect("reports").starts_with(&[
            FetchState::Pending(FetchTrigger::Background),
            FetchState::Idle,
            FetchState::Pending(FetchTrigger::Background),
        ]),
        "{:?}",
        *reports.lock().expect("reports")
    );
    drop(events);
    handle.join().expect("the thread ends");
}
