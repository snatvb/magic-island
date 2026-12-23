use std::path::PathBuf;

use super::agent::{GrokAgent, sessions_dir};
use super::walk::GrokWalk;
use magic_island_domain::agent::{Agent, AgentError, AgentSpec, History, HistoryRequest};
use magic_island_domain::session::Provider;

pub struct GrokSpec {
    home: PathBuf,
}

impl GrokSpec {
    pub fn new(home: PathBuf) -> GrokSpec {
        GrokSpec { home }
    }
}

impl AgentSpec for GrokSpec {
    fn provider(&self) -> Provider {
        Provider::Grok
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(GrokAgent::new(self.home.clone()))
    }

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        if !sessions_dir(&self.home).is_dir() {
            return Ok(History {
                absent: true,
                walk: Box::new(GrokWalk::empty()),
            });
        }
        let walk = GrokWalk::open(&self.home, request.since)?;
        Ok(History {
            absent: false,
            walk: Box::new(walk),
        })
    }
}
