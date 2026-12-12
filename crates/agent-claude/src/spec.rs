use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use crate::ClaudeAgent;
use crate::history::ClaudeWalk;
use crate::limits::ClaudeLimits;
use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, History, HistoryRequest, LimitsProbe,
};
use magic_island_domain::session::Provider;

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

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        match ClaudeWalk::open(
            &self.root,
            self.filters.clone(),
            SystemTime::from(request.since),
            request.cover,
        ) {
            Ok(walk) => Ok(History {
                absent: false,
                walk: Box::new(walk),
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(History {
                absent: true,
                walk: Box::new(ClaudeWalk::empty(&self.root, self.filters.clone())),
            }),
            Err(error) => Err(AgentError::new(error.to_string())),
        }
    }
}

#[cfg(test)]
mod tests;
