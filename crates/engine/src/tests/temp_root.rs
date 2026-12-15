use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::Utc;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_pricing::PriceTable;

use crate::{Clock, DataSource};

pub(crate) struct TempRoot {
    pub(crate) path: PathBuf,
}

impl TempRoot {
    pub(crate) fn new(name: &str) -> TempRoot {
        let path =
            std::env::temp_dir().join(format!("magic-island-data-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempRoot { path }
    }

    pub(crate) fn missing(name: &str) -> TempRoot {
        let path =
            std::env::temp_dir().join(format!("magic-island-data-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        TempRoot { path }
    }

    pub(crate) fn write(&self, relative: &str, content: &str, modified: Option<SystemTime>) {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{content}\n")).unwrap();
        if let Some(modified) = modified {
            let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
        }
    }

    pub(crate) fn source(&self, clock: Clock) -> DataSource<Utc> {
        DataSource::new(PriceTable::embedded(), clock, Utc)
            .with_agent(Arc::new(ClaudeSpec::new(self.path.clone(), Vec::new())))
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
