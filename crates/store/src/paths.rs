use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::Options;
use magic_island_platform::HOME_VAR;

pub(super) const DATA_FOLDER: &str = "magic-island";
pub(super) const SETTINGS_FILE: &str = "settings.toml";
pub(super) const LEDGER_FILE: &str = "days.json";
pub(super) const UPDATE_NOTE_FILE: &str = "update.json";
pub(super) const LOG_FILE: &str = "magic-island.log";

pub fn logs_root(flag: Option<&Path>, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if let Some(config_dir) = non_empty(&env, "CLAUDE_CONFIG_DIR") {
        return Some(config_dir.join("projects"));
    }
    let home = non_empty(&env, HOME_VAR)?;
    Some(home.join(".claude").join("projects"))
}

pub fn opencode_db(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    if let Some(data_home) = non_empty(&env, "XDG_DATA_HOME") {
        return Some(data_home.join("opencode").join("opencode.db"));
    }
    let home = non_empty(&env, HOME_VAR)?;
    Some(
        home.join(".local")
            .join("share")
            .join("opencode")
            .join("opencode.db"),
    )
}

pub fn codex_home(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    agent_home(flag, logs_dir_flag, env, "CODEX_HOME", ".codex")
}

pub fn grok_home(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    agent_home(flag, logs_dir_flag, env, "GROK_HOME", ".grok")
}

pub fn gemini_home(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    Some(non_empty(&env, HOME_VAR)?.join(".gemini"))
}

fn agent_home(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
    home_var: &str,
    folder: &str,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    if let Some(home) = non_empty(&env, home_var) {
        return Some(home);
    }
    let home = non_empty(&env, HOME_VAR)?;
    Some(home.join(folder))
}

pub fn t3_db(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    let home = non_empty(&env, HOME_VAR)?;
    Some(home.join(".t3").join("userdata").join("statev2.sqlite"))
}

pub fn settings_path(
    flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    let base = data_dirs::settings_base(&env)?;
    Some(base.join(DATA_FOLDER).join(SETTINGS_FILE))
}

pub fn log_file(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    data_dirs::log_file(&env)
}

pub fn update_note_file(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let base = data_dirs::ledger_base(&env)?;
    Some(base.join(DATA_FOLDER).join(UPDATE_NOTE_FILE))
}

pub fn settings_file(options: &Options) -> Option<PathBuf> {
    settings_path(options.settings.as_deref(), environment)
}

pub fn ledger_path(
    flag: Option<&Path>,
    settings_flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if let Some(settings) = settings_flag {
        return Some(settings.parent()?.join(LEDGER_FILE));
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    let base = data_dirs::ledger_base(&env)?;
    Some(base.join(DATA_FOLDER).join(LEDGER_FILE))
}

pub fn ledger_file(options: &Options) -> Option<PathBuf> {
    ledger_path(
        options.ledger.as_deref(),
        options.settings.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    )
}

pub fn environment(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

fn non_empty(env: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    let value = env(name)?;
    if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

#[cfg(windows)]
pub(super) mod data_dirs {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{DATA_FOLDER, LOG_FILE, non_empty};

    pub const HAS_LEGACY_FOLDER: bool = true;
    const LOG_FOLDER: &str = "logs";

    pub fn settings_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        non_empty(env, "APPDATA")
    }

    pub fn ledger_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        non_empty(env, "LOCALAPPDATA")
    }

    pub fn log_file(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        let base = non_empty(env, "LOCALAPPDATA")?;
        Some(base.join(DATA_FOLDER).join(LOG_FOLDER).join(LOG_FILE))
    }
}

#[cfg(target_os = "macos")]
pub(super) mod data_dirs {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{DATA_FOLDER, LOG_FILE, non_empty};
    use magic_island_platform::HOME_VAR;

    pub const HAS_LEGACY_FOLDER: bool = false;

    pub fn settings_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        application_support(env)
    }

    pub fn ledger_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        application_support(env)
    }

    pub fn log_file(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        let home = non_empty(env, HOME_VAR)?;
        Some(
            home.join("Library")
                .join("Logs")
                .join(DATA_FOLDER)
                .join(LOG_FILE),
        )
    }

    fn application_support(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        let home = non_empty(env, HOME_VAR)?;
        Some(home.join("Library").join("Application Support"))
    }
}

#[cfg(target_os = "linux")]
pub(super) use xdg as data_dirs;

pub mod xdg {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::{DATA_FOLDER, LOG_FILE, non_empty};
    use magic_island_platform::HOME_VAR;

    pub const HAS_LEGACY_FOLDER: bool = false;

    pub fn settings_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        base(env, "XDG_CONFIG_HOME", &[".config"])
    }

    pub fn ledger_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        base(env, "XDG_DATA_HOME", &[".local", "share"])
    }

    pub fn log_file(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        let base = base(env, "XDG_STATE_HOME", &[".local", "state"])?;
        Some(base.join(DATA_FOLDER).join(LOG_FILE))
    }

    fn base(
        env: &impl Fn(&str) -> Option<OsString>,
        variable: &str,
        under_home: &[&str],
    ) -> Option<PathBuf> {
        absolute(env, variable).or_else(|| {
            let home = absolute(env, HOME_VAR)?;
            Some(home.join(under_home.iter().collect::<PathBuf>()))
        })
    }

    fn absolute(env: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
        non_empty(env, name).filter(|path| path.is_absolute())
    }
}

#[cfg(test)]
mod tests;
