use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, ChangeKind, History, HistoryRequest, HistoryWalk, ReadReport,
    ReadWindow, WatchSpec,
};
use magic_island_domain::session::{Provider, Session};

use crate::liveness::ProcessProbe;
use crate::{
    BUSY_TIMEOUT, ChangeStamp, Liveness, OpenCodeReader, OpenCodeRows, OpenCodeStore, change_stamp,
    read_activity,
};

#[derive(Clone)]
pub struct OpenCodeSpec {
    db: PathBuf,
    probe: Option<ProcessProbe>,
    busy_timeout: Duration,
}

impl OpenCodeSpec {
    pub fn new(db: PathBuf) -> OpenCodeSpec {
        OpenCodeSpec {
            db,
            probe: None,
            busy_timeout: BUSY_TIMEOUT,
        }
    }

    pub fn with_busy_timeout(mut self, busy_timeout: Duration) -> OpenCodeSpec {
        self.busy_timeout = busy_timeout;
        self
    }

    pub fn with_process_probe(mut self, probe: ProcessProbe) -> OpenCodeSpec {
        self.probe = Some(probe);
        self
    }
}

impl AgentSpec for OpenCodeSpec {
    fn provider(&self) -> Provider {
        Provider::OpenCode
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(
            OpenCodeAgent::new(self.db.clone())
                .with_busy_timeout(self.busy_timeout)
                .with_liveness(Liveness::new(self.probe.clone())),
        )
    }

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        let walk = OpenCodeWalk {
            db: self.db.clone(),
            since: request.since,
            pending: self.db.is_file(),
            busy_timeout: self.busy_timeout,
        };
        Ok(History {
            absent: false,
            walk: Box::new(walk),
        })
    }
}

struct OpenCodeWalk {
    db: PathBuf,
    since: DateTime<Utc>,
    pending: bool,
    busy_timeout: Duration,
}

impl HistoryWalk for OpenCodeWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        self.pending.then_some(DateTime::<Utc>::MAX_UTC)
    }

    fn step(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        if !self.pending {
            return Ok(());
        }
        let rows = OpenCodeReader::new(self.db.clone(), self.since)
            .with_busy_timeout(self.busy_timeout)
            .read_since(self.since)
            .map_err(|error| AgentError::new(error.to_string()))?;
        let mut store = OpenCodeStore::default();
        for row in rows.sessions {
            store.apply_session(row);
        }
        for row in rows.answers {
            store.apply_answer(row);
        }
        for session in store.sessions() {
            visit(session);
        }
        self.pending = false;
        Ok(())
    }
}

pub struct OpenCodeAgent {
    db: PathBuf,
    store: OpenCodeStore,
    reader: Option<OpenCodeReader>,
    stamp: Option<ChangeStamp>,
    warned: bool,
    warning: Option<String>,
    liveness: Liveness,
    busy_timeout: Duration,
    #[cfg(test)]
    reads: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadMode {
    Window,
    New,
}

impl OpenCodeAgent {
    pub fn new(db: PathBuf) -> OpenCodeAgent {
        OpenCodeAgent {
            db,
            store: OpenCodeStore::default(),
            reader: None,
            stamp: None,
            warned: false,
            warning: None,
            liveness: Liveness::default(),
            busy_timeout: BUSY_TIMEOUT,
            #[cfg(test)]
            reads: 0,
        }
    }

    pub fn with_liveness(mut self, liveness: Liveness) -> OpenCodeAgent {
        self.liveness = liveness;
        self
    }

    pub fn with_busy_timeout(mut self, busy_timeout: Duration) -> OpenCodeAgent {
        self.busy_timeout = busy_timeout;
        self
    }

