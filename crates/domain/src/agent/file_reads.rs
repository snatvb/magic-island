use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct FileReads {
    failed: HashSet<PathBuf>,
}

impl FileReads {
    pub fn note<T>(&mut self, path: &Path, outcome: &io::Result<T>) {
        match outcome {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                self.failed.insert(path.to_path_buf());
            }
            _ => {
                self.failed.remove(path);
            }
        }
    }

    pub fn clear(&mut self) {
        self.failed.clear();
    }

    pub fn to_retry(&self) -> Vec<PathBuf> {
        self.failed.iter().cloned().collect()
    }

    pub fn complete(&self) -> bool {
        self.failed.is_empty()
    }
}

#[cfg(test)]
mod tests;
