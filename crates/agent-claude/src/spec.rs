use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::ClaudeAgent;
use crate::limits::ClaudeLimits;
use crate::scan::{cold_scan_paths, group_by_stream};
use crate::store::SessionStore;
use magic_island_core::agent::{Agent, AgentError, AgentSpec, History, LimitsProbe};
use magic_island_core::session::{Provider, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaudeSpec {
    root: PathBuf,
    filters: Vec<String>,
    home_var: Option<&'static str>,
}

impl ClaudeSpec {
    pub fn new(root: PathBuf, filters: Vec<String>) -> ClaudeSpec {
        ClaudeSpec {
            root,
            filters,
            home_var: None,
        }
    }

    pub fn with_home_var(self, home_var: &'static str) -> ClaudeSpec {
        ClaudeSpec {
            home_var: Some(home_var),
            ..self
        }
    }
}

impl AgentSpec for ClaudeSpec {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(ClaudeAgent::new(self.root.clone(), self.filters.clone()))
    }

    fn limits(&self) -> Option<Arc<dyn LimitsProbe>> {
        let probe: Arc<dyn LimitsProbe> = Arc::new(ClaudeLimits::new(self.home_var?));
        Some(probe)
    }

    fn history(
        &self,
        since: DateTime<Utc>,
        visit: &mut dyn FnMut(&Session),
    ) -> Result<History, AgentError> {
        let paths = match cold_scan_paths(&self.root, SystemTime::from(since)) {
            Ok(paths) => paths,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(History { absent: true });
            }
            Err(error) => return Err(AgentError::new(error.to_string())),
        };
        let mut store = SessionStore::new(self.root.clone(), self.filters.clone());
        for group in group_by_stream(&self.root, paths) {
            ingest_stream(&mut store, &group.paths)?;
            if let Some(session) = store.take_session(&group.session_id) {
                visit(&session);
            }
        }
        Ok(History { absent: false })
    }
}

fn ingest_stream(store: &mut SessionStore, paths: &[PathBuf]) -> Result<(), AgentError> {
    for path in paths {
        if let Err(error) = store.ingest(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(AgentError::new(error.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
