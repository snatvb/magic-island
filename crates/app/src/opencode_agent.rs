use std::path::PathBuf;

use chrono::{DateTime, Utc};

use magic_island_core::agent::{AgentError, AgentSpec, History};
use magic_island_core::opencode::OpenCodeStore;
use magic_island_core::session::{Provider, Session};

use crate::opencode_source::OpenCodeReader;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCodeSpec {
    db: PathBuf,
}

impl OpenCodeSpec {
    pub fn new(db: PathBuf) -> OpenCodeSpec {
        OpenCodeSpec { db }
    }
}

impl AgentSpec for OpenCodeSpec {
    fn provider(&self) -> Provider {
        Provider::OpenCode
    }

    fn history(
        &self,
        since: DateTime<Utc>,
        visit: &mut dyn FnMut(&Session),
    ) -> Result<History, AgentError> {
        if !self.db.is_file() {
            return Ok(History::default());
        }
        let rows = OpenCodeReader::new(self.db.clone(), since)
            .read_since(since)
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
        Ok(History::default())
    }
}

#[cfg(test)]
mod tests;
