use std::path::Path;
use std::{fs, io};

use magic_island_settings::{AddMachineError, SyncSettings, is_machine_name, is_same_machine};
use magic_island_store::{save_sync, write_atomically};

use crate::check::{Report, read_settings, report};
use crate::system::{
    Places, SERVICE, System, make_executable, neighbour, require_systemd, state_after_start,
    systemctl,
};
use crate::unit::unit_text;

#[cfg(test)]
mod tests;

const NO_NAME: &str = "this machine needs a name: --name NAME, up to 64 characters without a slash";
const NO_MACHINES: &str = "say which machine may connect: magic-island-server install --accept MACHINE, with its name in Tailscale";

#[derive(Debug, Default, PartialEq)]
pub struct InstallRequest {
    pub name: Option<String>,
    pub accept: Vec<String>,
}

#[derive(Default)]
struct Progress {
    done: Vec<String>,
}

impl Progress {
    fn step(&mut self, result: Result<(), String>, done: String) -> Result<(), String> {
        result.map_err(|failure| match self.done.as_slice() {
            [] => format!("{failure}\nNothing was changed."),
            done => format!(
                "{failure}\nAlready done: {}.\nFix the problem and run the same command again.",
                done.join("; ")
            ),
        })?;
        self.done.push(done);
        Ok(())
    }
}

pub fn install(system: &dyn System, request: &InstallRequest) -> Result<Report, String> {
    refuse_sudo(system, "install")?;
    require_systemd(system)?;
    let places = Places::find(system)?;
    let stored = read_settings(&places.settings)?.sync;
    let sync = with_request(&stored, request, system.host_name())?;

    let mut progress = Progress::default();
    progress.step(
        copy_program(system, &places.program)
            .map_err(|error| cannot_write(&places.program, &error)),
        format!("program in {}", places.program.display()),
    )?;
    progress.step(
        save_changed(&places.settings, &stored, &sync)
            .map_err(|error| cannot_write(&places.settings, &error)),
        format!("settings in {}", places.settings.display()),
    )?;
    progress.step(
        write_atomically(&places.unit, &unit_text(system, &places.program))
            .map_err(|error| cannot_write(&places.unit, &error)),
        format!("service file in {}", places.unit.display()),
    )?;
    progress.step(
        systemctl(system, &["daemon-reload"]),
        "service known to systemd".to_string(),
    )?;
    progress.step(
        systemctl(system, &["enable", SERVICE]),
        "service enabled".to_string(),
    )?;
    progress.step(
        systemctl(system, &["restart", SERVICE]),
        "service restarted".to_string(),
    )?;

    let mut lines = progress.done;
    lines.extend(linger_hint(system));
    let service = state_after_start(system, &places.unit);
    let checked = report(system, &places, service);
    lines.push(String::new());
    lines.extend(checked.lines);
    Ok(Report { lines, ..checked })
}

pub fn uninstall(system: &dyn System) -> Result<Report, String> {
    refuse_sudo(system, "uninstall")?;
    require_systemd(system)?;
    let places = Places::find(system)?;
    if places.unit.exists() {
        systemctl(system, &["disable", "--now", SERVICE])?;
    } else {
        // systemctl disable refuses a service without a unit file and leaves it running and linked.
        let _ = systemctl(system, &["stop", SERVICE]);
    }
    for file in [
        &places.unit,
        &places.start_link,
        &places.program,
        &neighbour(&places.program),
    ] {
        remove(file).map_err(|error| format!("cannot remove {}: {error}", file.display()))?;
    }
    systemctl(system, &["daemon-reload"])?;

    let mut lines = vec!["the server is removed".to_string()];
    for (what, file) in [("settings", &places.settings), ("history", &places.history)] {
        if file.exists() {
            lines.push(format!("kept: {what} in {}", file.display()));
        }
    }
    if lingers(system) {
        lines.push(format!(
            "your other services still start with the system; to stop that: loginctl disable-linger {}",
            user(system)
        ));
    }
    Ok(Report {
        lines,
        has_problems: false,
    })
}

