use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::store::{OpenCodeSessionRow, OpenCodeStore, row_is_busy};

const PROBE_INTERVAL: Duration = Duration::from_secs(2);

pub type ProcessProbe = Arc<dyn Fn() -> Option<bool> + Send + Sync>;

pub fn is_opencode_executable(path: &str) -> bool {
    let Some(file_name) = Path::new(path).file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let name = file_name.to_lowercase();
    name.strip_suffix(".exe").unwrap_or(name.as_str()) == "opencode"
}

#[derive(Default)]
pub struct Liveness {
    probe: Option<ProcessProbe>,
    last: Option<(Instant, Option<bool>)>,
    busy_rows: BTreeMap<String, OpenCodeSessionRow>,
}

impl Liveness {
    pub fn new(probe: Option<ProcessProbe>) -> Liveness {
        Liveness {
            probe,
            last: None,
            busy_rows: BTreeMap::new(),
        }
    }

    pub fn track(&mut self, row: &OpenCodeSessionRow) {
        if row_is_busy(row.busy, row.idle) {
            self.busy_rows.insert(row.id.clone(), row.clone());
        } else {
            self.busy_rows.remove(&row.id);
        }
    }

    pub fn reset(&mut self) {
        self.busy_rows.clear();
    }

    pub fn pending(&self) -> bool {
        self.probe.is_some() && !self.busy_rows.is_empty()
    }

    pub fn settle(&mut self, store: &mut OpenCodeStore, now: Instant) {
        if !self.pending() || self.running(now) != Some(false) {
            return;
        }
        for row in std::mem::take(&mut self.busy_rows).into_values() {
            store.apply_session(ended(row));
        }
    }

    fn running(&mut self, now: Instant) -> Option<bool> {
        match self.last {
            Some((asked, answer)) if now.duration_since(asked) < PROBE_INTERVAL => answer,
            _ => {
                let answer = self.probe.as_ref().and_then(|probe| probe());
                self.last = Some((now, answer));
                answer
            }
        }
    }
}

fn ended(row: OpenCodeSessionRow) -> OpenCodeSessionRow {
    OpenCodeSessionRow {
        idle: row.busy,
        ..row
    }
}

#[cfg(test)]
mod tests;
