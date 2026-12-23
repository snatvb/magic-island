use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use magic_island_domain::session::Session;

use crate::conversation::{self, Loaded};
use crate::layout::{self, ChangeStamp};

struct Tracked {
    db: PathBuf,
    modified: SystemTime,
    session: Session,
}

impl Tracked {
    fn beats(&self, db: &Path, modified: SystemTime) -> bool {
        self.db != db && self.modified >= modified
    }
}

#[derive(Default)]
pub struct ConversationStore {
    sessions: BTreeMap<String, Tracked>,
    stamps: HashMap<PathBuf, ChangeStamp>,
    warned: HashSet<String>,
    warnings: VecDeque<String>,
}

impl ConversationStore {
    pub fn ingest(&mut self, db: &Path) -> io::Result<()> {
        let Some(id) = layout::conversation_id(db) else {
            return Ok(());
        };
        let Some(stamp) = ChangeStamp::of(db)? else {
            return Ok(());
        };
        if self.stamps.get(db) == Some(&stamp) {
            return Ok(());
        }
        let loaded = conversation::load(db, &id)
            .map_err(|error| io::Error::other(format!("{}: {error}", db.display())))?;
        self.stamps.insert(db.to_path_buf(), stamp);
        if let Some(loaded) = loaded {
            self.keep(db, stamp.modified(), loaded);
        }
        Ok(())
    }

    pub fn is_current(&self, db: &Path) -> bool {
        matches!(ChangeStamp::of(db), Ok(Some(stamp)) if self.stamps.get(db) == Some(&stamp))
    }

    fn keep(&mut self, db: &Path, modified: SystemTime, loaded: Loaded) {
        self.note_warnings(loaded.warnings);
        let id = loaded.session.id().to_string();
        if self
            .sessions
            .get(&id)
            .is_some_and(|current| current.beats(db, modified))
        {
            return;
        }
        self.sessions.insert(
            id,
            Tracked {
                db: db.to_path_buf(),
                modified,
                session: loaded.session,
            },
        );
    }

    fn note_warnings(&mut self, warnings: Vec<String>) {
        for warning in warnings {
            if self.warned.insert(warning.clone()) {
                self.warnings.push_back(warning);
            }
        }
    }

    pub fn take_warning(&mut self) -> Option<String> {
        self.warnings.pop_front()
    }

    pub fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, tracked)| tracked.session.is_stale(before, now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &stale {
            if let Some(tracked) = self.sessions.remove(id) {
                self.stamps.remove(&tracked.db);
            }
        }
        stale.len()
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values().map(|tracked| &tracked.session)
    }
}

#[cfg(test)]
mod tests;
