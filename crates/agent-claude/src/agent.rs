use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::scan::{cold_scan_paths, ingest_order};
use crate::store::SessionStore;
use magic_island_domain::agent::{
    Agent, AgentError, ChangeFilter, ChangeKind, FileReads, HistoryCover, ReadReport, ReadWindow,
    WatchSpec,
};
use magic_island_domain::session::{Provider, Session};

pub struct ClaudeAgent {
    store: SessionStore,
    reads: FileReads,
}

impl ClaudeAgent {
    pub fn new(root: PathBuf, filters: Vec<String>) -> ClaudeAgent {
        ClaudeAgent {
            store: SessionStore::new(root, filters),
            reads: FileReads::default(),
        }
    }

    fn ingest_logged(&mut self, path: &Path) {
        let outcome = self.store.ingest(path);
        self.reads.note(path, &outcome);
    }
}

fn is_log(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("jsonl"))
        || path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().ends_with(".meta.json"))
}

fn log_filter() -> ChangeFilter {
    Arc::new(|kind: ChangeKind, path: &Path| {
        matches!(kind, ChangeKind::Create | ChangeKind::Modify) && is_log(path)
    })
}

impl Agent for ClaudeAgent {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn watch(&self) -> WatchSpec {
        WatchSpec {
            folder: self.store.root().to_path_buf(),
            recursive: true,
            follows_folder: true,
            filter: log_filter(),
            label: "logs".to_string(),
            target: self.store.root().to_path_buf(),
        }
    }

    fn present(&self) -> bool {
        self.store.root().is_dir()
    }

    fn absent(&self) -> bool {
        !self.present()
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(self.store.sessions())
    }

    fn read_window(&mut self, window: ReadWindow) -> Result<ReadReport, AgentError> {
        self.reads.clear();
        let root = self.store.root().to_path_buf();
        let paths = match cold_scan_paths(&root, SystemTime::from(window.since)) {
            Ok(paths) => paths,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                return Err(AgentError::new(format!(
                    "logs folder not readable: {}: {error}",
                    root.display()
                )));
            }
        };
        for path in &paths {
            self.ingest_logged(path);
        }
        self.store.shrink_to_fit();
        Ok(ReadReport {
            files: paths.len(),
            sessions: None,
        })
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, _window: ReadWindow) -> usize {
        let ordered = ingest_order(self.store.root(), paths);
        let count = ordered.len();
        for path in &ordered {
            self.ingest_logged(path);
        }
        count
    }

    fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        self.store.forget_inactive(before, now)
    }

    fn retry_failed(&mut self) {
        for path in self.reads.to_retry() {
            self.ingest_logged(&path);
        }
    }

    fn complete(&self) -> bool {
        self.reads.complete()
    }

    fn history_cover(&self) -> Option<HistoryCover> {
        self.complete().then(|| HistoryCover {
            held: self.store.file_paths(),
            claimed: self.store.owned_keys(),
        })
    }
}

#[cfg(test)]
mod tests;
