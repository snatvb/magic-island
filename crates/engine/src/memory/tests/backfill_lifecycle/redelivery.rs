use super::*;

const GATE_LIMIT: Duration = Duration::from_secs(10);

struct GatedHistory {
    inner: ClaudeSpec,
    gate: Mutex<mpsc::Receiver<()>>,
}

impl GatedHistory {
    fn new(root: &Path) -> (GatedHistory, mpsc::Sender<()>) {
        let (release, gate) = mpsc::channel();
        let history = GatedHistory {
            inner: ClaudeSpec::new(root.to_path_buf(), Vec::new()),
            gate: Mutex::new(gate),
        };
        (history, release)
    }
}

impl AgentSpec for GatedHistory {
    fn provider(&self) -> Provider {
        self.inner.provider()
    }

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        let _ = self
            .gate
            .lock()
            .expect("the gate lock")
            .recv_timeout(GATE_LIMIT);
        self.inner.history(request)
    }

    fn open(&self) -> Box<dyn Agent> {
        self.inner.open()
    }
}

struct StalledHistory {
    gate: Mutex<mpsc::Receiver<()>>,
}

impl StalledHistory {
    fn new() -> (StalledHistory, mpsc::Sender<()>) {
        let (release, gate) = mpsc::channel();
        (
            StalledHistory {
                gate: Mutex::new(gate),
            },
            release,
        )
    }
}

impl AgentSpec for StalledHistory {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn history(&self, _request: HistoryRequest) -> Result<History, AgentError> {
        let _ = self
            .gate
            .lock()
            .expect("the gate lock")
            .recv_timeout(GATE_LIMIT);
        Err(AgentError::new("history stalled"))
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(QuietAgent)
    }
}

struct QuietAgent;

impl Agent for QuietAgent {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn watch(&self) -> WatchSpec {
        WatchSpec {
            folder: PathBuf::from("quiet"),
            recursive: false,
            follows_folder: false,
            filter: Arc::new(|_: ChangeKind, _: &Path| false),
            label: "quiet".to_string(),
            target: PathBuf::from("quiet"),
        }
    }

    fn present(&self) -> bool {
        true
    }

    fn absent(&self) -> bool {
        false
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(std::iter::empty())
    }

    fn read_window(&mut self, _window: ReadWindow) -> Result<ReadReport, AgentError> {
        Ok(ReadReport::default())
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, _window: ReadWindow) -> usize {
        paths.len()
    }

    fn forget_inactive(&mut self, _before: DateTime<Utc>, _now: DateTime<Utc>) -> usize {
        0
    }
}

#[test]
fn a_period_switch_before_the_backfill_lands_redelivers_the_new_period() {
    let root = TempRoot::new("usage-backfill-switch");
    root.write(
        "p/near.jsonl",
        &dated_session("2026-11-27", "msg_near"),
        Some(epoch("2026-11-27T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let (history, release) = GatedHistory::new(&root.path);
    let mut source = DataSource::new(PriceTable::embedded(), clock, Utc)
        .with_agent(Arc::new(history))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(
                now,
                &[
                    day_of("2026-11-25T00:00:00Z"),
                    day_of("2026-11-27T00:00:00Z"),
                ],
            ),
            memory_since: memory_floor(now, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days7))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the weekly report arrives");
    assert_eq!(first.period, UsagePeriod::Days7);
    assert!(first.complete, "the seven days come from memory");

    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let second = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the monthly report arrives");
    assert_eq!(second.period, UsagePeriod::Days30);
    assert!(!second.complete);

    drop(release);
    let third = time.keep_pace_until_received(&reports_rx, BACKFILL_POLL);
    assert_eq!(third.period, UsagePeriod::Days30);
    assert!(third.complete, "the stored day completes the month");
    assert!(within(third.usd, 4.0), "{}", third.usd);
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_backfill_end_that_stores_no_day_redelivers_the_report_that_moved_on() {
    let now = utc("2026-12-02T12:00:00Z");
    let (seconds, clock) = movable_clock(now);
    let (stalled, release) = StalledHistory::new();
    let source = DataSource::new(PriceTable::embedded(), clock, Utc)
        .with_agent(Arc::new(stalled))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[far_day()]),
            memory_since: memory_floor(now, &Utc),
        });
    let mut source = source;
    source.cold_scan().expect("the scan succeeds");
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first report arrives");
    assert!(
        !first.complete,
        "the missing day makes the report incomplete"
    );
    seconds.store((now + TimeDelta::days(1)).timestamp(), Ordering::SeqCst);
    release
        .send(())
        .expect("the stalled backfill waits for the release");
    let second = time.keep_pace_until_received(&reports_rx, BACKFILL_POLL);
    assert!(!second.complete);
    assert_ne!(second, first);
    drop(events);
    handle.join().expect("the loop thread ends");
}
