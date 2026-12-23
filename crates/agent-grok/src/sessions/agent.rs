use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{
    Agent, AgentError, ChangeFilter, ChangeKind, FileReads, ReadReport, ReadWindow, WatchSpec,
};
use magic_island_domain::session::{Provider, Session};

use super::active::read_active;
use super::folder::{
    Folder, META_FILE, STARTED_FILE, USAGE_FILE, WAL_FILE, newest_modified, read_session,
};

pub(crate) fn sessions_dir(home: &Path) -> PathBuf {
    home.join("agent-host").join("sessions")
}

pub(crate) fn folders_since(root: &Path, since: DateTime<Utc>) -> Result<Vec<Folder>, AgentError> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(AgentError::new(format!(
                "grok sessions folder not readable: {}: {error}",
                root.display()
            )));
        }
    };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let modified = newest_modified(&path).map_err(|error| AgentError::in_file(&path, error))?;
        let Some(modified) = modified.filter(|modified| *modified >= since) else {
            continue;
        };
        folders.push(Folder {
            id: entry.file_name().to_string_lossy().into_owned(),
            modified,
        });
    }
    Ok(folders)
}

fn folder_id(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let first = relative.components().next()?;
    Some(first.as_os_str().to_string_lossy().into_owned())
}

fn session_filter() -> ChangeFilter {
    Arc::new(
        |kind: ChangeKind, path: &Path| match path.file_name().and_then(OsStr::to_str) {
            Some(STARTED_FILE) => true,
            Some(META_FILE | USAGE_FILE | WAL_FILE) => {
                matches!(
                    kind,
                    ChangeKind::Create | ChangeKind::Modify | ChangeKind::Any
                )
            }
            _ => false,
        },
    )
}

pub struct GrokAgent {
    home: PathBuf,
    sessions: BTreeMap<String, Session>,
    reads: FileReads,
}

impl GrokAgent {
    pub fn new(home: PathBuf) -> GrokAgent {
        GrokAgent {
            home,
            sessions: BTreeMap::new(),
            reads: FileReads::default(),
        }
    }

    fn reload_all(&mut self, folders: impl IntoIterator<Item = String>) -> usize {
        let folders: Vec<String> = folders.into_iter().collect();
        if folders.is_empty() {
            return 0;
        }
        let active = read_active(&self.home);
        for id in &folders {
            self.reload(id, active.as_deref());
        }
        folders.len()
    }

    fn with_started_run(&self, root: &Path) -> Vec<String> {
        self.sessions
            .keys()
            .filter(|id| root.join(id).join(STARTED_FILE).exists())
            .cloned()
            .collect()
    }

    fn reload(&mut self, id: &str, active: Option<&[String]>) {
        let folder = sessions_dir(&self.home).join(id);
        let outcome = read_session(&folder, active);
        self.reads.note(&folder, &outcome);
        match outcome {
            Ok(Some(session)) => {
                self.sessions.insert(id.to_string(), session);
            }
            Ok(None) => {
                self.sessions.remove(id);
            }
            Err(_) => {}
        }
    }
}

impl Agent for GrokAgent {
    fn provider(&self) -> Provider {
        Provider::Grok
    }

    fn watch(&self) -> WatchSpec {
        let root = sessions_dir(&self.home);
        WatchSpec {
            folder: root.clone(),
            recursive: true,
            follows_folder: true,
            filter: session_filter(),
            label: "grok build sessions".to_string(),
            target: root,
        }
    }

    fn present(&self) -> bool {
        sessions_dir(&self.home).is_dir()
    }

    fn absent(&self) -> bool {
        !self.present()
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(self.sessions.values())
    }

    fn read_window(&mut self, window: ReadWindow) -> Result<ReadReport, AgentError> {
        self.reads.clear();
        let folders = folders_since(&sessions_dir(&self.home), window.since)?;
        let files = self.reload_all(folders.into_iter().map(|folder| folder.id));
        Ok(ReadReport {
            files,
            sessions: None,
        })
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, _window: ReadWindow) -> usize {
        let root = sessions_dir(&self.home);
        let mut changed: BTreeSet<String> = paths
            .iter()
            .filter_map(|path| folder_id(&root, path))
            .collect();
        changed.extend(self.with_started_run(&root));
        self.reload_all(changed)
    }

    fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, session)| session.is_stale(before, now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &stale {
            self.sessions.remove(id);
        }
        stale.len()
    }

    fn retry_failed(&mut self) {
        let folders = self.reads.to_retry().into_iter().filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        });
        self.reload_all(folders);
    }

    fn complete(&self) -> bool {
        self.reads.complete()
    }
}

#[cfg(test)]
mod tests;
