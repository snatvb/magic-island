use super::*;
use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, ChangeKind, History, HistoryRequest, HistoryWalk, ReadReport,
    ReadWindow, WatchSpec,
};
use magic_island_domain::session::Session;
use std::sync::Mutex;

type Calls = Arc<Mutex<Vec<(Provider, Vec<PathBuf>)>>>;

struct EmptyWalk;

impl HistoryWalk for EmptyWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        None
    }

    fn step(&mut self, _visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        Ok(())
    }
}

#[derive(Clone)]
struct FakeSpec {
    provider: Provider,
    polls: bool,
    unchanged: bool,
    calls: Calls,
}

struct FakeAgent {
    provider: Provider,
    polls: bool,
    unchanged: bool,
    calls: Calls,
}

impl AgentSpec for FakeSpec {
    fn provider(&self) -> Provider {
        self.provider
    }

    fn history(&self, _request: HistoryRequest) -> Result<History, AgentError> {
        Ok(History {
            absent: false,
            walk: Box::new(EmptyWalk),
        })
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(FakeAgent {
            provider: self.provider,
            polls: self.polls,
            unchanged: self.unchanged,
            calls: Arc::clone(&self.calls),
        })
    }
}

impl Agent for FakeAgent {
    fn provider(&self) -> Provider {
        self.provider
    }

    fn watch(&self) -> WatchSpec {
        WatchSpec {
            folder: PathBuf::from("R"),
            recursive: false,
            follows_folder: false,
            filter: Arc::new(|_: ChangeKind, _: &Path| false),
            label: "fake".to_string(),
            target: PathBuf::from("R"),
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
        let count = paths.len();
        self.calls.lock().unwrap().push((self.provider, paths));
        count
    }

    fn forget_inactive(&mut self, _before: DateTime<Utc>, _now: DateTime<Utc>) -> usize {
        0
    }

    fn polls(&self) -> bool {
        self.polls
    }

    fn unchanged(&self) -> bool {
        self.unchanged
    }
}

fn fake(provider: Provider, polls: bool, unchanged: bool, calls: &Calls) -> FakeSpec {
    FakeSpec {
        provider,
        polls,
        unchanged,
        calls: Arc::clone(calls),
    }
}

fn fake_source(specs: Vec<FakeSpec>) -> DataSource<Utc> {
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    specs.into_iter().fold(
        DataSource::new(PriceTable::embedded(), clock, Utc),
        |source, spec| source.with_agent(Arc::new(spec)),
    )
}

fn recorded(calls: &Calls) -> Vec<(Provider, Vec<PathBuf>)> {
    calls.lock().unwrap().clone()
}

#[test]
fn a_change_reads_only_the_agent_of_its_provider_once_per_batch() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let source = fake_source(vec![
        fake(Provider::Claude, false, true, &calls),
        fake(Provider::OpenCode, true, true, &calls),
    ]);
    let (events, _snapshots, handle, _time) = spawn_loop(source, loop_timings(20, 60_000));
    events
        .send(DataEvent::Changed {
            provider: Provider::Claude,
            paths: vec![PathBuf::from("b.jsonl")],
        })
        .unwrap();
    events
        .send(DataEvent::Changed {
            provider: Provider::Claude,
            paths: vec![PathBuf::from("a.jsonl")],
        })
        .unwrap();
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(
        recorded(&calls),
        [(
            Provider::Claude,
            vec![PathBuf::from("a.jsonl"), PathBuf::from("b.jsonl")]
        )]
    );
}

#[test]
fn a_refresh_reads_every_agent_without_paths() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let source = fake_source(vec![
        fake(Provider::Claude, false, true, &calls),
        fake(Provider::OpenCode, true, true, &calls),
    ]);
    let (events, _snapshots, handle, _time) = spawn_loop(source, loop_timings(20, 60_000));
    events.send(DataEvent::Refresh).unwrap();
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(
        recorded(&calls),
        [
            (Provider::Claude, Vec::new()),
            (Provider::OpenCode, Vec::new())
        ]
    );
}

#[test]
fn a_changed_polling_agent_is_not_read_by_the_timer_while_nothing_runs() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let source = fake_source(vec![
        fake(Provider::Claude, false, true, &calls),
        fake(Provider::OpenCode, true, false, &calls),
    ]);
    let (events, _snapshots, handle, time) = spawn_loop(source, poll_timings(10));
    events
        .send(DataEvent::Changed {
            provider: Provider::Claude,
            paths: vec![PathBuf::from("a.jsonl")],
        })
        .unwrap();
    time.run_in_steps(Duration::from_millis(100), Duration::from_millis(10));
    let seen = recorded(&calls);
    drop(events);
    handle.join().expect("the loop thread ends");
    assert_eq!(seen, [(Provider::Claude, vec![PathBuf::from("a.jsonl")])]);
}
