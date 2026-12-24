use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use magic_island_platform::http_get;
use magic_island_platform::instance::{InstanceGuard, claim_instance};
use magic_island_store::instance_name;
use magic_island_update::{
    CheckError, HttpReply, PackageKind, RELEASE_PUBLIC_KEY, Release, UpdateChannel, UpdateStatus,
    Version, fetch_bytes, fetch_newest, judge, pick_package, verify_with,
};

use crate::check::{Report, read_settings};
use crate::system::{
    PROGRAM, Places, SERVICE, ServiceState, System, has_unproven_update, make_executable, previous,
    refuse_sudo, runs_replaced_program, service_state, staged, state_after_start, systemctl,
};

#[cfg(test)]
mod tests;

const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
const STABLE_ONLY: &str = "only stable releases were checked; to get pre-releases too: magic-island-server update --prerelease";
const SEE_WHY: &str = "see why: journalctl --user-unit magic-island-server";
const VERSION_ANSWER_SECONDS: &str = "10";
const ACTIVE_CHECKS: usize = 20;
const ACTIVE_CHECK_EVERY: Duration = Duration::from_millis(500);

type Get<'a> = &'a dyn Fn(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>;

struct ReleaseSource<'a> {
    get: Get<'a>,
    public_key: &'a str,
}

pub fn update(system: &dyn System, prerelease: bool) -> Result<Report, String> {
    let github = ReleaseSource {
        get: &http_get,
        public_key: RELEASE_PUBLIC_KEY,
    };
    update_from(&github, system, prerelease)
}

fn update_from(
    source: &ReleaseSource,
    system: &dyn System,
    prerelease: bool,
) -> Result<Report, String> {
    refuse_sudo(system, "update")?;
    let places = Places::find(system)?;
    let program = system
        .running_file()
        .and_then(|file| file.canonicalize())
        .map_err(|error| format!("cannot find the file of this program: {error}"))?;
    let files = ProgramFiles::of(program);
    files.refuse_the_previous_program()?;
    let _only_update = claim_update(&files.program)?;
    finish_last_update(system, &places, &files)?;

    let (channel, warning) = channel(prerelease, &places.settings);
    let mut lines = Vec::from_iter(warning);
    let current = current_version();
    let newest = source.newest(channel)?;
    let UpdateStatus::Available(release) = judge(current, newest) else {
        lines.push(format!("{current} is the latest"));
        if channel == UpdateChannel::Stable {
            lines.push(STABLE_ONLY.to_string());
        }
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
        .and_then(|()| files.swap())
        .map_err(|problem| format!("{problem}\nNothing was changed."))?;

    let service = service_of(system, &places, &files.program);
    if service == Some(ServiceState::Running) {
        try_version(system, &places.unit, offered).map_err(|problem| {
            let previous = current.to_string();
            roll_back(system, &places, &files, offered, &previous, &problem)
        })?;
    }
    let is_proven = matches!(service, None | Some(ServiceState::Running));
    lines.push(format!("updated from {current} to {offered}"));
    lines.push(service_line(service.as_ref(), &files.program));
    if is_proven {
        let _ = fs::remove_file(&files.previous);
    } else {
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

fn finish_last_update(
    system: &dyn System,
    places: &Places,
    files: &ProgramFiles,
) -> Result<(), String> {
    if has_unproven_update(&files.program) {
        let current = current_version();
        let run_again = match service_of(system, places, &files.program) {
            None => None,
            Some(ServiceState::Running | ServiceState::Failed) => {
                try_version(system, &places.unit, current).map_err(|problem| {
                    let previous = "the previous version";
                    roll_back(system, places, files, current, previous, &problem)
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
            return Err(format!(
                "{current} has not worked as a service yet, and {run_again}\nor go back to the version before: {} install",
                files.previous.display()
            ));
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

impl ReleaseSource<'_> {
    fn newest(&self, channel: UpdateChannel) -> Result<Option<Release>, String> {
        fetch_newest(channel, self.get)
            .map_err(|error: CheckError| format!("{error}; try again later"))
    }

    fn signed_package(&self, release: &Release) -> Result<Vec<u8>, String> {
        let version = release.version;
        let package = pick_package(release, PackageKind::LinuxServer).ok_or(format!(
            "{version} has no server for Linux; try again later"
        ))?;
        let signature = package.signature.ok_or(format!(
            "{version} is not signed, so it cannot be trusted; try again later"
        ))?;
        let download = |url: &str| {
            fetch_bytes(url, self.get)
                .map_err(|error| format!("cannot download {version}: {error}; try again later"))
        };
        let bytes = download(&package.asset.download_url)?;
        let signature = download(&signature.download_url)?;
        verify_with(
            self.public_key,
            &bytes,
            &String::from_utf8_lossy(&signature),
        )
        .map_err(|_| {
            format!("the file of {version} does not match its signature; try again later")
        })?;
        Ok(bytes)
    }
}

struct ProgramFiles {
    program: PathBuf,
    staged: PathBuf,
    previous: PathBuf,
}

impl ProgramFiles {
    fn of(program: PathBuf) -> ProgramFiles {
        ProgramFiles {
            staged: staged(&program),
            previous: previous(&program),
            program,
        }
    }

    fn refuse_the_previous_program(&self) -> Result<(), String> {
        if self.program != self.previous {
            return Ok(());
        }
        let program = self.program.display();
        Err(format!(
            "{program} is the version before an unfinished update; to go back to it: {program} install"
        ))
    }

    fn stage(&self, system: &dyn System, package: &[u8], offered: Version) -> Result<(), String> {
        write_program(&self.staged, package)
            .map_err(|error| cannot_write(&self.staged, &error))
            .and_then(|()| require_version(system, &self.staged, offered))
            .inspect_err(|_| {
                let _ = fs::remove_file(&self.staged);
            })
    }

    fn swap(&self) -> Result<(), String> {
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

fn cannot_write(path: &Path, error: &io::Error) -> String {
    format!("cannot write {}: {error}", path.display())
}

fn require_version(system: &dyn System, file: &Path, offered: Version) -> Result<(), String> {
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
        return Err(format!("{offered} does not work here: {reason}"));
    }
    let answer = reply.output.trim();
    if answer != format!("{PROGRAM} {offered}") {
        return Err(format!(
            "the file of {offered} is another version: {answer}; try again later"
        ));
    }
    Ok(())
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
    tried: Version,
    previous: &str,
    problem: &str,
) -> String {
    let failure = format!("{tried} does not work here: {problem}");
    if let Err(error) = fs::rename(&files.previous, &files.program) {
        return format!(
            "{failure}\n{previous} could not be put back: {error}\nput it back yourself: mv {} {}, then systemctl --user restart {PROGRAM}",
            files.previous.display(),
            files.program.display()
        );
    }
    match restart(system, &places.unit) {
        Ok(()) => format!("{failure}\n{previous} is back and running; {SEE_WHY}"),
        Err(problem) => format!("{failure}\n{previous} is back, but {problem}; {SEE_WHY}"),
    }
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
