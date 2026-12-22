use super::*;

use std::sync::atomic::AtomicUsize;
use std::thread::JoinHandle;

use magic_island_agent_codex::CodexSpec;
use magic_island_domain::period::Period;
use magic_island_protocol::ViewSettings;
use magic_island_settings::{AgentSwitches, IslandSpeedMode, PERIOD, SpeedWindow};

const BATCH: Duration = Duration::from_millis(20);
const IDLE: Duration = Duration::from_secs(10);
const MOMENT: Duration = Duration::from_millis(1);
const HALF_OF_FIVE_SECONDS: Duration = Duration::from_millis(2_500);
const NOON: &str = "2026-12-04T12:00:22Z";
const CODEX_ROLLOUT: &str =
    "codex/sessions/rollout-2026-12-04T10-00-00-01a23283-ce7f-7ac0-8c41-2b6ae605893c.jsonl";
const CODEX_START: &str = r#"{"type":"session_meta","timestamp":"2026-12-04T10:00:00.000Z","payload":{"id":"01a23283-ce7f-7ac0-8c41-2b6ae605893c","cwd":"/work/app","source":"vscode"}}
{"type":"turn_context","timestamp":"2026-12-04T10:00:02.000Z","payload":{"model":"gpt-6.2-sol","service_tier":null}}
"#;
const CODEX_ANSWER: &str = r#"{"type":"token_usage_record","timestamp":"2026-12-04T10:00:03.000Z","payload":{"response_id":"resp_p","usage":{"input_tokens":2250000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":0}}}"#;

#[derive(Debug)]
enum Heard {
    Own,
    OwnView(ViewSettings),
    State(String, Box<IslandSnapshot>),
}

struct HeardOutput(Sender<Heard>);

impl PeerOutput for HeardOutput {
    fn own_view(&mut self, view: ViewSettings) {
        let _ = self.0.send(Heard::OwnView(view));
    }

    fn state(&mut self, peer: &str, snapshot: IslandSnapshot) {
        let state = Heard::State(peer.to_string(), Box::new(snapshot));
        let _ = self.0.send(state);
    }
}

fn trace(heard: &[Heard]) -> Vec<String> {
    heard
        .iter()
        .map(|one| match one {
            Heard::Own => "own".to_string(),
            Heard::OwnView(_) => "own view".to_string(),
            Heard::State(peer, _) => peer.clone(),
        })
        .collect()
}

fn state_of<'a>(heard: &'a [Heard], wanted: &str) -> &'a IslandSnapshot {
    heard
        .iter()
        .find_map(|one| match one {
            Heard::State(peer, snapshot) if peer == wanted => Some(snapshot),
            _ => None,
        })
        .expect("the peer got its snapshot")
}

#[derive(Clone, Copy, PartialEq)]
enum Sync {
    On,
    Off,
}

struct Served {
    root: TempRoot,
    own: SpeedWindowSwitches,
    clock: Arc<AtomicI64>,
    clock_reads: Arc<AtomicUsize>,
    events: Sender<DataEvent>,
    heard: Receiver<Heard>,
    time: ManualTime,
    handle: JoinHandle<()>,
}

