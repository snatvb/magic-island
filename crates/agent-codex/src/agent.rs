use std::collections::HashSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::names::{ThreadNames, index_path};
use crate::store::CodexStore;
use magic_island_core::agent::{
    Agent, AgentError, ChangeFilter, ChangeKind, ReadReport, ReadWindow, WatchSpec,
};
use magic_island_core::files::modified_since;
use magic_island_core::session::{Provider, Session};

pub(crate) fn sessions_dir(home: &Path) -> PathBuf {
    home.join("sessions")
}

pub(crate) fn archived_dir(home: &Path) -> PathBuf {
    home.join("archived_sessions")
}

pub(crate) fn rollout_paths(root: &Path, since: SystemTime) -> Result<Vec<PathBuf>, AgentError> {
    match modified_since(root, since, "jsonl") {
        Ok(files) => Ok(files.into_iter().map(|file| file.path).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(AgentError::new(format!(
            "codex folder not readable: {}: {error}",
            root.display()
        ))),
    }
}

pub struct CodexAgent {
    home: PathBuf,
    store: CodexStore,
    names: ThreadNames,
    failed_reads: HashSet<PathBuf>,
}

impl CodexAgent {
    pub fn new(home: PathBuf) -> CodexAgent {
        CodexAgent {
            home,
            store: CodexStore::new(),
            names: ThreadNames::default(),
            failed_reads: HashSet::new(),
        }
    }

    fn note_log_read(&mut self, path: &Path, outcome: io::Result<bool>) {
        match outcome {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                self.failed_reads.insert(path.to_path_buf());
            }
            _ => {
                self.failed_reads.remove(path);
            }
        }
    }

    fn ingest_logged(&mut self, path: &Path) {
        let outcome = self.store.ingest(path);
        self.note_log_read(path, outcome);
    }

    fn apply_thread_names(&mut self) {
        let _ = self.names.read(&index_path(&self.home));
        let ids: Vec<String> = self
            .store
            .sessions()
            .map(|session| session.id().to_string())
            .collect();
        for id in &ids {
            if let Some(name) = self.names.name(id) {
                self.store.apply_name(id, name);
            }
        }
    }
}

fn is_rollout(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("jsonl"))
}

fn rollout_filter() -> ChangeFilter {
    Arc::new(|kind: ChangeKind, path: &Path| {
        matches!(kind, ChangeKind::Create | ChangeKind::Modify) && is_rollout(path)
    })
}

impl Agent for CodexAgent {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn watch(&self) -> WatchSpec {
        let root = sessions_dir(&self.home);
        WatchSpec {
            folder: root.clone(),
            recursive: true,
            follows_folder: true,
            filter: rollout_filter(),
            label: "codex sessions".to_string(),
            target: root,
        }
    }

    fn present(&self) -> bool {
        sessions_dir(&self.home).is_dir()
    }

    fn absent(&self) -> bool {
        !self.present()
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(self.store.sessions())
    }

    fn read_window(&mut self, window: ReadWindow) -> Result<ReadReport, AgentError> {
        self.failed_reads.clear();
        let since = SystemTime::from(window.since);
        let mut paths = rollout_paths(&sessions_dir(&self.home), since)?;
        paths.extend(rollout_paths(&archived_dir(&self.home), since)?);
        for path in &paths {
            self.ingest_logged(path);
        }
        self.apply_thread_names();
        Ok(ReadReport {
            files: paths.len(),
            sessions: None,
        })
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, _window: ReadWindow) -> usize {
        let rollouts: Vec<PathBuf> = paths.into_iter().filter(|path| is_rollout(path)).collect();
        for path in &rollouts {
            self.ingest_logged(path);
        }
        self.apply_thread_names();
        rollouts.len()
    }

    fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        self.store.forget_inactive(before, now)
    }

    fn retry_failed(&mut self) {
        for path in self.failed_reads.clone() {
            self.ingest_logged(&path);
        }
    }

    fn complete(&self) -> bool {
        self.failed_reads.is_empty()
    }
}

#[cfg(test)]
mod tests;
