use std::ffi::OsString;
use std::path::{Path, PathBuf};

use magic_island_domain::agent::find_program;
use serde::Deserialize;

const PROGRAM: &str = "agy";
const RELEASE_ID_LEN: usize = 64;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveRelease {
    release_id: String,
}

pub struct EnvValues {
    path: Option<OsString>,
    local_app_data: Option<OsString>,
    home: Option<OsString>,
}

impl EnvValues {
    pub fn read(home_var: &str, env: impl Fn(&str) -> Option<OsString>) -> EnvValues {
        EnvValues {
            path: env("PATH"),
            local_app_data: env("LOCALAPPDATA").filter(|value| !value.is_empty()),
            home: env(home_var).filter(|value| !value.is_empty()),
        }
    }
}

pub fn antigravity_program(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    home_var: &str,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    locate_program(
        &EnvValues::read(home_var, env),
        t3_platform(std::env::consts::OS, std::env::consts::ARCH),
        |path| path.is_file(),
        |path| std::fs::read_to_string(path).ok(),
    )
}

pub fn locate_program(
    values: &EnvValues,
    platform: Option<&str>,
    exists: impl Fn(&Path) -> bool,
    read: impl Fn(&Path) -> Option<String>,
) -> Option<PathBuf> {
    find_program(PROGRAM, values.path.clone(), values.home.clone(), &exists)
        .or_else(|| local_app_data_program(values, &exists))
        .or_else(|| t3_runtime_program(values, platform, &exists, &read))
}

fn local_app_data_program(values: &EnvValues, exists: &impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let candidate = PathBuf::from(values.local_app_data.as_ref()?)
        .join("agy")
        .join("bin")
        .join("agy.exe");
    exists(&candidate).then_some(candidate)
}

fn t3_runtime_program(
    values: &EnvValues,
    platform: Option<&str>,
    exists: &impl Fn(&Path) -> bool,
    read: &impl Fn(&Path) -> Option<String>,
) -> Option<PathBuf> {
    let platform = platform?;
    let runtime_dir = PathBuf::from(values.home.as_ref()?)
        .join(".t3")
        .join("tools")
        .join("antigravity-acp")
        .join(platform);
    let active = read(&runtime_dir.join("active.json"))?;
    let release_id = active_release_id(&active)?;
    let program = runtime_dir
        .join("versions")
        .join(release_id)
        .join(t3_program_name(platform));
    exists(&program).then_some(program)
}

fn active_release_id(active_json: &str) -> Option<String> {
    let active: ActiveRelease = serde_json::from_str(active_json).ok()?;
    is_release_id(&active.release_id).then_some(active.release_id)
}

fn is_release_id(candidate: &str) -> bool {
    candidate.len() == RELEASE_ID_LEN
        && candidate
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn t3_program_name(platform: &str) -> &'static str {
    if platform.starts_with("win32") {
        "agy.exe"
    } else {
        "antigravity"
    }
}

pub fn t3_platform(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("darwin-arm64"),
        ("macos", "x86_64") => Some("darwin-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("linux", "x86_64") => Some("linux-x64"),
        ("windows", "aarch64") => Some("win32-arm64"),
        ("windows", "x86_64") => Some("win32-x64"),
        _ => None,
    }
}
