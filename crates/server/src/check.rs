use std::io;
use std::path::Path;

use magic_island_domain::session::Provider;
use magic_island_settings::{Settings, SyncSettings};
use magic_island_store::{codex_home, gemini_home, grok_home, logs_root, opencode_db};

use crate::VERSION_LINE;
use crate::system::{LimitProgram, PROGRAM, Places, ServiceState, System, service_state};

#[cfg(test)]
mod tests;

const JOURNAL: [&str; 6] = ["--user-unit", PROGRAM, "--lines", "20", "--output", "cat"];
const REFUSAL: &str = "cannot start: ";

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
    report.good(VERSION_LINE.to_string());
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
        add_machines(&mut report, system, &settings.sync.accept);
    }
    add_agents(&mut report, system, &settings.unwrap_or_default());
    add_service(&mut report, system, service);
    report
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

fn add_machines(report: &mut Report, system: &dyn System, accept: &[String]) {
    if accept.is_empty() {
        report.problem(
            "no machine may connect; run magic-island-server install --accept MACHINE".to_string(),
        );
        return;
    }
    let mut any_found = false;
    for machine in accept {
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

fn add_agents(report: &mut Report, system: &dyn System, settings: &Settings) {
    let programs = system.limit_programs(settings);
    let with_logs: Vec<Provider> = Provider::ALL
        .into_iter()
        .filter(|provider| has_logs(system, *provider))
        .collect();
    if with_logs.is_empty() {
        report.good("agents: no logs found yet".to_string());
    }
    for provider in with_logs {
        let limits = limits_text(provider, &programs);
        report.good(format!("{}: logs found{limits}", provider.name()));
    }
}

fn has_logs(system: &dyn System, provider: Provider) -> bool {
    let env = |name: &str| system.variable(name);
    let logs = match provider {
        Provider::Claude => logs_root(None, env),
        Provider::OpenCode => opencode_db(None, None, env),
        Provider::Codex => codex_home(None, None, env),
        Provider::Antigravity => gemini_home(None, None, env),
        Provider::Grok => grok_home(None, None, env),
    };
    logs.is_some_and(|path| path.exists())
}

fn limits_text(provider: Provider, programs: &[LimitProgram]) -> String {
    if !provider.has_limits() {
        return String::new();
    }
    let program = programs.iter().find(|known| known.provider == provider);
    match program {
        Some(LimitProgram {
            name, found: true, ..
        }) => format!(", limits: {name} found"),
        Some(LimitProgram { name, .. }) => format!(", limits: {name} not found"),
        None => format!(", limits: {} not found", provider.key()),
    }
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

fn last_refusal(system: &dyn System) -> Option<String> {
    let journal = system.run("journalctl", &JOURNAL).ok()?;
    let mut newest_first = journal.output.lines().rev();
    newest_first.find_map(|line| Some(line.split_once(REFUSAL)?.1.to_string()))
}
