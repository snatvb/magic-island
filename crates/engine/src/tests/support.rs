use super::*;

pub(crate) fn outputs<M, S, U, C>(
    on_maintenance: M,
    on_snapshot: S,
    on_usage: U,
    on_compare: C,
) -> Outputs<M, S, U, C>
where
    M: FnMut(&mut DataSource<Utc>),
    S: FnMut(IslandSnapshot),
    U: FnMut(UsageReport),
    C: FnMut(CompareReport),
{
    Outputs {
        on_maintenance,
        on_snapshot,
        on_usage,
        on_compare,
    }
}

pub(crate) fn spawn_loop(
    source: DataSource<Utc>,
    timings: LoopTimings,
) -> (
    Sender<DataEvent>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
    ManualTime,
) {
    let (events, receiver) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            timings,
            outputs(
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
                |_| {},
            ),
        );
    });
    (events, snapshots_rx, handle, time)
}

pub(crate) fn spawn_usage_loop(
    source: DataSource<Utc>,
) -> (
    Sender<DataEvent>,
    Receiver<UsageReport>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
    ManualTime,
) {
    let (events, receiver) = mpsc::channel();
    let (reports, reports_rx) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            loop_timings(0, 10_000),
            outputs(
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                move |report| {
                    let _ = reports.send(report);
                },
                |_| {},
            ),
        )
    });
    (events, reports_rx, snapshots_rx, handle, time)
}

pub(crate) fn spawn_loop_counting(
    source: DataSource<Utc>,
    timings: LoopTimings,
    maintenance: Arc<AtomicUsize>,
) -> (
    Sender<DataEvent>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
    ManualTime,
) {
    let (events, receiver) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            timings,
            outputs(
                move |_| {
                    maintenance.fetch_add(1, Ordering::SeqCst);
                },
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
                |_| {},
            ),
        )
    });
    (events, snapshots_rx, handle, time)
}
