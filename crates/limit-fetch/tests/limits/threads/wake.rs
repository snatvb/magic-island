use super::*;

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
