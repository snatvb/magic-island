use std::ffi::OsString;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use std::{fs, io, thread};

use magic_island_domain::session::Provider;
use magic_island_engine::sources::limit_sources;
use magic_island_platform::HOME_VAR;
use magic_island_settings::{Settings, is_machine_name};
use magic_island_store::cli::Options;
use magic_island_store::{ledger_path, settings_path, update_note_file, xdg};
use magic_island_sync::{Network, Tailnet, tailnet_address};
use magic_island_update::UpdateNote;
use serde_json::Value;

#[cfg(test)]
pub mod fake;
#[cfg(test)]
mod tests;

pub const PROGRAM: &str = "magic-island-server";
pub const SERVICE: &str = "magic-island-server.service";

const NEEDS_SYSTEMD: &str = "this command needs Linux with systemd";
const NO_HOME: &str = "HOME is not set to a folder; log in as the user who runs the agents";
const START_CHECKS: usize = 6;
const START_CHECK_EVERY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub succeeded: bool,
    pub output: String,
    pub error: String,
}

#[derive(Clone, Debug)]
pub struct LimitProgram {
    pub provider: Provider,
    pub name: String,
    pub program: Option<PathBuf>,
}

pub trait System {
    fn run(&self, program: &str, arguments: &[&str]) -> io::Result<Reply>;
    fn pause(&self, duration: Duration);
    fn say(&self, line: &str);
    fn variable(&self, name: &str) -> Option<OsString>;
    fn running_file(&self) -> io::Result<PathBuf>;
    fn host_name(&self) -> Option<String>;
    fn tailnet_address(&self) -> Option<Ipv4Addr>;
    fn address_of(&self, machine: &str) -> Option<IpAddr>;
    fn limit_programs(&self, settings: &Settings) -> Vec<LimitProgram>;
}

pub struct ThisMachine;

impl System for ThisMachine {
    fn run(&self, program: &str, arguments: &[&str]) -> io::Result<Reply> {
        let finished = Command::new(program)
            .args(arguments)
            .stdin(Stdio::null())
            .output()?;
        Ok(Reply {
            succeeded: finished.status.success(),
            output: String::from_utf8_lossy(&finished.stdout).into_owned(),
            error: String::from_utf8_lossy(&finished.stderr).into_owned(),
        })
    }

    fn pause(&self, duration: Duration) {
        thread::sleep(duration);
    }

    fn say(&self, line: &str) {
        let _ = writeln!(io::stdout(), "{line}");
    }

    fn variable(&self, name: &str) -> Option<OsString> {
        magic_island_store::environment(name)
    }

    fn running_file(&self) -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    fn host_name(&self) -> Option<String> {
        fs::read_to_string("/proc/sys/kernel/hostname").ok()
    }

    fn tailnet_address(&self) -> Option<Ipv4Addr> {
        tailnet_address()
    }

    fn address_of(&self, machine: &str) -> Option<IpAddr> {
        let addresses = Tailnet.addresses_of(machine, 0);
        addresses.first().map(|address| address.ip())
    }

    fn limit_programs(&self, settings: &Settings) -> Vec<LimitProgram> {
        limit_sources(&Options::default(), settings)
            .iter()
            .map(|source| LimitProgram {
                provider: source.provider,
                name: source.probe.name().to_string(),
                program: source.probe.command().map(|command| command.program),
            })
            .collect()
    }
}

pub struct Places {
    pub program: PathBuf,
    pub unit: PathBuf,
    pub start_link: PathBuf,
    pub settings: PathBuf,
    pub history: PathBuf,
}

impl Places {
    pub fn find(system: &dyn System) -> Result<Places, String> {
        let env = |name: &str| system.variable(name);
        let home = env(HOME_VAR)
            .and_then(|home| home.into_string().ok())
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .ok_or(NO_HOME)?;
        let config = xdg::settings_base(&env).ok_or(NO_HOME)?;
        let units = config.join("systemd").join("user");
        Ok(Places {
            program: home.join(".local").join("bin").join(PROGRAM),
            unit: units.join(SERVICE),
            start_link: units.join("default.target.wants").join(SERVICE),
            settings: settings_path(None, env).ok_or(NO_HOME)?,
            history: ledger_path(None, None, None, env).ok_or(NO_HOME)?,
        })
    }
}

