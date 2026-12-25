use std::io;
use std::path::{Path, PathBuf};

use magic_island_domain::agent::find_program;
use magic_island_domain::session::Provider;
use magic_island_platform::HOME_VAR;
use magic_island_settings::{Settings, SyncSettings};
use magic_island_store::{codex_home, gemini_home, grok_home, logs_root, opencode_db};
use magic_island_sync::own_version;
use magic_island_update::UpdateStep;

use crate::VERSION_LINE;
use crate::system::{
    LimitProgram, PROGRAM, Places, ServiceState, System, has_unproven_update, own_tailscale_name,
    path_of_service, runs_replaced_program, service_state, update_note,
};

#[cfg(test)]
mod tests;

const JOURNAL: [&str; 6] = ["--user-unit", PROGRAM, "--lines", "20", "--output", "cat"];
const LISTENING: [&str; 8] = [
    "--user-unit",
    PROGRAM,
    "--grep",
    "sync: (listening|cannot listen) on port",
    "--lines",
    "1",
    "--output",
    "cat",
];
const NOT_LISTENING: &str = "cannot listen on port ";
const REFUSAL: &str = "cannot start: ";
const NAME_UNKNOWN: &str =
    "on your other machines add this one by its name in Tailscale; tailscale status shows it";

#[derive(Debug, Default)]
pub struct Report {
    pub lines: Vec<String>,
    pub has_problems: bool,
}

impl Report {
    fn good(&mut self, line: String) {
        self.lines.push(line);
    }

    fn problem(&mut self, line: String) {
        self.lines.push(line);
        self.has_problems = true;
    }
}

pub fn check(system: &dyn System) -> Result<Report, String> {
    let places = Places::find(system)?;
    let service = service_state(system, &places.unit);
    Ok(report(system, &places, service))
}

pub fn report(system: &dyn System, places: &Places, service: ServiceState) -> Report {
    let mut report = Report::default();
    let is_running = service == ServiceState::Running;
    let is_older = is_running && runs_replaced_program(system);
    report.good(version_line(system, is_older));
    let settings = read_settings(&places.settings);
    match &settings {
        Ok(settings) => add_name(&mut report, &settings.sync),
        Err(problem) => report.problem(format!("settings: {problem}")),
    }
    match system.tailnet_address() {
        Some(address) => report.good(format!("Tailscale: {address}")),
        None => report.problem("Tailscale is not running; start it: sudo tailscale up".to_string()),
    }
    if let Ok(settings) = &settings {
        add_machines(&mut report, system, &settings.sync.machines());
    }
    let settings = settings.unwrap_or_default();
    let service_path = is_running.then(|| path_of_service(system)).flatten();
    add_agents(&mut report, system, service_path.as_deref(), &settings);
    let how_to_finish = match service {
        ServiceState::Failed => Some("finish it: magic-island-server update"),
        ServiceState::Stopped => {
            Some("start the service, then finish it: magic-island-server update")
        }
        _ => None,
    };
    if is_older {
        report.problem(format!(
            "service: running an older version; restart it: systemctl --user restart {PROGRAM}"
        ));
    } else {
        add_service(&mut report, system, service);
    }
    let must_listen = is_running && !settings.sync.accept.is_empty();
    if let Some(problem) = must_listen.then(|| port_problem(system)).flatten() {
        report.problem(problem);
    }
    if let Some(how) = how_to_finish
        && has_unproven_update(&places.program)
    {
        report.problem(format!("the last update is not finished; {how}"));
    }
    if let Some(problem) = failed_update(system) {
        report.problem(problem);
    }
    report.good(what_to_add_elsewhere(system));
    report
}

fn failed_update(system: &dyn System) -> Option<String> {
    let told = update_note(system).read()?;
    match told.step {
        UpdateStep::Failed(failure) if told.version > own_version() => {
            let version = told.version;
            Some(format!("the last update to {version} failed: {failure}"))
        }
        _ => None,
    }
}

fn what_to_add_elsewhere(system: &dyn System) -> String {
    own_tailscale_name(system).map_or_else(
        || NAME_UNKNOWN.to_string(),
        |name| format!("on your other machines add: {name}"),
    )
}

fn version_line(system: &dyn System, is_older: bool) -> String {
    match system.running_file() {
        Ok(file) if is_older => format!(
            "{VERSION_LINE} is the version of {}, not of the running service",
            file.display()
        ),
        _ => VERSION_LINE.to_string(),
    }
}

