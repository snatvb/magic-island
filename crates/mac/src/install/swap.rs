use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use magic_island_unix::instance::claim_instance;
use magic_island_update::{ProgramSwap, UPDATED_PROGRAM_VARIABLE, UpdateHost};

const OPEN: &str = "/usr/bin/open";

pub struct UpdateHandover {
    old_app: u32,
    swap: ProgramSwap,
    staging: PathBuf,
    instance: String,
    opener: PathBuf,
    watched: Option<Child>,
}

impl UpdateHandover {
    pub fn new(old_app: u32, program: PathBuf, instance: String) -> Result<UpdateHandover, String> {
        let supervisor = std::env::current_exe().map_err(|error| error.to_string())?;
        let staging = staging_of(&supervisor)
            .ok_or_else(|| format!("{} is not a set aside bundle", supervisor.display()))?;
        Ok(UpdateHandover::in_staging(
            old_app, &program, staging, instance,
        ))
    }

    pub(super) fn in_staging(
        old_app: u32,
        bundle: &Path,
        staging: &Path,
        instance: String,
    ) -> UpdateHandover {
        UpdateHandover {
            old_app,
            swap: ProgramSwap::for_bundle(bundle, &staging.join("replaced"), staging),
            staging: staging.to_path_buf(),
            instance,
            opener: PathBuf::from(OPEN),
            watched: None,
        }
    }

    #[cfg(test)]
    pub(super) fn opened_by(mut self, opener: &str) -> UpdateHandover {
        self.opener = PathBuf::from(opener);
        self
    }

    fn open(&self) -> Command {
        let mut command = Command::new(&self.opener);
        command
            .env_remove(UPDATED_PROGRAM_VARIABLE)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    pub(super) fn stop_watching(&mut self) {
        if let Some(mut watched) = self.watched.take() {
            let _ = watched.kill();
            let _ = watched.wait();
        }
    }
}

pub(super) fn staging_of(supervisor: &Path) -> Option<&Path> {
    let previous = supervisor.ancestors().nth(3)?;
    let is_set_aside = previous.file_name()? == "previous";
    is_set_aside.then(|| previous.parent())?
}

impl UpdateHost for UpdateHandover {
    fn old_app_is_gone(&mut self) -> bool {
        std::os::unix::process::parent_id() != self.old_app
    }

    fn start_program(&mut self) -> Result<(), String> {
        let watched = self
            .open()
            .arg("-W")
            .arg(&self.swap.running)
            .spawn()
            .map_err(|error| error.to_string())?;
        self.watched = Some(watched);
        Ok(())
    }

    fn program_is_running(&mut self) -> bool {
        self.watched
            .as_mut()
            .is_some_and(|watched| matches!(watched.try_wait(), Ok(None)))
    }

    fn another_copy_runs(&mut self) -> bool {
        matches!(claim_instance(&self.instance), Ok(None))
    }

    fn put_old_program_back(&mut self) -> Result<(), String> {
        self.swap.put_back()?;
        let _ = fs::remove_dir_all(&self.staging);
        Ok(())
    }

    fn start_old_program(&mut self) -> Result<(), String> {
        self.stop_watching();
        self.open()
            .arg(&self.swap.running)
            .status()
            .map(drop)
            .map_err(|error| error.to_string())
    }
}

impl Drop for UpdateHandover {
    fn drop(&mut self) {
        self.stop_watching();
    }
}