impl Served {
    fn start(root: TempRoot, own: &ViewSettings, sync: Sync) -> Served {
        let own = own.switches();
        let (clock, read_clock) = movable_clock(utc(NOON));
        let clock_reads = Arc::new(AtomicUsize::new(0));
        let reads = Arc::clone(&clock_reads);
        let mut source = root
            .source(Box::new(move || {
                reads.fetch_add(1, Ordering::SeqCst);
                read_clock()
            }))
            .with_agent(Arc::new(CodexSpec::new(root.path.join("codex"))))
            .with_speed_switches(own.clone());
        source.cold_scan().expect("the scan succeeds");
        let (sender, heard) = mpsc::channel();
        if sync == Sync::On {
            source = source.with_peer_output(Box::new(HeardOutput(sender.clone())));
        }
        let (events, receiver) = mpsc::channel();
        let time = ManualTime::new();
        let loop_time = time.clone();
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
                    |_| {},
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

    fn started(root: TempRoot, own: &ViewSettings) -> Served {
        let served = Served::start(root, own, Sync::On);
        served.hear();
        served
    }

    fn hear(&self) -> Vec<Heard> {
        self.heard.try_iter().collect()
    }

    fn batch(&self, events: impl IntoIterator<Item = DataEvent>) -> Vec<Heard> {
        for event in events {
            self.events.send(event).expect("the loop listens");
        }
        self.pass(BATCH)
    }

    fn pass(&self, span: Duration) -> Vec<Heard> {
        self.time.run_for(span);
        self.hear()
    }

    fn move_clock(&self, instant: &str) {
        self.clock.store(utc(instant).timestamp(), Ordering::SeqCst);
    }

    fn append_claude_answer(&self, id: &str) -> DataEvent {
        let file = self.root.path.join("p/today.jsonl");
        append_line(
            &file,
            &opus_line("2026-12-04T11:00:00.000Z", id, "end_turn"),
        );
        changed(vec![file])
    }

    fn append_codex_answer(&self) -> DataEvent {
        let file = self.root.path.join(CODEX_ROLLOUT);
        append_line(&file, CODEX_ANSWER);
        DataEvent::Changed {
            provider: Provider::Codex,
            paths: vec![file],
        }
    }

    fn current_wait(&self) -> Duration {
        *self.time.waits().last().expect("the loop waits")
    }

    fn stop(self) {
        drop(self.events);
        self.handle.join().expect("the loop thread ends");
    }
}

fn finished_logs(name: &str) -> TempRoot {
    let root = TempRoot::new(name);
    let today = dated_session("2026-12-04", "msg_today");
    root.write("p/today.jsonl", &format!("{today}\n"), None);
    root.write("p/old.jsonl", &dated_session("2026-12-01", "msg_old"), None);
    root.write(CODEX_ROLLOUT, CODEX_START, None);
    root
}

fn running_logs(name: &str) -> TempRoot {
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

fn on_period(period: Period) -> ViewSettings {
    ViewSettings {
        period,
        ..ViewSettings::default()
    }
}

fn with_speed(speed_shown: bool, island: SpeedWindow) -> ViewSettings {
    ViewSettings {
        speed_shown,
        windows: SpeedWindowSwitches::new(island, SpeedWindow::M5).windows(),
        ..ViewSettings::default()
    }
}

fn peer_view(peer: &str, view: Option<&ViewSettings>) -> DataEvent {
    DataEvent::PeerView {
        peer: peer.to_string(),
        view: view.cloned().map(Box::new),
    }
}

fn joins(peer: &str, view: &ViewSettings) -> DataEvent {
    peer_view(peer, Some(view))
}

#[test]
fn the_own_view_is_told_once_after_the_first_own_snapshot() {
    let own = ViewSettings {
        speed_shown: true,
        ..on_period(Period::Days7)
    };
    let served = Served::start(finished_logs("peers-start"), &own, Sync::On);

    let heard = served.hear();

    assert_eq!(trace(&heard), ["own", "own view"]);
    assert!(matches!(&heard[1], Heard::OwnView(view) if *view == own));
    served.stop();
}

#[test]
fn a_joining_peer_gets_one_snapshot_counted_with_its_view() {
    let served = Served::started(finished_logs("peers-join"), &on_period(Period::Today));

    let heard = served.batch([joins("mac", &on_period(Period::Days7))]);

    assert_eq!(trace(&heard), ["mac"]);
    let snapshot = state_of(&heard, "mac");
    assert_eq!(snapshot.period, Period::Days7);
    assert!(snapshot.rows.iter().any(|row| row.id == "old"));
    served.stop();
}

#[test]
fn two_peers_with_different_periods_each_get_their_own_snapshot_of_a_new_answer() {
    let served = Served::started(finished_logs("peers-two"), &on_period(Period::Today));
    served.batch([
        joins("mac", &on_period(Period::Days7)),
        joins("pc", &on_period(Period::Today)),
    ]);

    let heard = served.batch([served.append_claude_answer("msg_new")]);

    assert_eq!(trace(&heard), ["own", "mac", "pc"]);
    let rows = |peer: &str| state_of(&heard, peer).rows.len();
    assert_eq!((rows("mac"), rows("pc")), (2, 1));
    served.stop();
}

#[test]
fn a_change_the_peer_hides_reaches_only_the_own_snapshot() {
    let mut agents = AgentSwitches::default();
    agents.toggle_sessions(Provider::Codex.key());
    let without_codex = ViewSettings {
        agents,
        ..ViewSettings::default()
    };
    let served = Served::started(finished_logs("peers-hidden"), &ViewSettings::default());
    served.batch([joins("mac", &without_codex)]);

    let heard = served.batch([served.append_codex_answer()]);

    assert_eq!(trace(&heard), ["own"]);
    served.stop();
}

#[test]
fn every_view_a_peer_sends_is_answered_even_an_equal_one() {
    let served = Served::started(finished_logs("peers-again"), &ViewSettings::default());
    for period in [Period::Days7, Period::Days7, Period::Hours24] {
        let heard = served.batch([joins("mac", &on_period(period))]);

        assert_eq!(trace(&heard), ["mac"]);
        assert_eq!(state_of(&heard, "mac").period, period);
    }
    served.stop();
}

#[test]
fn a_peer_that_left_gets_nothing() {
    let served = Served::started(finished_logs("peers-left"), &ViewSettings::default());
    let view = ViewSettings::default();
    served.batch([joins("mac", &view)]);
    assert!(served.batch([peer_view("mac", None)]).is_empty());

    let heard = served.batch([served.append_claude_answer("msg_new")]);

    assert_eq!(trace(&heard), ["own"]);
    served.stop();
}

#[test]
fn the_last_request_of_a_peer_in_a_batch_wins() {
    let served = Served::started(finished_logs("peers-last"), &ViewSettings::default());
    let view = ViewSettings::default();

    let joined_and_left = served.batch([joins("mac", &view), peer_view("mac", None)]);
    let left_and_joined = served.batch([peer_view("mac", None), joins("mac", &view)]);

    assert!(joined_and_left.is_empty(), "{joined_and_left:?}");
    assert_eq!(trace(&left_and_joined), ["mac"]);
    served.stop();
}

#[test]
fn a_view_change_tells_the_own_view_once_and_only_when_it_differs() {
    let served = Served::started(finished_logs("peers-view"), &on_period(Period::Today));

    let unchanged = served.batch([DataEvent::ViewChanged]);
    served.own.choices().set(&PERIOD, Period::Days7);
    let changed = served.batch([DataEvent::ViewChanged]);
    let repeated = served.batch([DataEvent::ViewChanged]);

    assert!(unchanged.is_empty(), "{unchanged:?}");
    assert_eq!(trace(&changed), ["own", "own view"]);
    assert!(matches!(&changed[1], Heard::OwnView(view) if view.period == Period::Days7));
    assert!(repeated.is_empty(), "{repeated:?}");
    served.stop();
}

#[test]
fn a_price_for_a_model_nobody_used_here_changes_only_the_own_view() {
    let served = Served::started(finished_logs("peers-prices"), &ViewSettings::default());
    let prices = PriceSettings::from(qwen_price(1.0));

    let heard = served.batch([DataEvent::Prices(prices.clone())]);

    assert_eq!(trace(&heard), ["own view"]);
    assert!(matches!(&heard[0], Heard::OwnView(view) if view.prices == prices));
    served.stop();
}

#[test]
fn a_peers_speed_ticks_at_its_interval_without_the_own_snapshot() {
    let served = Served::started(
        running_logs("peers-tick"),
        &with_speed(false, SpeedWindow::M1),
    );
    let joined = served.batch([joins("mac", &with_speed(true, SpeedWindow::S5))]);
    let speed = |heard: &[Heard]| state_of(heard, "mac").live_tokens_per_second;
    assert_eq!(speed(&joined), Some(36.0));

    for (instant, expected) in [
        ("2026-12-04T12:00:23Z", Some(24.0)),
        ("2026-12-04T12:00:24Z", Some(12.0)),
        ("2026-12-04T12:01:15Z", None),
    ] {
        served.move_clock(instant);
        let early = served.pass(HALF_OF_FIVE_SECONDS - MOMENT);
        let ticked = served.pass(MOMENT);

        assert!(early.is_empty(), "{early:?}");
        assert_eq!(trace(&ticked), ["mac"], "{instant}");
        assert_eq!(speed(&ticked), expected, "{instant}");
    }
    assert!(served.current_wait() > HALF_OF_FIVE_SECONDS);
    served.stop();
}

#[test]
fn a_peer_ticking_twice_as_often_does_not_hold_back_the_own_speed() {
    let served = Served::started(
        running_logs("peers-ticks"),
        &with_speed(true, SpeedWindow::S15),
    );
    served.batch([joins("mac", &with_speed(true, SpeedWindow::S5))]);

    served.move_clock("2026-12-04T12:00:23Z");
    let first = served.pass(HALF_OF_FIVE_SECONDS);
    served.move_clock("2026-12-04T12:00:24Z");
    let second = served.pass(HALF_OF_FIVE_SECONDS);

    assert_eq!(trace(&first), ["mac"]);
    assert_eq!(trace(&second), ["own", "mac"]);
    served.stop();
}

#[test]
fn the_loop_wakes_at_the_shorter_of_the_own_and_the_peers_interval() {
    for (own, peer) in [
        (SpeedWindow::S5, SpeedWindow::M5),
        (SpeedWindow::M5, SpeedWindow::S5),
    ] {
        let served = Served::started(running_logs("peers-shorter"), &with_speed(true, own));

        served.batch([joins("mac", &with_speed(true, peer))]);

        assert_eq!(served.current_wait(), HALF_OF_FIVE_SECONDS, "{own:?}");
        served.stop();
    }
}

#[test]
fn a_peer_ticks_only_while_its_view_shows_a_speed_it_has() {
    let faded = "2026-12-04T12:00:26Z";
    let cases = [
        (
            NOON,
            true,
            IslandSpeedMode::Throughput,
            HALF_OF_FIVE_SECONDS,
        ),
        (NOON, false, IslandSpeedMode::Throughput, IDLE),
        (faded, true, IslandSpeedMode::Throughput, IDLE),
        (faded, true, IslandSpeedMode::Combined, HALF_OF_FIVE_SECONDS),
    ];
    for (instant, speed_shown, speed_mode, expected) in cases {
        let served = Served::started(running_logs("peers-mode"), &ViewSettings::default());
        served.move_clock(instant);

        served.batch([joins(
            "mac",
            &ViewSettings {
                speed_mode,
                ..with_speed(speed_shown, SpeedWindow::S5)
            },
        )]);

        assert_eq!(
            served.current_wait(),
            expected,
            "{instant} {speed_shown} {speed_mode:?}"
        );
        served.stop();
    }
}

#[test]
fn an_idle_rebuild_of_the_own_snapshot_rebuilds_the_peers_too() {
    let view = with_speed(false, SpeedWindow::S5);
    let served = Served::started(running_logs("peers-idle"), &view);
    let joined = served.batch([joins("mac", &view)]);
    assert!(state_of(&joined, "mac").rows[0].running_since.is_some());

    served.move_clock("2026-12-04T12:20:00Z");
    let heard = served.pass(IDLE);

    assert_eq!(trace(&heard), ["own", "mac"]);
    assert_eq!(state_of(&heard, "mac").rows[0].running_since, None);
    served.stop();
}

#[test]
fn without_a_peer_output_a_peer_view_counts_nothing() {
    let served = Served::start(
        running_logs("peers-off"),
        &with_speed(false, SpeedWindow::M1),
        Sync::Off,
    );
    assert_eq!(trace(&served.hear()), ["own"]);
    let clock_reads_of = |event: DataEvent| {
        let before = served.clock_reads.load(Ordering::SeqCst);
        let heard = served.batch([event]);
        assert!(heard.is_empty(), "{heard:?}");
        served.clock_reads.load(Ordering::SeqCst) - before
    };

    let plain = clock_reads_of(DataEvent::ViewChanged);
    let with_a_peer = clock_reads_of(joins("mac", &with_speed(true, SpeedWindow::S5)));

    assert_eq!(with_a_peer, plain);
    assert_eq!(served.current_wait(), IDLE);
    served.stop();
}
