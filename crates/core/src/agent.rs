use std::fmt;

use chrono::{DateTime, Utc};

use crate::session::{Provider, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentError(String);

impl AgentError {
    pub fn new(message: impl Into<String>) -> AgentError {
        AgentError(message.into())
    }
}

impl fmt::Display for AgentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for AgentError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub absent: bool,
}

pub trait AgentSpec: Send + Sync {
    fn provider(&self) -> Provider;
    fn history(
        &self,
        since: DateTime<Utc>,
        visit: &mut dyn FnMut(&Session),
    ) -> Result<History, AgentError>;
}
