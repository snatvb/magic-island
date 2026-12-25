use std::path::PathBuf;
use std::time::{Duration, Instant};

use magic_island_update::{
    CheckError, FinishTimings, HttpReply, InstallError, RELEASE_PUBLIC_KEY, Release,
    UPDATED_PROGRAM_VARIABLE, UpdateFailure, UpdateNote, UpdateProgress, UpdateStep, Version,
    fetch_bytes, fetch_version, installing, pick_package, verify_with,
};

use crate::platform;

#[cfg(test)]
pub(super) mod tests;

pub const SIGNATURE_FAILED: &str = "signature check failed";
const PROVEN_AFTER: Duration = Duration::from_secs(15);
const SWEEP_FOR: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Downloading,
    Verifying,
    Installing,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Step::Downloading => "Downloading…",
            Step::Verifying => "Verifying…",
            Step::Installing => "Installing…",
        }
    }

    pub fn told(self) -> UpdateStep {
        match self {
            Step::Downloading => UpdateStep::Downloading,
            Step::Verifying | Step::Installing => UpdateStep::Installing,
        }
    }
}

pub enum Wanted {
    Offered(Release),
    Tagged(Version),
}

impl Wanted {
    pub fn version(&self) -> Version {
        match self {
            Wanted::Offered(release) => release.version,
            Wanted::Tagged(version) => *version,
        }
    }
}

type Get = dyn Fn(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>;

type Replace<'a> = dyn Fn(&[u8], Version) -> Result<(), InstallError> + 'a;

pub struct Installer<'a> {
    pub get: &'a Get,
    pub public_key: &'a str,
    pub replace_program: &'a Replace<'a>,
    pub note: UpdateNote,
}

impl Installer<'_> {
    pub fn of_this_system(note: UpdateNote) -> Installer<'static> {
        Installer {
            get: &platform::http_get,
            public_key: RELEASE_PUBLIC_KEY,
            replace_program: &platform::install_package,
            note,
        }
    }

    pub fn install(&self, wanted: Wanted, report: &dyn Fn(Step)) -> Result<(), InstallError> {
        report(Step::Downloading);
        let release = match wanted {
            Wanted::Offered(release) => release,
            Wanted::Tagged(version) => self.published(version)?,
        };
        let package = pick_package(&release, platform::PACKAGE_KIND).ok_or(InstallError::new(
            UpdateFailure::NoFile,
            "the release has no file for this platform",
        ))?;
        let bytes = self.download(&package.asset.download_url)?;
        let signature = package.signature.ok_or_else(wrong_signature)?;
        let signature = self.download(&signature.download_url)?;
        report(Step::Verifying);
        self.verify(&bytes, &signature)?;
        report(Step::Installing);
        if let Err(error) = self.note.write(installing(release.version)) {
            log_line!("update: no way back, the note cannot be written: {error}");
        }
        (self.replace_program)(&bytes, release.version).inspect_err(|_| {
            let _ = self.note.remove();
        })
    }

    fn published(&self, version: Version) -> Result<Release, InstallError> {
        let found = fetch_version(version, self.get).map_err(|error| {
            let failure = match error {
                CheckError::Transport(_) | CheckError::Status(_) => UpdateFailure::Download,
                CheckError::Parse(_) => UpdateFailure::Other,
            };
            InstallError::new(failure, error.to_string())
        })?;
        found.ok_or_else(|| {
            InstallError::new(
                UpdateFailure::NotPublished,
                format!("{version} is not published"),
            )
        })
    }

    fn download(&self, url: &str) -> Result<Vec<u8>, InstallError> {
        fetch_bytes(url, self.get).map_err(|error| {
            InstallError::new(UpdateFailure::Download, format!("download failed: {error}"))
        })
    }

    fn verify(&self, package: &[u8], signature: &[u8]) -> Result<(), InstallError> {
        let text = std::str::from_utf8(signature).map_err(|_| wrong_signature())?;
        verify_with(self.public_key, package, text).map_err(|error| {
            log_line!("update signature rejected: {error}");
            wrong_signature()
        })
    }
}

fn wrong_signature() -> InstallError {
    InstallError::new(UpdateFailure::Signature, SIGNATURE_FAILED)
}

pub fn failure_text(told: UpdateProgress, running: Version) -> String {
    let version = told.version;
    match told.step {
        UpdateStep::Failed(UpdateFailure::DidNotStart) => {
            format!("{version} did not start, {running} is back")
        }
        _ => format!("{version} could not be installed"),
    }
}

#[derive(Default)]
pub struct FirstMinute {
    began: Option<Instant>,
    is_proven: bool,
    is_swept: bool,
}

impl FirstMinute {
    pub fn tick(
        &mut self,
        now: Instant,
        note: &UpdateNote,
        running: Version,
        discard_leftovers: &dyn Fn() -> bool,
    ) {
        let ran = now - *self.began.get_or_insert(now);
        if !self.is_proven && ran >= PROVEN_AFTER {
            self.is_proven = note.prove(running).is_ok();
        }
        if !self.is_swept && ran <= SWEEP_FOR && !note.may_say_installing() {
            self.is_swept = discard_leftovers();
        }
    }
}

pub fn finish_update(
    old_app: u32,
    version: &str,
    note: Option<PathBuf>,
    default_instance: &str,
) -> Result<(), String> {
    let version = Version::parse(version)
        .ok_or_else(|| format!("--finish-update: not a version: {version}"))?;
    let program = std::env::var_os(UPDATED_PROGRAM_VARIABLE)
        .ok_or("--finish-update is only for the app itself")?;
    let only_supervisor = platform::instance::claim_instance(&format!("{default_instance}-update"));
    if matches!(only_supervisor, Ok(None)) {
        return Ok(());
    }
    let mut handover = platform::UpdateHandover::new(
        old_app,
        PathBuf::from(program),
        default_instance.to_string(),
    )?;
    let timings = FinishTimings::default();
    magic_island_update::finish_update(&mut handover, &UpdateNote::in_file(note), version, timings);
    Ok(())
}
