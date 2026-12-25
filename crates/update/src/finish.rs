use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::{UpdateFailure, UpdateNote, UpdateProgress, UpdateStep, Version};

#[cfg(test)]
mod tests;

pub const UPDATED_PROGRAM_VARIABLE: &str = "MAGIC_ISLAND_UPDATED_PROGRAM";
const FINISH_FLAG: &str = "--finish-update";

pub trait UpdateHost {
    fn old_app_is_gone(&mut self) -> bool;
    fn start_program(&mut self) -> Result<(), String>;
    fn program_is_running(&mut self) -> bool;
    fn another_copy_runs(&mut self) -> bool;
    fn put_old_program_back(&mut self) -> Result<(), String>;

    fn start_old_program(&mut self) -> Result<(), String> {
        self.start_program()
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FinishTimings {
    pub quit_within: Duration,
    pub watch_for: Duration,
    pub go_back_within: Duration,
    pub look_every: Duration,
}

impl Default for FinishTimings {
    fn default() -> FinishTimings {
        FinishTimings {
            quit_within: Duration::from_secs(60),
            watch_for: Duration::from_secs(30),
            go_back_within: Duration::from_secs(10 * 60),
            look_every: Duration::from_millis(250),
        }
    }
}

pub fn supervisor_command(old_program: &Path, program: &Path, version: Version) -> Command {
    let arguments = [
        FINISH_FLAG.to_string(),
        std::process::id().to_string(),
        version.to_string(),
    ];
    let mut command = Command::new(old_program);
    command
        .args(arguments.map(OsString::from))
        .env(UPDATED_PROGRAM_VARIABLE, program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub fn finish_update(
    host: &mut dyn UpdateHost,
    note: &UpdateNote,
    version: Version,
    timings: FinishTimings,
) {
    if !old_app_quits(host, timings.quit_within, timings) {
        let is_back = go_back(host, note, version, UpdateFailure::Replace, timings).is_ok();
        if is_back && old_app_quits(host, timings.go_back_within, timings) {
            let _ = host.start_old_program();
        }
        return;
    }
    if host.start_program().is_ok() && new_version_stays(host, note, version, timings) {
        return;
    }
    if go_back(host, note, version, UpdateFailure::DidNotStart, timings).is_ok() {
        let _ = host.start_old_program();
    }
}

fn old_app_quits(host: &mut dyn UpdateHost, within: Duration, timings: FinishTimings) -> bool {
    let mut waited = Duration::ZERO;
    while !host.old_app_is_gone() {
        if waited >= within {
            return false;
        }
        host.pause(timings.look_every);
        waited += timings.look_every;
    }
    true
}

fn new_version_stays(
    host: &mut dyn UpdateHost,
    note: &UpdateNote,
    version: Version,
    timings: FinishTimings,
) -> bool {
    let mut watched = Duration::ZERO;
    loop {
        let runs = host.program_is_running() || host.another_copy_runs();
        let is_proven = !note.may_wait_for_proof_of(version);
        if is_proven || (runs && watched >= timings.watch_for) {
            return true;
        }
        if !runs {
            return false;
        }
        host.pause(timings.look_every);
        watched += timings.look_every;
    }
}

fn go_back(
    host: &mut dyn UpdateHost,
    note: &UpdateNote,
    version: Version,
    failure: UpdateFailure,
    timings: FinishTimings,
) -> Result<(), String> {
    let mut outcome = host.put_old_program_back();
    let mut tried_for = Duration::ZERO;
    while outcome.is_err() && tried_for < timings.go_back_within {
        host.pause(timings.look_every);
        tried_for += timings.look_every;
        outcome = host.put_old_program_back();
    }
    let _ = note.write(UpdateProgress {
        version,
        step: UpdateStep::Failed(failure),
    });
    outcome
}
