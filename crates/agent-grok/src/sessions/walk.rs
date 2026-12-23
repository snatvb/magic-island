use std::cmp::Ordering;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use super::active::read_active;
use super::agent::{folders_since, sessions_dir};
use super::folder::{Folder, read_session};
use magic_island_domain::agent::{AgentError, HistoryWalk};
use magic_island_domain::session::Session;

pub struct GrokWalk {
    root: PathBuf,
    active: Option<Vec<String>>,
    folders: Vec<Folder>,
    next: usize,
}

impl GrokWalk {
    pub(crate) fn open(home: &Path, since: DateTime<Utc>) -> Result<GrokWalk, AgentError> {
        let root = sessions_dir(home);
        let mut folders = folders_since(&root, since)?;
        folders.sort_by(newest_first);
        Ok(GrokWalk {
            root,
            active: read_active(home),
            folders,
            next: 0,
        })
    }

    pub(crate) fn empty() -> GrokWalk {
        GrokWalk {
            root: PathBuf::new(),
            active: None,
            folders: Vec::new(),
            next: 0,
        }
    }
}

fn newest_first(a: &Folder, b: &Folder) -> Ordering {
    b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id))
}

impl HistoryWalk for GrokWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        self.folders.get(self.next).map(|folder| folder.modified)
    }

    fn step(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        let Some(folder) = self.folders.get(self.next) else {
            return Ok(());
        };
        let path = self.root.join(&folder.id);
        match read_session(&path, self.active.as_deref()) {
            Ok(Some(session)) => visit(&session),
            Ok(None) => {}
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {}
            Err(error) => return Err(AgentError::in_file(&path, error)),
        }
        self.next += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
