use chrono::{DateTime, Utc};
use magic_island_domain::agent::KeyedAnswer;
use magic_island_domain::limits::{LimitWindow, LimitsCache};

use crate::{FetchTimings, LimitsSource, fetch_source};

pub struct Watched {
    pub source: LimitsSource,
    pub shown: bool,
    keyed: LimitsCache,
    asked: LimitsCache,
    problem: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct Reading {
    pub windows: Vec<LimitWindow>,
    pub problem: Option<String>,
}

enum KeyResult {
    Answered,
    AskTheProgram { problem: Option<String> },
}

impl Watched {
    pub fn new(source: LimitsSource) -> Watched {
        Watched {
            source,
            shown: false,
            keyed: LimitsCache::default(),
            asked: LimitsCache::default(),
            problem: None,
        }
    }

    pub fn fetch(&mut self, at: DateTime<Utc>, timings: FetchTimings) {
        let KeyResult::AskTheProgram { problem } = self.read_with_key(at) else {
            return;
        };
        self.problem = problem;
        if self.source.keyed.is_some() && self.source.probe.command().is_none() {
            self.asked = LimitsCache::default();
            return;
        }
        match fetch_source(&self.source, timings) {
            Ok(windows) => self.asked.record_success(at, windows),
            Err(error) => {
                log_line!("limits: {error}");
                self.problem = self.problem.take().or_else(|| error.problem());
            }
        }
    }

    pub fn reading(&self, now: DateTime<Utc>) -> Reading {
        let keyed = self.keyed.current(now);
        Reading {
            windows: if keyed.is_empty() {
                self.asked.current(now)
            } else {
                keyed
            },
            problem: self.problem.clone(),
        }
    }

    fn read_with_key(&mut self, at: DateTime<Utc>) -> KeyResult {
        let answer = match &self.source.keyed {
            Some(keyed) => keyed.read(at),
            None => KeyedAnswer::NoKey,
        };
        match answer {
            KeyedAnswer::Windows(windows) => {
                self.keyed.record_success(at, windows);
                self.problem = None;
                KeyResult::Answered
            }
            KeyedAnswer::NoKey | KeyedAnswer::NotSplit => {
                self.keyed = LimitsCache::default();
                KeyResult::AskTheProgram { problem: None }
            }
            KeyedAnswer::Failed(error) => {
                log_line!("limits: {error}");
                let problem = Some(error.to_string());
                if self.keyed.current(at).is_empty() {
                    return KeyResult::AskTheProgram { problem };
                }
                self.problem = problem;
                KeyResult::Answered
            }
        }
    }
}

pub fn read_once(source: &LimitsSource, timings: FetchTimings) -> Reading {
    let now = Utc::now();
    let mut watched = Watched::new(source.clone());
    watched.fetch(now, timings);
    watched.reading(now)
}
