use std::sync::Mutex;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{KeyedAnswer, KeyedLimits};
use magic_island_domain::limits::LimitKind;

use super::fake_cli::{Step, TempDir, fake, one_fake_at_a_time};
use super::*;

struct FakeKeyed(Mutex<Vec<KeyedAnswer>>);

impl KeyedLimits for FakeKeyed {
    fn read(&self, _now: DateTime<Utc>) -> KeyedAnswer {
        self.0.lock().unwrap().remove(0)
    }
}

fn pool_window() -> LimitWindow {
    LimitWindow {
        kind: LimitKind::MonthPool("other".to_string()),
        used_percent: 73.0,
        window_minutes: 43200,
        resets_at: None,
    }
}

fn pools() -> KeyedAnswer {
    KeyedAnswer::Windows(vec![pool_window()])
}

fn failed() -> KeyedAnswer {
    KeyedAnswer::Failed(LimitsError::reported("Cursor answered HTTP 503."))
}

fn read_all(answers: Vec<KeyedAnswer>, command: Option<ProbeCommand>) -> Vec<Reading> {
    let reads = answers.len();
    let mut watched = Watched::new(LimitsSource {
        keyed: Some(Arc::new(FakeKeyed(Mutex::new(answers)))),
        ..source(Provider::Grok, move || command.clone())
    });
    let now = Utc::now();
    (0..reads)
        .map(|_| {
            watched.fetch(now, fake_timings());
            watched.reading(now)
        })
        .collect()
}

fn reading(windows: Vec<LimitWindow>, problem: Option<&str>) -> Reading {
    Reading {
        windows,
        problem: problem.map(str::to_string),
    }
}

#[test]
fn the_program_answers_only_while_the_key_has_nothing_to_show() {
    let _one = one_fake_at_a_time();
    let dir = TempDir::new("keyed-fallback");
    let program = fake(
        &dir,
        "program",
        &[Step::ReadRequest, Step::Print(ANSWER.to_string())],
    );
    let readings = read_all(
        vec![
            failed(),
            pools(),
            failed(),
            KeyedAnswer::NoKey,
            KeyedAnswer::NotSplit,
        ],
        Some(program),
    );
    let problem = Some("Cursor answered HTTP 503.");
    assert_eq!(
        readings,
        [
            reading(fixture_windows(), problem),
            reading(vec![pool_window()], None),
            reading(vec![pool_window()], problem),
            reading(fixture_windows(), None),
            reading(fixture_windows(), None),
        ]
    );
}

#[test]
fn a_missing_program_is_silent_when_a_key_could_be_used_instead() {
    let readings = read_all(vec![KeyedAnswer::NoKey, failed()], None);
    assert_eq!(
        readings,
        [
            reading(Vec::new(), None),
            reading(Vec::new(), Some("Cursor answered HTTP 503.")),
        ]
    );
}
