use std::fs;
use std::path::Path;
use std::time::Duration;

use magic_island_platform::http_get;
use magic_island_platform::instance::{InstanceGuard, claim_instance};
use magic_island_store::instance_name;
use magic_island_update::{
    RELEASE_PUBLIC_KEY, Release, UpdateChannel, UpdateFailure, UpdateStatus, UpdateStep, Version,
    judge,
};

use crate::check::{Report, read_settings};
use crate::system::{
    PROGRAM, Places, SERVICE, ServiceState, System, has_unproven_update, refuse_sudo,
    runs_replaced_program, service_state, state_after_start, systemctl,
};

mod failed;
mod files;
mod source;
#[cfg(test)]
mod tests;
mod told;

use failed::Failed;
use files::ProgramFiles;
use source::ReleaseSource;
use told::ToldProgress;

const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
const STABLE_ONLY: &str = "only stable releases were checked; to get pre-releases too: magic-island-server update --prerelease";
const SEE_WHY: &str = "see why: journalctl --user-unit magic-island-server";
const ACTIVE_CHECKS: usize = 20;
const ACTIVE_CHECK_EVERY: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    Newest { prerelease: bool },
    Exactly(Version),
}

impl Wanted {
    fn told_version(self) -> Option<Version> {
        match self {
            Wanted::Newest { .. } => None,
            Wanted::Exactly(version) => Some(version),
        }
    }
}

pub fn update(system: &dyn System, wanted: Wanted) -> Result<Report, String> {
    let github = ReleaseSource {
        get: &http_get,
        public_key: RELEASE_PUBLIC_KEY,
    };
    update_from(&github, system, wanted)
}

fn update_from(
    source: &ReleaseSource,
    system: &dyn System,
    wanted: Wanted,
) -> Result<Report, String> {
    refuse_sudo(system, "update")?;
    let told = ToldProgress::of(system, wanted.told_version());
    try_update(source, system, wanted, &told).map_err(|failed| {
        told.tell(UpdateStep::Failed(failed.why));
        failed.text
    })
}

fn try_update(
    source: &ReleaseSource,
    system: &dyn System,
    wanted: Wanted,
    told: &ToldProgress,
) -> Result<Report, Failed> {
    let places = Places::find(system)?;
    let program = system
        .running_file()
        .and_then(|file| file.canonicalize())
        .map_err(|error| format!("cannot find the file of this program: {error}"))?;
    let files = ProgramFiles::of(program);
    files.refuse_the_previous_program()?;
    let _only_update = claim_update(&files.program)?;
    let current = current_version();
    if wanted.told_version() > Some(current) {
        told.tell(UpdateStep::Downloading);
    } else {
        told.forget_untrue(current);
    }
    finish_last_update(system, &places, &files, told)?;

    let mut lines = Vec::new();
    let release = newer_release(source, &places.settings, wanted, &mut lines)?;
    let Some(release) = release else {
        let renewed = renew_older_service(system, &places, &files.program);
        let has_problems = matches!(renewed, Some(Err(_)));
        lines.extend(renewed.map(|renewed| match renewed {
            Ok(()) => format!("the service still ran an older version; now it runs {current}"),
            Err(problem) => format!(
                "the service still ran an older version; {current} does not work here: {problem}; {SEE_WHY}"
            ),
        }));
        return Ok(Report {
            lines,
            has_problems,
        });
    };

    let offered = release.version;
    source
        .signed_package(&release)
        .and_then(|package| files.stage(system, &package, offered))
        .and_then(|()| {
            told.tell(UpdateStep::Installing);
            files.swap()
        })
        .map_err(Failed::with_nothing_changed)?;

    let mut service = service_of(system, &places, &files.program);
    if matches!(service, Some(ServiceState::Running | ServiceState::Failed)) {
        try_version(system, &places.unit, offered).map_err(|problem| {
            let previous = current.to_string();
            roll_back(system, &places, &files, told, offered, &previous, &problem)
        })?;
        service = Some(ServiceState::Running);
    }
    let is_proven = matches!(service, None | Some(ServiceState::Running));
    lines.push(format!("updated from {current} to {offered}"));
    lines.push(service_line(service.as_ref(), &files.program));
    if is_proven {
        let _ = fs::remove_file(&files.previous);
        told.forget_untrue(offered);
    } else {
        told.tell(UpdateStep::Failed(UpdateFailure::Other));
        lines.push(format!(
            "{current} stays in {} until {offered} has worked as a service",
            files.previous.display()
        ));
    }
    Ok(Report {
        lines,
        has_problems: matches!(service, Some(ServiceState::Unknown(_))),
    })
}

fn newer_release(
    source: &ReleaseSource,
    settings: &Path,
    wanted: Wanted,
    lines: &mut Vec<String>,
) -> Result<Option<Release>, Failed> {
    let current = current_version();
    let prerelease = match wanted {
        Wanted::Newest { prerelease } => prerelease,
        Wanted::Exactly(version) if version > current => {
            return source.published(version).map(Some);
        }
        Wanted::Exactly(version) => {
            lines.push(format!(
                "{version} is not newer than {current}, so it was not installed"
            ));
            return Ok(None);
        }
    };
    let (channel, warning) = channel(prerelease, settings);
    lines.extend(warning);
    if let UpdateStatus::Available(release) = judge(current, source.newest(channel)?) {
        return Ok(Some(release));
    }
    lines.push(format!("{current} is the latest"));
    if channel == UpdateChannel::Stable {
        lines.push(STABLE_ONLY.to_string());
    }
    Ok(None)
}

