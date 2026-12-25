use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use magic_island_update::{UpdateFailure, Version};

use super::failed::Failed;
use crate::system::{PROGRAM, System, make_executable, previous, staged};

const VERSION_ANSWER_SECONDS: &str = "10";

pub struct ProgramFiles {
    pub program: PathBuf,
    pub staged: PathBuf,
    pub previous: PathBuf,
}

impl ProgramFiles {
    pub fn of(program: PathBuf) -> ProgramFiles {
        ProgramFiles {
            staged: staged(&program),
            previous: previous(&program),
            program,
        }
    }

    pub fn refuse_the_previous_program(&self) -> Result<(), String> {
        if self.program != self.previous {
            return Ok(());
        }
        let program = self.program.display();
        Err(format!(
            "{program} is the version before an unfinished update; to go back to it: {program} install"
        ))
    }

    pub fn stage(
        &self,
        system: &dyn System,
        package: &[u8],
        offered: Version,
    ) -> Result<(), Failed> {
        write_program(&self.staged, package)
            .map_err(|error| cannot_write(&self.staged, &error))
            .and_then(|()| require_version(system, &self.staged, offered))
            .inspect_err(|_| {
                let _ = fs::remove_file(&self.staged);
            })
    }

    pub fn swap(&self) -> Result<(), Failed> {
        fs::read(&self.program)
            .and_then(|current| write_program(&self.previous, &current))
            .map_err(|error| cannot_write(&self.previous, &error))
            .and_then(|()| {
                fs::rename(&self.staged, &self.program)
                    .map_err(|error| cannot_write(&self.program, &error))
            })
            .inspect_err(|_| {
                let _ = fs::remove_file(&self.previous);
                let _ = fs::remove_file(&self.staged);
            })
    }
}

fn write_program(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    make_executable(path)?;
    file.sync_all()
}

fn cannot_write(path: &Path, error: &io::Error) -> Failed {
    Failed::new(
        UpdateFailure::Replace,
        format!("cannot write {}: {error}", path.display()),
    )
}

fn require_version(system: &dyn System, file: &Path, offered: Version) -> Result<(), Failed> {
    let path = file.to_string_lossy();
    let time_limit = ["--kill-after=1", VERSION_ANSWER_SECONDS];
    let reply = system
        .run(
            "timeout",
            &[&time_limit[..], &[&path, "--version"]].concat(),
        )
        .map_err(|error| format!("cannot try {offered}: timeout does not start: {error}"))?;
    if !reply.succeeded {
        let reason = match reply.error.trim() {
            "" => "it does not answer",
            reason => reason,
        };
        return Err(Failed::new(
            UpdateFailure::DidNotStart,
            format!("{offered} does not work here: {reason}"),
        ));
    }
    let answer = reply.output.trim();
    if answer != format!("{PROGRAM} {offered}") {
        return Err(Failed::from(format!(
            "the file of {offered} is another version: {answer}; try again later"
        )));
    }
    Ok(())
}
