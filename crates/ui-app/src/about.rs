use std::path::{Path, PathBuf};
use std::time::Duration;

use slint::{ComponentHandle, Timer, TimerMode};

use crate::{AboutLink, AppWindow};
use magic_island_ui_kit::platform;

#[cfg(test)]
mod tests;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const COMMIT: Option<&str> = option_env!("MAGIC_ISLAND_COMMIT");
const APP_NAME: &str = "Magic Island";
const COPIED_FEEDBACK: Duration = Duration::from_secs(2);
const REPOSITORY_URL: &str = "https://github.com/snatvb/magic-island";
const ISSUES_URL: &str = "https://github.com/snatvb/magic-island/issues/new";
const RUST_URL: &str = "https://www.rust-lang.org";
const SLINT_URL: &str = "https://slint.dev";

pub trait AboutSink {
    fn open_url(&self, url: &str) -> Result<(), String>;
    fn reveal_file(&self, path: &Path) -> Result<(), String>;
    fn copy_text(&self, text: &str) -> Result<(), String>;
    fn os_version(&self) -> Option<String>;
}

struct PlatformSink;

impl AboutSink for PlatformSink {
    fn open_url(&self, url: &str) -> Result<(), String> {
        platform::open_url(url)
    }

    fn reveal_file(&self, path: &Path) -> Result<(), String> {
        platform::reveal_file(path)
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        platform::copy_text(text)
    }

    fn os_version(&self) -> Option<String> {
        platform::os_version()
    }
}

pub fn version_line(version: &str, commit: Option<&str>) -> String {
    match commit {
        Some(commit) => format!("Version {version} · build {commit}"),
        None => format!("Version {version}"),
    }
}

pub fn version_info(version: &str, commit: Option<&str>, os: Option<&str>, arch: &str) -> String {
    let build = commit
        .map(|commit| format!(" (build {commit})"))
        .unwrap_or_default();
    let system = [os, Some(arch)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    format!("{APP_NAME} {version}{build}, {system}")
}

pub fn arch_label(arch: &str) -> &str {
    match arch {
        "aarch64" => "arm64",
        other => other,
    }
}

fn link_url(link: AboutLink) -> &'static str {
    match link {
        AboutLink::Repository => REPOSITORY_URL,
        AboutLink::Issues => ISSUES_URL,
        AboutLink::Rust => RUST_URL,
        AboutLink::Slint => SLINT_URL,
    }
}

fn report(result: Result<(), String>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => {
            log_line!("about: {error}");
            false
        }
    }
}

fn open_link(link: AboutLink, sink: &dyn AboutSink) -> bool {
    report(sink.open_url(link_url(link)))
}

fn show_log(log_file: Option<&Path>, sink: &dyn AboutSink) {
    if let Some(path) = log_file {
        report(sink.reveal_file(path));
    }
}

fn copy_version(sink: &dyn AboutSink) -> bool {
    let os = sink.os_version();
    let text = version_info(
        VERSION,
        COMMIT,
        os.as_deref(),
        arch_label(std::env::consts::ARCH),
    );
    report(sink.copy_text(&text))
}

pub fn attach(window: &AppWindow, log_file: Option<PathBuf>) {
    window.set_version_line(version_line(VERSION, COMMIT).into());
    window.set_has_log_file(log_file.is_some());
    window.on_open_link(|link| {
        open_link(link, &PlatformSink);
    });
    window.on_show_log(move || show_log(log_file.as_deref(), &PlatformSink));
    let weak = window.as_weak();
    let feedback = Timer::default();
    window.on_copy_version(move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        if copy_version(&PlatformSink) {
            window.set_version_copied(true);
            let weak = weak.clone();
            feedback.start(TimerMode::SingleShot, COPIED_FEEDBACK, move || {
                if let Some(window) = weak.upgrade() {
                    window.set_version_copied(false);
                }
            });
        }
    });
}
