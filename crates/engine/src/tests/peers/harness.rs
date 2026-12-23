use super::super::*;

use std::sync::atomic::AtomicUsize;
use std::thread::JoinHandle;

use magic_island_agent_codex::CodexSpec;
use magic_island_domain::period::{Period, UsagePeriod};
use magic_island_island::MachineLimits;
use magic_island_island::usage::UsageParts;
use magic_island_protocol::ViewSettings;
use magic_island_settings::SpeedWindow;

pub(super) const BATCH: Duration = Duration::from_millis(20);
pub(super) const IDLE: Duration = Duration::from_secs(10);
pub(super) const MOMENT: Duration = Duration::from_millis(1);
pub(super) const HALF_OF_FIVE_SECONDS: Duration = Duration::from_millis(2_500);
pub(super) const NOON: &str = "2026-12-04T12:00:22Z";
pub(super) const CODEX_ROLLOUT: &str =
    "codex/sessions/rollout-2026-12-04T10-00-00-01a23283-ce7f-7ac0-8c41-2b6ae605893c.jsonl";
pub(super) const CODEX_START: &str = r#"{"type":"session_meta","timestamp":"2026-12-04T10:00:00.000Z","payload":{"id":"01a23283-ce7f-7ac0-8c41-2b6ae605893c","cwd":"/work/app","source":"vscode"}}
{"type":"turn_context","timestamp":"2026-12-04T10:00:02.000Z","payload":{"model":"gpt-6.2-sol","service_tier":null}}
"#;
pub(super) const CODEX_ANSWER: &str = r#"{"type":"token_usage_record","timestamp":"2026-12-04T10:00:03.000Z","payload":{"response_id":"resp_p","usage":{"input_tokens":2250000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":0}}}"#;

#[derive(Clone, Debug)]
pub(super) enum Heard {
    Own,
    OwnView(ViewSettings),
    Limits(String, Vec<MachineLimits>),
    State(String, Box<IslandSnapshot>),
    OwnUsage,
    Usage(String, UsageParts),
}

pub(super) struct HeardOutput(Sender<Heard>);

impl PeerOutput for HeardOutput {
    fn own_view(&mut self, view: ViewSettings) {
        let _ = self.0.send(Heard::OwnView(view));
    }

    fn limits(&mut self, peer: &str, limits: &[MachineLimits]) {
        let _ = self
            .0
            .send(Heard::Limits(peer.to_string(), limits.to_vec()));
    }

    fn state(&mut self, peer: &str, snapshot: &IslandSnapshot) {
        let state = Heard::State(peer.to_string(), Box::new(snapshot.clone()));
        let _ = self.0.send(state);
    }

    fn usage(&mut self, peer: &str, usage: &UsageParts) {
        let _ = self.0.send(Heard::Usage(peer.to_string(), usage.clone()));
    }
}

pub(super) fn heard_output() -> (Box<dyn PeerOutput>, Receiver<Heard>) {
    let (sender, heard) = mpsc::channel();
    (Box::new(HeardOutput(sender)), heard)
}

pub(super) fn trace(heard: &[Heard]) -> Vec<String> {
    heard
        .iter()
        .filter_map(|one| match one {
            Heard::Own => Some("own".to_string()),
            Heard::OwnView(_) => Some("own view".to_string()),
            Heard::Limits(..) | Heard::OwnUsage | Heard::Usage(..) => None,
            Heard::State(peer, _) => Some(peer.clone()),
        })
        .collect()
}

pub(super) fn state_of<'a>(heard: &'a [Heard], wanted: &str) -> &'a IslandSnapshot {
    heard
        .iter()
        .find_map(|one| match one {
            Heard::State(peer, snapshot) if peer == wanted => Some(snapshot),
            _ => None,
        })
        .expect("the peer got its snapshot")
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sync {
    On,
    Off,
}

pub(super) struct Served {
    pub(super) root: TempRoot,
    pub(super) own: SpeedWindowSwitches,
    clock: Arc<AtomicI64>,
    pub(super) clock_reads: Arc<AtomicUsize>,
    events: Sender<DataEvent>,
    heard: Receiver<Heard>,
    time: ManualTime,
    handle: JoinHandle<()>,
}

