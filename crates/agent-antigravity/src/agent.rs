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
}

impl AntigravityAgent {
    pub fn new(home: PathBuf) -> AntigravityAgent {
        AntigravityAgent {
            home,
            store: ConversationStore::default(),
            reads: FileReads::default(),
        }
    }

    fn ingest_logged(&mut self, db: &Path) {
        let outcome = self.store.ingest(db);
        self.reads.note(db, &outcome);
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
            && layout::is_conversation_file(path)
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
        let files = layout::conversations(&self.home).map_err(|error| self.listing_error(error))?;
        let recent: Vec<PathBuf> = files
            .into_iter()
            .filter(|file| file.modified >= since)
            .map(|file| file.db)
            .collect();
        for db in &recent {
            self.ingest_logged(db);
        }
        Ok(ReadReport {
            files: recent.len(),
            sessions: None,
        })
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, _window: ReadWindow) -> usize {
        let dbs: Vec<PathBuf> = paths
            .iter()
            .filter(|path| layout::is_conversation_file(path))
            .map(|path| layout::database_of(path))
            .collect();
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

    fn take_warning(&mut self) -> Option<String> {
        self.store.take_warning()
    }
}

#[cfg(test)]
mod tests;