pub fn read_settings(path: &Path) -> Result<Settings, String> {
    let unusable = |reason: String| {
        let place = reason.lines().next().unwrap_or_default();
        format!("{}: {place}; fix the file or remove it", path.display())
    };
    match std::fs::read_to_string(path) {
        Ok(text) => Settings::from_toml(&text).map_err(|error| unusable(error.to_string())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(unusable(error.to_string())),
    }
}

fn add_name(report: &mut Report, sync: &SyncSettings) {
    match sync.usable_name() {
        Some(name) => report.good(format!("name: {name}")),
        None => {
            report.problem("name: not set; run magic-island-server install --name NAME".to_string())
        }
    }
}

fn add_machines(report: &mut Report, system: &dyn System, machines: &[String]) {
    if machines.is_empty() {
        report.problem(
            "no machine may connect; run magic-island-server install --accept MACHINE".to_string(),
        );
        return;
    }
    let mut any_found = false;
    for machine in machines {
        match system.address_of(machine) {
            Some(address) => {
                any_found = true;
                report.good(format!("{machine}: {address}"));
            }
            None => report.good(format!(
                "{machine}: not found in Tailscale; tailscale status shows the names"
            )),
        }
    }
    report.has_problems |= !any_found;
}

fn add_agents(
    report: &mut Report,
    system: &dyn System,
    service_path: Option<&str>,
    settings: &Settings,
) {
    let programs = system.limit_programs(settings);
    let with_logs: Vec<Provider> = Provider::ALL
        .into_iter()
        .filter(|provider| has_logs(system, *provider))
        .collect();
    if with_logs.is_empty() {
        report.good("agents: no logs found yet".to_string());
    }
    for provider in with_logs {
        let limits = limits_text(system, provider, &programs, service_path);
        report.good(format!("{}: logs found{limits}", provider.name()));
    }
}

fn has_logs(system: &dyn System, provider: Provider) -> bool {
    let env = |name: &str| system.variable(name);
    let below = |home: Option<PathBuf>, folder: &str| home.map(|home| home.join(folder));
    let logs = match provider {
        Provider::Claude => vec![logs_root(None, env)],
        Provider::OpenCode => vec![opencode_db(None, None, env)],
        Provider::Codex => vec![below(codex_home(None, None, env), "sessions")],
        Provider::Antigravity => ["antigravity", "antigravity-cli"]
            .map(|product| below(gemini_home(None, None, env), product))
            .map(|product| below(product, "conversations"))
            .to_vec(),
        Provider::Grok => vec![below(grok_home(None, None, env), "agent-host/sessions")],
    };
    logs.into_iter().flatten().any(|logs| logs.exists())
}

fn limits_text(
    system: &dyn System,
    provider: Provider,
    programs: &[LimitProgram],
    service_path: Option<&str>,
) -> String {
    if !provider.has_limits() {
        return String::new();
    }
    let Some(known) = programs.iter().find(|known| known.provider == provider) else {
        return format!(", limits: {} not found", provider.key());
    };
    let name = &known.name;
    let for_service = service_path.is_some_and(|path| service_finds(system, known, path));
    match &known.program {
        Some(program)
            if service_path.is_some() && !for_service && is_in_terminal_path(system, program) =>
        {
            format!(
                ", limits: {name} found here, but not by the service; run magic-island-server install again"
            )
        }
        Some(_) => format!(", limits: {name} found"),
        None if for_service => format!(", limits: {name} found"),
        None => format!(", limits: {name} not found"),
    }
}

fn service_finds(system: &dyn System, known: &LimitProgram, service_path: &str) -> bool {
    let program = known.program.as_deref().and_then(Path::file_stem);
    let name = program.map_or(known.name.clone().into(), |name| name.to_string_lossy());
    let home = system.variable(HOME_VAR);
    find_program(&name, Some(service_path.into()), home, |path| {
        path.is_file()
    })
    .is_some()
}

fn is_in_terminal_path(system: &dyn System, program: &Path) -> bool {
    let path = system.variable("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|folder| program.parent() == Some(&folder))
}

fn add_service(report: &mut Report, system: &dyn System, service: ServiceState) {
    match service {
        ServiceState::Running => report.good("service: running".to_string()),
        ServiceState::Stopped => report.problem(
            "service: stopped; start it: systemctl --user start magic-island-server".to_string(),
        ),
        ServiceState::Failed => report.problem(format!(
            "service: stopped by an error{}; see more: journalctl --user-unit {PROGRAM}",
            last_refusal(system).map_or_else(String::new, |reason| format!(": {reason}"))
        )),
        ServiceState::NotInstalled => {
            report.problem("service: not installed; run magic-island-server install".to_string());
        }
        ServiceState::Unknown(reason) => {
            report.problem(format!("service: systemd does not answer: {reason}"));
        }
    }
}

fn port_problem(system: &dyn System) -> Option<String> {
    let journal = system.run("journalctl", &LISTENING).ok()?;
    let (_, reason) = journal.output.trim().split_once(NOT_LISTENING)?;
    Some(format!("{NOT_LISTENING}{reason}"))
}

fn last_refusal(system: &dyn System) -> Option<String> {
    let journal = system.run("journalctl", &JOURNAL).ok()?;
    let mut newest_first = journal.output.lines().rev();
    newest_first.find_map(|line| Some(line.split_once(REFUSAL)?.1.to_string()))
}
