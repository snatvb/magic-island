use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::agent::{CodexAgent, archived_dir, rollout_paths, sessions_dir};
use crate::limits::CodexLimits;
use crate::names::{ThreadNames, index_path};
use crate::store::{CodexStore, RolloutIds, rollout_ids};
use magic_island_core::agent::{Agent, AgentError, AgentSpec, History, LimitsProbe};
use magic_island_core::session::{Lane, Provider, Session, SessionEvent};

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

    fn history(
        &self,
        since: DateTime<Utc>,
        visit: &mut dyn FnMut(&Session),
    ) -> Result<History, AgentError> {
        if !sessions_dir(&self.home).is_dir() {
            return Ok(History { absent: true });
        }
        let since = SystemTime::from(since);
        let mut paths = rollout_paths(&sessions_dir(&self.home), since)?;
        paths.extend(rollout_paths(&archived_dir(&self.home), since)?);
        let mut names = ThreadNames::default();
        let _ = names.read(&index_path(&self.home));
        let mut store = CodexStore::new();
        for group in owner_groups(paths)? {
            ingest_group(&mut store, &group.paths)?;
            if let Some(mut session) = store.take_session(&group.owner) {
                apply_thread_name(&mut session, &names);
                visit(&session);
            }
        }
        Ok(History { absent: false })
    }
}

struct OwnerGroup {
    owner: String,
    paths: Vec<PathBuf>,
}

struct OwnedPath {
    path: PathBuf,
    ids: RolloutIds,
}

fn owner_groups(paths: Vec<PathBuf>) -> Result<Vec<OwnerGroup>, AgentError> {
    let owned = owned_paths(paths)?;
    let parents: HashMap<&str, &str> = owned
        .iter()
        .map(|file| (file.ids.own.as_str(), file.ids.owner.as_str()))
        .collect();
    let mut groups: Vec<OwnerGroup> = Vec::new();
    let mut position_by_owner: HashMap<String, usize> = HashMap::new();
    for file in &owned {
        let owner = root_owner(&file.ids.owner, &parents);
        let position = match position_by_owner.get(owner) {
            Some(position) => *position,
            None => {
                position_by_owner.insert(owner.to_string(), groups.len());
                groups.push(OwnerGroup {
                    owner: owner.to_string(),
                    paths: Vec::new(),
                });
                groups.len() - 1
            }
        };
        groups[position].paths.push(file.path.clone());
    }
    Ok(groups)
}

fn owned_paths(paths: Vec<PathBuf>) -> Result<Vec<OwnedPath>, AgentError> {
    let mut owned = Vec::new();
    for path in paths {
        let ids = match rollout_ids(&path) {
            Ok(Some(ids)) => ids,
            Ok(None) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(AgentError::new(error.to_string())),
        };
        owned.push(OwnedPath { path, ids });
    }
    Ok(owned)
}

fn root_owner<'a>(owner: &'a str, parents: &HashMap<&'a str, &'a str>) -> &'a str {
    let mut current = owner;
    for _ in 0..parents.len() {
        match parents.get(current) {
            Some(parent) if *parent != current => current = parent,
            _ => break,
        }
    }
    current
}

fn apply_thread_name(session: &mut Session, names: &ThreadNames) {
    let Some(name) = names.name(session.id()) else {
        return;
    };
    session.apply_event(SessionEvent::Title {
        lane: Lane::Main,
        title: name.to_string(),
    });
}

fn ingest_group(store: &mut CodexStore, paths: &[PathBuf]) -> Result<(), AgentError> {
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
