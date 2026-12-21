use super::*;

fn reporting_thread(
    every: Duration,
    wake: mpsc::Receiver<()>,
    sink: mpsc::Sender<DataEvent>,
    reports: Arc<Mutex<Vec<FetchState>>>,
) -> thread::JoinHandle<()> {
    let seen = reports.clone();
    spawn_limits_thread(LimitsThread {
        sources: vec![source(Provider::Claude, || None)],
        schedule: LimitsSchedule {
            every,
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
    .expect("the thread starts")
}

#[test]
fn the_first_fetch_reports_pending_background_before_its_event() {
    let (sink, events) = mpsc::channel();
    let (_wake_sender, wake) = mpsc::channel();
    let reports = Arc::new(Mutex::new(Vec::new()));

    let handle = reporting_thread(Duration::from_millis(100), wake, sink, reports.clone());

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

    let handle = reporting_thread(Duration::from_millis(50), wake, sink, reports.clone());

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
