use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};

use crate::scan::{StreamPaths, cold_scan_files, group_by_stream};
use crate::store::SessionStore;
use magic_island_domain::agent::{AgentError, HistoryCover, HistoryWalk};
use magic_island_domain::session::Session;

struct Unit {
    session_id: String,
    modified: DateTime<Utc>,
    first_path: PathBuf,
    paths: Vec<PathBuf>,
}

impl Unit {
    fn new(group: StreamPaths, modified_by_path: &HashMap<PathBuf, SystemTime>) -> Unit {
        let modified = group
            .paths
            .iter()
            .map(|path| modified_by_path[path])
            .max()
            .expect("a stream group has at least one file");
        let first_path = group
            .paths
            .iter()
            .min()
            .expect("a stream group has at least one file")
            .clone();
        Unit {
            session_id: group.session_id,
            modified: DateTime::<Utc>::from(modified),
            first_path,
            paths: group.paths,
        }
    }
}

fn newest_first(a: &Unit, b: &Unit) -> std::cmp::Ordering {
    b.modified
        .cmp(&a.modified)
        .then_with(|| a.first_path.cmp(&b.first_path))
}

pub struct ClaudeWalk {
    store: SessionStore,
    units: Vec<Unit>,
    next: usize,
}

impl ClaudeWalk {
    pub fn open(
        root: &Path,
        filters: Vec<String>,
        since: SystemTime,
        cover: Option<HistoryCover>,
    ) -> io::Result<ClaudeWalk> {
        let mut store = SessionStore::new(root.to_path_buf(), filters);
        let mut files = cold_scan_files(root, since)?;
        if let Some(cover) = cover {
            store.claim_foreign(cover.claimed);
            files.retain(|file| !cover.held.contains(&file.path));
        }
        let modified_by_path: HashMap<PathBuf, SystemTime> = files
            .iter()
            .map(|file| (file.path.clone(), file.modified))
            .collect();
        let paths = files.into_iter().map(|file| file.path).collect();
        let mut units: Vec<Unit> = group_by_stream(root, paths)
            .into_iter()
            .map(|group| Unit::new(group, &modified_by_path))
            .collect();
        units.sort_by(newest_first);
        Ok(ClaudeWalk {
            store,
            units,
            next: 0,
        })
    }

    pub fn empty(root: &Path, filters: Vec<String>) -> ClaudeWalk {
        ClaudeWalk {
            store: SessionStore::new(root.to_path_buf(), filters),
            units: Vec::new(),
            next: 0,
        }
    }
}

impl HistoryWalk for ClaudeWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        self.units.get(self.next).map(|unit| unit.modified)
    }

    fn step(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        let Some(unit) = self.units.get(self.next) else {
            return Ok(());
        };
        ingest_stream(&mut self.store, &unit.paths)?;
        if let Some(session) = self.store.take_session(&unit.session_id) {
            visit(&session);
        }
        self.next += 1;
        Ok(())
    }
}

fn ingest_stream(store: &mut SessionStore, paths: &[PathBuf]) -> Result<(), AgentError> {
    for path in paths {
        if let Err(error) = store.ingest(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(AgentError::in_file(path, error));
        }
    }
    Ok(())
}
