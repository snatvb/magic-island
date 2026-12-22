mod file_reads;
mod history;
mod program;
pub use file_reads::*;
pub use history::*;
pub use program::*;

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::limits::{LimitWindow, LimitsError};
use crate::session::{Provider, Session};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentError(String);

impl AgentError {
    pub fn new(message: impl Into<String>) -> AgentError {
        AgentError(message.into())
    }

    pub fn in_file(path: &Path, error: impl fmt::Display) -> AgentError {
        AgentError(format!("{}: {error}", path.display()))
    }
}

impl fmt::Display for AgentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for AgentError {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProbeCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub env: Vec<(String, OsString)>,
}

pub trait LimitsProbe: Send + Sync {
    fn name(&self) -> &str;
    fn command(&self) -> Option<ProbeCommand>;
    fn requests(&self) -> Vec<String>;
    fn is_answer(&self, line: &str) -> bool;
    fn parse(&self, line: &str) -> Result<Vec<LimitWindow>, LimitsError>;
    fn explain(&self, _stderr: &str) -> Option<String> {
        None
    }
}

#[derive(Debug)]
pub enum KeyedAnswer {
    NoKey,
    NotSplit,
    Windows(Vec<LimitWindow>),
    Failed(LimitsError),
}

pub trait KeyedLimits: Send + Sync {
    fn read(&self, now: DateTime<Utc>) -> KeyedAnswer;
}

pub trait AgentSpec: Send + Sync {
    fn provider(&self) -> Provider;
    fn history(&self, request: HistoryRequest) -> Result<History, AgentError>;
    fn open(&self) -> Box<dyn Agent>;
    fn limits(&self) -> Option<Arc<dyn LimitsProbe>> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Any,
    Create,
    Modify,
    Other,
}

pub type ChangeFilter = Arc<dyn Fn(ChangeKind, &Path) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct WatchSpec {
    pub folder: PathBuf,
    pub recursive: bool,
    pub follows_folder: bool,
    pub filter: ChangeFilter,
    pub label: String,
    pub target: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadWindow {
    pub since: DateTime<Utc>,
    pub keep_from: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadReport {
    pub files: usize,
    pub sessions: Option<usize>,
}

pub trait Agent: Send {
    fn provider(&self) -> Provider;
    fn watch(&self) -> WatchSpec;
    fn present(&self) -> bool;
    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_>;
    fn read_window(&mut self, window: ReadWindow) -> Result<ReadReport, AgentError>;
    fn read_changes(&mut self, paths: Vec<PathBuf>, window: ReadWindow) -> usize;
    fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize;
    fn retry_failed(&mut self) {}
    fn absent(&self) -> bool;
    fn complete(&self) -> bool {
        true
    }
    fn polls(&self) -> bool {
        false
    }
    fn unchanged(&self) -> bool {
        true
    }
    fn take_warning(&mut self) -> Option<String> {
        None
    }
    fn history_cover(&self) -> Option<HistoryCover> {
        None
    }
}