    fn read(&mut self, window: ReadWindow, mode: ReadMode) {
        if self.reader.is_none() {
            if !self.db.is_file() {
                return;
            }
            self.reader = Some(
                OpenCodeReader::new(self.db.clone(), window.since)
                    .with_busy_timeout(self.busy_timeout),
            );
        }
        let stamp = change_stamp(&self.db);
        #[cfg(test)]
        {
            self.reads += 1;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        let outcome = match mode {
            ReadMode::Window => reader.read_since(window.since),
            ReadMode::New => reader.read_new(),
        };
        match outcome {
            Ok(rows) => self.apply(rows, window.keep_from, mode, stamp),
            Err(error) => self.warn_once(&error.to_string()),
        }
    }

    fn apply(
        &mut self,
        rows: OpenCodeRows,
        keep_from: DateTime<Utc>,
        mode: ReadMode,
        stamp: Option<ChangeStamp>,
    ) {
        self.stamp = stamp;
        self.warned = false;
        if mode == ReadMode::Window {
            self.store.clear();
            self.liveness.reset();
        }
        for row in rows.sessions {
            self.liveness.track(&row);
            self.store.apply_session(row);
        }
        for answer in rows
            .answers
            .into_iter()
            .filter(|answer| answer.at >= keep_from)
        {
            self.store.apply_answer(answer);
        }
        self.apply_activity();
        self.liveness.settle(&mut self.store, Instant::now());
    }

    fn apply_activity(&mut self) {
        let runs = self.store.busy_runs();
        if runs.is_empty() {
            return;
        }
        match read_activity(&self.db, &runs, self.busy_timeout) {
            Ok(activity) => {
                for session in activity {
                    self.store.apply_activity(session);
                }
            }
            Err(error) => self.warn_once(&error.to_string()),
        }
    }

    fn warn_once(&mut self, error: &str) {
        if !self.warned {
            self.warning = Some(format!("opencode: {error}"));
            self.warned = true;
        }
    }
}

impl Agent for OpenCodeAgent {
    fn provider(&self) -> Provider {
        Provider::OpenCode
    }

    fn watch(&self) -> WatchSpec {
        let db = self.db.clone();
        WatchSpec {
            folder: self
                .db
                .parent()
                .unwrap_or_else(|| Path::new(""))
                .to_path_buf(),
            recursive: false,
            follows_folder: false,
            filter: Arc::new(move |kind: ChangeKind, path: &Path| is_db_change(&db, kind, path)),
            label: "opencode db".to_string(),
            target: self.db.clone(),
        }
    }

    fn present(&self) -> bool {
        self.db.is_file()
    }

    fn absent(&self) -> bool {
        false
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(self.store.sessions())
    }

    fn read_window(&mut self, window: ReadWindow) -> Result<ReadReport, AgentError> {
        self.read(window, ReadMode::Window);
        Ok(ReadReport {
            files: 0,
            sessions: Some(self.store.sessions().count()),
        })
    }

    fn read_changes(&mut self, _paths: Vec<PathBuf>, window: ReadWindow) -> usize {
        self.read(window, ReadMode::New);
        0
    }

    fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        self.store.forget_inactive(before, now)
    }

    fn polls(&self) -> bool {
        true
    }

    fn unchanged(&self) -> bool {
        let current = change_stamp(&self.db);
        current.is_some() && self.stamp == current && !self.liveness.pending()
    }

    fn take_warning(&mut self) -> Option<String> {
        self.warning.take()
    }
}

fn is_db_change(db: &Path, kind: ChangeKind, path: &Path) -> bool {
    matches!(
        kind,
        ChangeKind::Any | ChangeKind::Create | ChangeKind::Modify
    ) && is_db_path(db, path)
}

fn is_db_path(db: &Path, path: &Path) -> bool {
    let (Some(name), Some(folder)) = (db.file_name(), db.parent()) else {
        return false;
    };
    let name = name.to_string_lossy().to_lowercase();
    let folder = folder.to_string_lossy().to_lowercase();
    let in_folder = path
        .parent()
        .is_some_and(|parent| parent.to_string_lossy().to_lowercase() == folder);
    let named = path
        .file_name()
        .is_some_and(|file| is_db_or_wal(&file.to_string_lossy().to_lowercase(), &name));
    in_folder && named
}

fn is_db_or_wal(file: &str, name: &str) -> bool {
    let wal = format!("{name}-wal");
    file == name || file == wal
}

#[cfg(test)]
mod tests;
