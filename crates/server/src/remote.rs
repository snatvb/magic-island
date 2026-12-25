use std::path::PathBuf;

use magic_island_headless::{OwnUpdates, Updater};
use magic_island_update::Version;

use crate::system::{Places, System, main_process, update_note, user_systemctl};
use crate::unit::environment_of_the_server;

#[cfg(test)]
mod tests;

const UPDATE_UNIT: &str = "magic-island-server-update";
const LIVING_STATES: [&str; 4] = ["active", "activating", "deactivating", "reloading"];

struct TransientUnit<'a> {
    system: &'a dyn System,
    program: PathBuf,
}

pub fn updates_of_the_service(system: &'static dyn System, process: u32) -> Option<OwnUpdates> {
    let updater = TransientUnit::for_the_service(system, process)?;
    Some(OwnUpdates {
        note: update_note(system),
        updater: Box::new(updater),
    })
}

impl TransientUnit<'_> {
    fn for_the_service(system: &dyn System, process: u32) -> Option<TransientUnit<'_>> {
        let program = Places::find(system).ok()?.program;
        let running = system.running_file().ok()?.canonicalize().ok()?;
        let is_installed = program.canonicalize().is_ok_and(|file| file == running);
        let is_the_service = is_installed && main_process(system) == Some(process);
        let can_start_units =
            || matches!(system.run("systemd-run", &["--version"]), Ok(reply) if reply.succeeded);
        (is_the_service && can_start_units()).then_some(TransientUnit { system, program })
    }
}

impl Updater for TransientUnit<'_> {
    fn is_updating(&self) -> bool {
        user_systemctl(self.system, &["is-active", UPDATE_UNIT])
            .is_ok_and(|reply| LIVING_STATES.contains(&reply.output.trim()))
    }

    fn start(&self, version: Version) -> Result<(), String> {
        let unit = format!("--unit={UPDATE_UNIT}");
        let mut arguments: Vec<String> = ["--user", "--collect", "--quiet", &unit]
            .map(str::to_string)
            .to_vec();
        let environment = environment_of_the_server(self.system);
        arguments.extend(environment.map(|assignment| format!("--setenv={assignment}")));
        arguments.push(self.program.to_string_lossy().into_owned());
        arguments.extend(["update", "--to", &version.to_string()].map(str::to_string));
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let reply = self
            .system
            .run("systemd-run", &arguments)
            .map_err(|error| format!("systemd-run does not start: {error}"))?;
        if reply.succeeded {
            Ok(())
        } else {
            Err(format!("systemd-run failed: {}", reply.error.trim()))
        }
    }
}
