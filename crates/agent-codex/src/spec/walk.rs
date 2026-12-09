use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::agent::{archived_dir, rollout_paths, sessions_dir};
use crate::names::{ThreadNames, index_path};
use crate::store::{CodexStore, RolloutIds, rollout_ids};
use magic_island_core::agent::{AgentError, HistoryWalk};
use magic_island_core::session::{Lane, Session, SessionEvent};

pub struct CodexWalk {
    store: CodexStore,
    names: ThreadNames,
    units: Vec<Unit>,
    next: usize,
}

impl CodexWalk {
    pub fn open(home: &Path, since: SystemTime) -> Result<CodexWalk, AgentError> {
        let mut paths = rollout_paths(&sessions_dir(home), since)?;
        paths.extend(rollout_paths(&archived_dir(home), since)?);
        let mut names = ThreadNames::default();
        let _ = names.read(&index_path(home));
        let mut units = owner_units(paths)?;
        units.sort_by(newest_first);
        Ok(CodexWalk {
            store: CodexStore::new(),
            names,
            units,
            next: 0,
        })
    }

    pub fn empty() -> CodexWalk {
        CodexWalk {
            store: CodexStore::new(),
            names: ThreadNames::default(),
            units: Vec::new(),
            next: 0,
        }
    }
}

impl HistoryWalk for CodexWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        self.units.get(self.next).map(Unit::modified)
    }

    fn step(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        let Some(unit) = self.units.get(self.next) else {
            return Ok(());
        };
        match unit {
            Unit::Owner(group) => {
                ingest_group(&mut self.store, &group.paths)?;
                if let Some(mut session) = self.store.take_session(&group.owner) {
                    apply_thread_name(&mut session, &self.names);
                    visit(&session);
                }
            }
            Unit::Unreadable(file) => return Err(file.error.clone()),
        }
        self.next += 1;
        Ok(())
    }
}

enum Unit {
    Owner(OwnerGroup),
    Unreadable(UnreadableFile),
}

impl Unit {
    fn modified(&self) -> DateTime<Utc> {
        match self {
            Unit::Owner(group) => group.modified,
            Unit::Unreadable(file) => file.modified,
        }
    }

    fn first_path(&self) -> &Path {
        match self {
            Unit::Owner(group) => &group.first_path,
            Unit::Unreadable(file) => &file.path,
        }
    }
}

fn newest_first(a: &Unit, b: &Unit) -> Ordering {
    b.modified()
        .cmp(&a.modified())
        .then_with(|| a.first_path().cmp(b.first_path()))
}

struct OwnerGroup {
    owner: String,
    paths: Vec<PathBuf>,
    first_path: PathBuf,
    modified: DateTime<Utc>,
}

impl OwnerGroup {
    fn new(owner: String, path: PathBuf, modified: DateTime<Utc>) -> OwnerGroup {
        OwnerGroup {
            owner,
            first_path: path.clone(),
            paths: vec![path],
            modified,
        }
    }

    fn add(&mut self, path: PathBuf, modified: DateTime<Utc>) {
        self.modified = self.modified.max(modified);
        if path < self.first_path {
            self.first_path = path.clone();
        }
        self.paths.push(path);
    }
}

struct UnreadableFile {
    path: PathBuf,
    modified: DateTime<Utc>,
    error: AgentError,
}

struct OwnedPath {
    path: PathBuf,
    modified: DateTime<Utc>,
    ids: RolloutIds,
}

fn owner_units(paths: Vec<PathBuf>) -> Result<Vec<Unit>, AgentError> {
    let mut owned = Vec::new();
    let mut units = Vec::new();
    for path in paths {
        let modified = match fs::metadata(&path).and_then(|meta| meta.modified()) {
            Ok(modified) => DateTime::<Utc>::from(modified),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(AgentError::new(error.to_string())),
        };
        match rollout_ids(&path) {
            Ok(Some(ids)) => owned.push(OwnedPath {
                path,
                modified,
                ids,
            }),
            Ok(None) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => units.push(Unit::Unreadable(UnreadableFile {
                path,
                modified,
                error: AgentError::new(error.to_string()),
            })),
        }
    }
    let owners = root_owners(&owned);
    let mut position_by_owner: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<OwnerGroup> = Vec::new();
    for (file, owner) in owned.into_iter().zip(owners) {
        match position_by_owner.get(&owner) {
            Some(&position) => groups[position].add(file.path, file.modified),
            None => {
                position_by_owner.insert(owner.clone(), groups.len());
                groups.push(OwnerGroup::new(owner, file.path, file.modified));
            }
        }
    }
    units.extend(groups.into_iter().map(Unit::Owner));
    Ok(units)
}

fn root_owners(owned: &[OwnedPath]) -> Vec<String> {
    let parents: HashMap<&str, &str> = owned
        .iter()
        .map(|file| (file.ids.own.as_str(), file.ids.owner.as_str()))
        .collect();
    owned
        .iter()
        .map(|file| root_owner(&file.ids.owner, &parents).to_string())
        .collect()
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