fn refuse_sudo(system: &dyn System, command: &str) -> Result<(), String> {
    match system.variable("SUDO_USER") {
        Some(user) if !user.is_empty() => Err(format!(
            "run it without sudo: magic-island-server {command}"
        )),
        _ => Ok(()),
    }
}

fn with_request(
    stored: &SyncSettings,
    request: &InstallRequest,
    host_name: Option<String>,
) -> Result<SyncSettings, String> {
    let host_name = host_name.unwrap_or_default();
    let name = request
        .name
        .as_deref()
        .or(stored.usable_name())
        .unwrap_or(&host_name)
        .trim();
    if !is_machine_name(name) {
        return Err(NO_NAME.to_string());
    }
    let accept = with_accepted(&stored.accept, &request.accept)?;
    if accept.is_empty() {
        return Err(NO_MACHINES.to_string());
    }
    let is_this =
        |machine: &&String| is_same_machine(machine, name) || is_same_machine(machine, &host_name);
    if let Some(machine) = accept.iter().find(is_this) {
        return Err(format!(
            "{machine} is this machine; accept needs the names of your other machines"
        ));
    }
    Ok(SyncSettings {
        enabled: true,
        name: Some(name.to_string()),
        accept,
        incoming: false,
        ..stored.clone()
    })
}

fn with_accepted(listed: &[String], asked: &[String]) -> Result<Vec<String>, String> {
    let mut machines = SyncSettings {
        accept: listed.to_vec(),
        incoming: true,
        ..SyncSettings::default()
    };
    for machine in asked {
        match machines.add_machine(machine) {
            Ok(()) | Err(AddMachineError::AlreadyListed) => {}
            Err(AddMachineError::Empty | AddMachineError::NotAMachineName) => {
                return Err(format!(
                    "not a machine name: \"{machine}\"; --accept needs the name in Tailscale, like macbook-pro"
                ));
            }
        }
    }
    Ok(machines.accept)
}

fn copy_program(system: &dyn System, target: &Path) -> io::Result<()> {
    let running = system.running_file()?;
    if is_same_file(&running, target) {
        return Ok(());
    }
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let copy = neighbour(target);
    fs::copy(&running, &copy)
        .and_then(|_| make_executable(&copy))
        .and_then(|()| fs::rename(&copy, target))
        .inspect_err(|_| {
            let _ = fs::remove_file(&copy);
        })
}

fn is_same_file(one: &Path, other: &Path) -> bool {
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

fn save_changed(path: &Path, stored: &SyncSettings, sync: &SyncSettings) -> io::Result<()> {
    if stored == sync {
        return Ok(());
    }
    save_sync(path, sync)
}

fn cannot_write(path: &Path, error: &io::Error) -> String {
    format!("cannot write {}: {error}", path.display())
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn linger_hint(system: &dyn System) -> Option<String> {
    let user = user(system);
    // Without the name loginctl looks for a login session, and a shell in WSL or a container has none.
    let asked = system.run("loginctl", &["--no-ask-password", "enable-linger", &user]);
    if asked.is_ok_and(|reply| reply.succeeded) || lingers(system) {
        return None;
    }
    Some(format!(
        "the server stops when you log out; to keep it running: sudo loginctl enable-linger {user}"
    ))
}

fn lingers(system: &dyn System) -> bool {
    system
        .run(
            "loginctl",
            &["show-user", &user(system), "--property=Linger"],
        )
        .is_ok_and(|reply| reply.output.trim() == "Linger=yes")
}

fn user(system: &dyn System) -> String {
    ["USER", "LOGNAME"]
        .into_iter()
        .filter_map(|name| system.variable(name)?.into_string().ok())
        .find(|user| !user.is_empty())
        .unwrap_or_else(|| "$USER".to_string())
}