pub fn update_note(system: &dyn System) -> UpdateNote {
    UpdateNote::in_file(update_note_file(|name| system.variable(name)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceState {
    Running,
    Stopped,
    Failed,
    NotInstalled,
    Unknown(String),
}

pub fn refuse_sudo(system: &dyn System, command: &str) -> Result<(), String> {
    match system.variable("SUDO_USER") {
        Some(user) if !user.is_empty() => Err(format!(
            "run it without sudo: magic-island-server {command}"
        )),
        _ => Ok(()),
    }
}

pub fn require_systemd(system: &dyn System) -> Result<(), String> {
    match system.run("systemctl", &["--version"]) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(NEEDS_SYSTEMD.to_string()),
        Err(error) => Err(format!("systemctl does not start: {error}")),
    }
}

pub fn systemctl(system: &dyn System, arguments: &[&str]) -> Result<(), String> {
    let reply = user_systemctl(system, arguments)?;
    if reply.succeeded {
        return Ok(());
    }
    let command = arguments.join(" ");
    Err(format!(
        "systemctl --user {command} failed: {}",
        reply.error.trim()
    ))
}

pub fn service_state(system: &dyn System, unit: &Path) -> ServiceState {
    if !unit.exists() {
        return ServiceState::NotInstalled;
    }
    let reply = match user_systemctl(system, &["is-active", SERVICE]) {
        Ok(reply) => reply,
        Err(error) => return ServiceState::Unknown(error),
    };
    match reply.output.trim() {
        "active" => ServiceState::Running,
        "inactive" | "deactivating" => ServiceState::Stopped,
        // systemd calls the wait before an automatic restart "activating".
        "failed" | "activating" => ServiceState::Failed,
        _ => ServiceState::Unknown(reply.error.trim().to_string()),
    }
}

pub fn state_after_start(system: &dyn System, unit: &Path) -> ServiceState {
    for _ in 0..START_CHECKS {
        system.pause(START_CHECK_EVERY);
        let state = service_state(system, unit);
        if state != ServiceState::Running {
            return state;
        }
    }
    ServiceState::Running
}

pub fn runs_replaced_program(system: &dyn System) -> bool {
    let link = of_main_process(system, "readlink", "exe");
    link.is_some_and(|link| link.trim_end().ends_with(" (deleted)"))
}

pub fn path_of_service(system: &dyn System) -> Option<String> {
    let environment = of_main_process(system, "cat", "environ")?;
    let mut variables = environment.split('\0');
    variables.find_map(|variable| Some(variable.strip_prefix("PATH=")?.to_string()))
}

pub fn main_process(system: &dyn System) -> Option<u32> {
    let arguments = ["show", "--property=MainPID", "--value", SERVICE];
    let shown = user_systemctl(system, &arguments).ok()?;
    let pid = shown.output.trim().parse::<u32>().ok();
    pid.filter(|pid| *pid != 0)
}

fn of_main_process(system: &dyn System, reader: &str, what: &str) -> Option<String> {
    let pid = main_process(system)?;
    let read = system.run(reader, &[&format!("/proc/{pid}/{what}")]);
    read.ok().map(|read| read.output)
}

pub fn own_tailscale_name(system: &dyn System) -> Option<String> {
    let only_this_machine = ["status", "--json", "--peers=false"];
    let reply = system.run("tailscale", &only_this_machine).ok()?;
    let status: Value = serde_json::from_str(&reply.output).ok()?;
    let full_name = status["Self"]["DNSName"].as_str()?;
    let name = full_name.split('.').next()?;
    is_machine_name(name).then(|| name.to_string())
}

pub fn has_unproven_update(program: &Path) -> bool {
    previous(program).is_file() && !staged(program).exists()
}

pub fn staged(program: &Path) -> PathBuf {
    program.with_extension("new")
}

pub fn previous(program: &Path) -> PathBuf {
    program.with_extension("before-update")
}

pub fn install_copy(program: &Path) -> PathBuf {
    program.with_extension("copy")
}

#[cfg(unix)]
pub fn make_executable(file: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
pub fn make_executable(_file: &Path) -> io::Result<()> {
    Ok(())
}

pub fn user_systemctl(system: &dyn System, arguments: &[&str]) -> Result<Reply, String> {
    let arguments = [&["--user"], arguments].concat();
    system
        .run("systemctl", &arguments)
        .map_err(|error| format!("systemctl does not start: {error}"))
}
