use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::{UpdateProgress, UpdateStep, Version};

#[cfg(test)]
pub(crate) mod tests;

#[derive(Clone, Debug, Default)]
pub struct UpdateNote {
    file: Option<PathBuf>,
}

impl UpdateNote {
    pub fn in_file(file: Option<PathBuf>) -> UpdateNote {
        UpdateNote { file }
    }

    pub fn read(&self) -> Option<UpdateProgress> {
        self.try_read().ok().flatten()
    }

    pub fn write(&self, progress: UpdateProgress) -> io::Result<()> {
        let file = self.file.as_deref().ok_or(io::Error::new(
            io::ErrorKind::NotFound,
            "there is no data folder",
        ))?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = file.with_extension("json.tmp");
        write_whole_file(&temporary, progress.to_json().to_string().as_bytes())
            .and_then(|()| fs::rename(&temporary, file))
            .inspect_err(|_| {
                let _ = fs::remove_file(&temporary);
            })
    }

    pub fn remove(&self) -> io::Result<()> {
        match self.file.as_deref().map(fs::remove_file) {
            Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    pub fn prove(&self, running: Version) -> io::Result<()> {
        if self.try_read()? == Some(installing(running)) {
            self.remove()?;
        }
        Ok(())
    }

    pub fn failure_at_start(&self, running: Version) -> Option<UpdateProgress> {
        let told = self.read()?;
        if told != installing(running) && told.version <= running {
            let _ = self.remove();
            return None;
        }
        matches!(told.step, UpdateStep::Failed(_)).then_some(told)
    }

    pub fn may_say_installing(&self) -> bool {
        self.try_read().map_or(true, |told| {
            told.is_some_and(|told| told.step == UpdateStep::Installing)
        })
    }

    pub(crate) fn may_wait_for_proof_of(&self, version: Version) -> bool {
        self.try_read()
            .map_or(true, |told| told == Some(installing(version)))
    }

    fn try_read(&self) -> io::Result<Option<UpdateProgress>> {
        let Some(file) = &self.file else {
            return Ok(None);
        };
        match fs::read(file) {
            Ok(bytes) => Ok(parse(&bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

pub fn installing(version: Version) -> UpdateProgress {
    UpdateProgress {
        version,
        step: UpdateStep::Installing,
    }
}

pub fn write_whole_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn parse(bytes: &[u8]) -> Option<UpdateProgress> {
    let value = serde_json::from_slice(bytes).ok()?;
    UpdateProgress::of_json(&value)
}
