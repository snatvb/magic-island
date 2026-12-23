use std::path::PathBuf;
use std::time::SystemTime;

use magic_island_domain::agent::{Agent, AgentError, AgentSpec, History, HistoryRequest};
use magic_island_domain::session::Provider;

use crate::agent::AntigravityAgent;
use crate::history::AntigravityWalk;
use crate::layout;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AntigravitySpec {
    home: PathBuf,
}

impl AntigravitySpec {
    pub fn new(home: PathBuf) -> AntigravitySpec {
        AntigravitySpec { home }
    }
}

impl AgentSpec for AntigravitySpec {
    fn provider(&self) -> Provider {
        Provider::Antigravity
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(AntigravityAgent::new(self.home.clone()))
    }

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        if !layout::present(&self.home) {
            return Ok(History {
                absent: true,
                walk: Box::new(AntigravityWalk::empty()),
            });
        }
        let walk = AntigravityWalk::open(&self.home, SystemTime::from(request.since))?;
        Ok(History {
            absent: false,
            walk: Box::new(walk),
        })
    }
}
