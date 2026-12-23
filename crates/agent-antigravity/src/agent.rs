use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{
    Agent, AgentError, ChangeFilter, ChangeKind, FileReads, ReadReport, ReadWindow, WatchSpec,
};
use magic_island_domain::session::{Provider, Session};

use crate::layout;
use crate::store::ConversationStore;

pub struct AntigravityAgent {
    home: PathBuf,
    store: ConversationStore,
    reads: FileReads,
    since: Option<SystemTime>,
}

impl AntigravityAgent {
    pub fn new(home: PathBuf) -> AntigravityAgent {
        AntigravityAgent {
            home,
            store: ConversationStore::default(),
            reads: FileReads::default(),
            since: None,
        }
    }

    fn ingest_logged(&mut self, db: &Path) {
        let outcome = self.store.ingest(db);
        self.reads.note(db, &outcome);
    }

    fn recent(&self, since: SystemTime) -> std::io::Result<Vec<PathBuf>> {
        let files = layout::conversations(&self.home)?;
        Ok(files
            .into_iter()
            .filter(|file| file.modified >= since)
            .map(|file| file.db)
            .collect())
    }

    fn listing_error(&self, error: std::io::Error) -> AgentError {
        AgentError::new(format!(
            "antigravity folder not readable: {}: {error}",
            self.home.display()
        ))
    }
}

fn conversation_filter() -> ChangeFilter {
    Arc::new(|kind: ChangeKind, path: &Path| {
        matches!(kind, ChangeKind::Create | ChangeKind::Modify)
            && layout::changed_database(path).is_some()
    })
}

impl Agent for AntigravityAgent {
    fn provider(&self) -> Provider {
        Provider::Antigravity
    }

    fn watch(&self) -> WatchSpec {
        WatchSpec {
            folder: self.home.clone(),
            recursive: true,
            follows_folder: true,
            filter: conversation_filter(),
            label: "antigravity conversations".to_string(),
            target: self.home.clone(),
        }
    }

    fn present(&self) -> bool {
        layout::present(&self.home)
    }

    fn absent(&self) -> bool {
        !self.present()
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(self.store.sessions())
    }

    fn read_window(&mut self, window: ReadWindow) -> Result<ReadReport, AgentError> {
        self.reads.clear();
        let since = SystemTime::from(window.since);
        self.since = Some(since);
        let recent = self
            .recent(since)
            .map_err(|error| self.listing_error(error))?;
        for db in &recent {
            self.ingest_logged(db);
        }
        Ok(ReadReport {
            files: recent.len(),
            sessions: None,
        })
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, window: ReadWindow) -> usize {
        let since = SystemTime::from(window.since);
        self.since = Some(since);
        let mut dbs: BTreeSet<PathBuf> = paths
            .iter()
            .filter_map(|path| layout::changed_database(path))
            .collect();
        dbs.extend(self.recent(since).unwrap_or_default());
        dbs.retain(|db| !self.store.is_current(db));
        for db in &dbs {
            self.ingest_logged(db);
        }
        dbs.len()
    }

    fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        self.store.forget_inactive(before, now)
    }

    fn retry_failed(&mut self) {
        for db in self.reads.to_retry() {
            self.ingest_logged(&db);
        }
    }

    fn complete(&self) -> bool {
        self.reads.complete()
    }

    fn polls(&self) -> bool {
        true
    }

    fn unchanged(&self) -> bool {
        let Some(since) = self.since else {
            return false;
        };
        self.recent(since)
            .is_ok_and(|dbs| dbs.iter().all(|db| self.store.is_current(db)))
    }

    fn take_warning(&mut self) -> Option<String> {
        self.store.take_warning()
    }
}

#[cfg(test)]
mod tests;