fn finish_last_update(
    system: &dyn System,
    places: &Places,
    files: &ProgramFiles,
    told: &ToldProgress,
) -> Result<(), Failed> {
    if has_unproven_update(&files.program) {
        let current = current_version();
        let run_again = match service_of(system, places, &files.program) {
            None => None,
            Some(ServiceState::Running | ServiceState::Failed) => {
                try_version(system, &places.unit, current).map_err(|problem| {
                    let previous = "the previous version";
                    roll_back(system, places, files, told, current, previous, &problem)
                })?;
                system.say(&format!("{current} works, the update to it is finished"));
                None
            }
            Some(ServiceState::Stopped) => Some(format!(
                "the service is stopped\nstart it and run this again: systemctl --user start {PROGRAM}"
            )),
            Some(ServiceState::NotInstalled) => Some(format!(
                "there is no service here\ninstall it and run this again: {} install",
                files.program.display()
            )),
            Some(ServiceState::Unknown(reason)) => Some(format!(
                "systemd does not answer: {reason}\nlog in as the user of the service and run this again"
            )),
        };
        if let Some(run_again) = run_again {
            return Err(Failed::from(format!(
                "{current} has not worked as a service yet, and {run_again}\nor go back to the version before: {} install",
                files.previous.display()
            )));
        }
    }
    let _ = fs::remove_file(&files.previous);
    Ok(())
}

fn renew_older_service(
    system: &dyn System,
    places: &Places,
    program: &Path,
) -> Option<Result<(), String>> {
    let is_older = service_of(system, places, program) == Some(ServiceState::Running)
        && runs_replaced_program(system);
    is_older.then(|| try_version(system, &places.unit, current_version()))
}

fn claim_update(program: &Path) -> Result<InstanceGuard, String> {
    match claim_instance(&instance_name(Some(program))) {
        Ok(Some(claimed)) => Ok(claimed),
        Ok(None) => Err("another update is running; wait until it ends".to_string()),
        Err(error) => Err(format!(
            "cannot check whether another update is running: {error}; run it as the owner of {}",
            program.display()
        )),
    }
}

fn channel(prerelease: bool, settings: &Path) -> (UpdateChannel, Option<String>) {
    if prerelease {
        return (UpdateChannel::Prerelease, None);
    }
    match read_settings(settings) {
        Ok(settings) => (settings.update_channel, None),
        Err(problem) => (
            UpdateChannel::Stable,
            Some(format!(
                "settings: {problem}; only stable releases are checked until then"
            )),
        ),
    }
}

fn current_version() -> Version {
    Version::parse(PACKAGE_VERSION).expect("the package version is X.Y.Z")
}

fn service_of(system: &dyn System, places: &Places, program: &Path) -> Option<ServiceState> {
    let installed = places.program.canonicalize();
    let is_installed = installed.is_ok_and(|installed| installed == program);
    is_installed.then(|| service_state(system, &places.unit))
}

fn try_version(system: &dyn System, unit: &Path, version: Version) -> Result<(), String> {
    system.say(&format!("trying {version}, this takes up to 15 seconds"));
    restart(system, unit)
}

fn restart(system: &dyn System, unit: &Path) -> Result<(), String> {
    systemctl(system, &["restart", SERVICE])?;
    for _ in 0..ACTIVE_CHECKS {
        system.pause(ACTIVE_CHECK_EVERY);
        if service_state(system, unit) == ServiceState::Running {
            return match state_after_start(system, unit) {
                ServiceState::Running => Ok(()),
                _ => Err("the service stopped right after the start".to_string()),
            };
        }
    }
    Err("the service did not start within 10 seconds".to_string())
}

fn roll_back(
    system: &dyn System,
    places: &Places,
    files: &ProgramFiles,
    told: &ToldProgress,
    tried: Version,
    previous: &str,
    problem: &str,
) -> Failed {
    let failure = format!("{tried} does not work here: {problem}");
    if let Err(error) = fs::rename(&files.previous, &files.program) {
        return Failed::from(format!(
            "{failure}\n{previous} could not be put back: {error}\nput it back yourself: mv {} {}, then systemctl --user restart {PROGRAM}",
            files.previous.display(),
            files.program.display()
        ));
    }
    let why = told.tell_went_back_from(tried);
    let text = match restart(system, &places.unit) {
        Ok(()) => format!("{failure}\n{previous} is back and running; {SEE_WHY}"),
        Err(problem) => format!("{failure}\n{previous} is back, but {problem}; {SEE_WHY}"),
    };
    Failed::new(why, text)
}

fn service_line(service: Option<&ServiceState>, program: &Path) -> String {
    match service {
        Some(ServiceState::Running) => "service: running".to_string(),
        Some(ServiceState::Stopped | ServiceState::Failed) => {
            format!("service: not running; start it: systemctl --user start {PROGRAM}")
        }
        None | Some(ServiceState::NotInstalled) => format!(
            "this file does not run as a service; to install it: {} install",
            program.display()
        ),
        Some(ServiceState::Unknown(reason)) => format!(
            "service: systemd does not answer: {reason}; restart it yourself: systemctl --user restart {PROGRAM}"
        ),
    }
}
