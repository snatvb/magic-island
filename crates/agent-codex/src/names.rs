use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use magic_island_core::tail::{LineTail, TailStatus};

const INDEX_FILE: &str = "session_index.jsonl";

pub(crate) fn index_path(home: &Path) -> PathBuf {
    home.join(INDEX_FILE)
}

#[derive(Deserialize)]
struct IndexLine {
    id: Option<String>,
    thread_name: Option<String>,
}

#[derive(Debug, Default)]
pub struct ThreadNames {
    tail: LineTail,
    names: HashMap<String, String>,
}

impl ThreadNames {
    pub fn read(&mut self, path: &Path) -> io::Result<Vec<(String, String)>> {
        let mut pairs = Vec::new();
        let outcome = self
            .tail
            .read_new_lines(path, |line| pairs.extend(parse_pair(line)));
        if matches!(outcome, Ok(TailStatus::Restarted)) {
            self.names.clear();
        }
        for (id, name) in &pairs {
            self.names.insert(id.clone(), name.clone());
        }
        match outcome {
            Ok(_) => Ok(pairs),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub fn name(&self, id: &str) -> Option<&str> {
        self.names.get(id).map(String::as_str)
    }
}

fn parse_pair(line: &str) -> Option<(String, String)> {
    let entry: IndexLine = serde_json::from_str(line).ok()?;
    Some((non_empty(entry.id)?, non_empty(entry.thread_name)?))
}

fn non_empty(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.is_empty())
}

#[cfg(test)]
pub(crate) mod tests;
