use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{AgentError, HistoryWalk};
use magic_island_domain::session::Session;

use crate::conversation;
use crate::layout::{self, ConversationFile};

pub struct AntigravityWalk {
    units: Vec<ConversationFile>,
    next: usize,
}

impl AntigravityWalk {
    pub fn open(home: &Path, since: SystemTime) -> Result<AntigravityWalk, AgentError> {
        let files = layout::conversations(home).map_err(|error| {
            AgentError::new(format!(
                "antigravity folder not readable: {}: {error}",
                home.display()
            ))
        })?;
        let recent = files
            .into_iter()
            .filter(|file| file.modified >= since)
            .collect();
        Ok(AntigravityWalk {
            units: layout::newest_per_id(recent),
            next: 0,
        })
    }

    pub fn empty() -> AntigravityWalk {
        AntigravityWalk {
            units: Vec::new(),
            next: 0,
        }
    }
}

impl HistoryWalk for AntigravityWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        self.units
            .get(self.next)
            .map(|file| DateTime::<Utc>::from(file.modified))
    }

    fn step(&mut self, visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        let Some(file) = self.units.get(self.next) else {
            return Ok(());
        };
        let loaded = conversation::load(&file.db, &file.id)
            .map_err(|error| AgentError::in_file(&file.db, error))?;
        if let Some(loaded) = loaded {
            visit(&loaded.session);
        }
        self.next += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