impl Served {
    pub(super) fn start(root: TempRoot, own: &ViewSettings, sync: Sync) -> Served {
        let own = own.switches();
        let (clock, read_clock) = movable_clock(utc(NOON));
        let clock_reads = Arc::new(AtomicUsize::new(0));
        let reads = Arc::clone(&clock_reads);
        let counted_clock: Clock = Box::new(move || {
            reads.fetch_add(1, Ordering::SeqCst);
            read_clock()
        });
        let mut source = scanned_source(&root, own.clone(), counted_clock);
        let (sender, heard) = mpsc::channel();
        if sync == Sync::On {
            source = source.with_peer_output(Box::new(HeardOutput(sender.clone())));
        }
        let (events, receiver) = mpsc::channel();
        let time = ManualTime::new();
        let loop_time = time.clone();
        let usage_sender = sender.clone();
        let handle = std::thread::spawn(move || {
            run_loop(
                source,
                receiver,
                loop_time,
                loop_timings(BATCH.as_millis() as u64, IDLE.as_millis() as u64),
                outputs(
                    |_| {},
                    move |_| {
                        let _ = sender.send(Heard::Own);
                    },
                    move |_| {
                        let _ = usage_sender.send(Heard::OwnUsage);
                    },
                    |_| {},
                ),
            );
        });
        time.settle();
        Served {
            root,
            own,
            clock,
            clock_reads,
            events,
            heard,
            time,
            handle,
        }
    }

    pub(super) fn started(root: TempRoot, own: &ViewSettings) -> Served {
        let served = Served::start(root, own, Sync::On);
        served.batch([DataEvent::PeersWanted(true)]);
        served
    }

    pub(super) fn hear(&self) -> Vec<Heard> {
        self.heard.try_iter().collect()
    }

    pub(super) fn batch(&self, events: impl IntoIterator<Item = DataEvent>) -> Vec<Heard> {
        for event in events {
            self.events.send(event).expect("the loop listens");
        }
        self.pass(BATCH)
    }

    pub(super) fn pass(&self, span: Duration) -> Vec<Heard> {
        self.time.run_for(span);
        self.hear()
    }

    pub(super) fn move_clock(&self, instant: &str) {
        self.clock.store(utc(instant).timestamp(), Ordering::SeqCst);
    }

    pub(super) fn append_claude_answer(&self, id: &str) -> DataEvent {
        let file = self.root.path.join("p/today.jsonl");
        append_line(
            &file,
            &opus_line("2026-12-04T11:00:00.000Z", id, "end_turn"),
        );
        changed(vec![file])
    }

    pub(super) fn append_codex_answer(&self) -> DataEvent {
        let file = self.root.path.join(CODEX_ROLLOUT);
        append_line(&file, CODEX_ANSWER);
        DataEvent::Changed {
            provider: Provider::Codex,
            paths: vec![file],
        }
    }

    pub(super) fn current_wait(&self) -> Duration {
        *self.time.waits().last().expect("the loop waits")
    }

    pub(super) fn stop(self) {
        drop(self.events);
        self.handle.join().expect("the loop thread ends");
    }
}

pub(super) fn scanned_source(
    root: &TempRoot,
    own: SpeedWindowSwitches,
    clock: Clock,
) -> DataSource<Utc> {
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(CodexSpec::new(root.path.join("codex"))))
        .with_speed_switches(own);
    source.cold_scan().expect("the scan succeeds");
    source
}

pub(super) fn finished_logs(name: &str) -> TempRoot {
    let root = TempRoot::new(name);
    let today = dated_session("2026-12-04", "msg_today");
    root.write("p/today.jsonl", &format!("{today}\n"), None);
    root.write("p/old.jsonl", &dated_session("2026-12-01", "msg_old"), None);
    root.write(CODEX_ROLLOUT, CODEX_START, None);
    root
}

pub(super) fn running_logs(name: &str) -> TempRoot {
    let root = TempRoot::new(name);
    root.write(
        "p/live.jsonl",
        &format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        ),
        None,
    );
    root
}

pub(super) fn on_period(period: Period) -> ViewSettings {
    ViewSettings {
        period,
        ..ViewSettings::default()
    }
}

pub(super) fn with_speed(speed_shown: bool, island: SpeedWindow) -> ViewSettings {
    ViewSettings {
        speed_shown,
        windows: SpeedWindowSwitches::new(island, SpeedWindow::M5).windows(),
        ..ViewSettings::default()
    }
}

pub(super) fn peer_view(peer: &str, view: Option<&ViewSettings>) -> DataEvent {
    DataEvent::PeerView {
        peer: peer.to_string(),
        view: view.cloned().map(Box::new),
    }
}

pub(super) fn asks_usage(peer: &str, period: UsagePeriod) -> DataEvent {
    DataEvent::PeerUsageRequested {
        peer: peer.to_string(),
        period,
    }
}

pub(super) fn joins(peer: &str, view: &ViewSettings) -> DataEvent {
    peer_view(peer, Some(view))
}
