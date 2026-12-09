use std::collections::HashSet;
use std::path::PathBuf;

use chrono::{DateTime, Utc};

use super::AgentError;
use crate::session::Session;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryCover {
    pub held: HashSet<PathBuf>,
    pub claimed: HashSet<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRequest {
    pub since: DateTime<Utc>,
    pub cover: Option<HistoryCover>,
}

pub trait HistoryWalk: Send {
    fn next_modified(&self) -> Option<DateTime<Utc>>;
    fn step(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError>;
    fn visit_all(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        while self.next_modified().is_some() {
            self.step(visit)?;
        }
        Ok(())
    }
}

pub struct History {
    pub absent: bool,
    pub walk: Box<dyn HistoryWalk>,
}
