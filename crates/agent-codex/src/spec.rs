use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use crate::agent::{CodexAgent, sessions_dir};
use crate::limits::CodexLimits;
use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, History, HistoryRequest, LimitsProbe,
};
use magic_island_domain::session::Provider;

mod walk;

use walk::CodexWalk;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodexSpec {
    home: PathBuf,
    home_var: Option<&'static str>,
}

impl CodexSpec {
    pub fn new(home: PathBuf) -> CodexSpec {
        CodexSpec {
            home,
            home_var: None,
        }
    }

    pub fn with_home_var(self, home_var: &'static str) -> CodexSpec {
        CodexSpec {
            home_var: Some(home_var),
            ..self
        }
    }
}

impl AgentSpec for CodexSpec {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(CodexAgent::new(self.home.clone()))
    }

    fn limits(&self) -> Option<Arc<dyn LimitsProbe>> {
        let probe: Arc<dyn LimitsProbe> =
            Arc::new(CodexLimits::new(self.home_var?, self.home.clone()));
        Some(probe)
    }

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        if !sessions_dir(&self.home).is_dir() {
            return Ok(History {
                absent: true,
                walk: Box::new(CodexWalk::empty()),
            });
        }
        let walk = CodexWalk::open(&self.home, SystemTime::from(request.since))?;
        Ok(History {
            absent: false,
            walk: Box::new(walk),
        })
    }
}

#[cfg(test)]
mod tests;
