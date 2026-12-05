use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::Options;
use crate::platform::HOME_VAR;

pub(super) const DATA_FOLDER: &str = "magic-island";
pub(super) const SETTINGS_FILE: &str = "settings.toml";
pub(super) const LEDGER_FILE: &str = "days.json";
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

pub(super) fn environment(name: &str) -> Option<OsString> {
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
    use crate::platform::HOME_VAR;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::{env, path};

    #[test]
    fn logs_root_prefers_the_flag() {
        let root = logs_root(
            Some(Path::new("D:\\l")),
            env(&[("CLAUDE_CONFIG_DIR", "D:\\c")]),
        );
        assert_eq!(root, Some(path("D:\\l")));
    }

    #[cfg(windows)]
    #[test]
    fn logs_root_uses_claude_config_dir_then_projects() {
        let root = logs_root(
            None,
            env(&[
                ("CLAUDE_CONFIG_DIR", "D:\\c"),
                ("USERPROFILE", "C:\\Users\\u"),
            ]),
        );
        assert_eq!(root, Some(path("D:\\c\\projects")));
    }

    #[cfg(windows)]
    #[test]
    fn empty_claude_config_dir_counts_as_unset() {
        let root = logs_root(
            None,
            env(&[("CLAUDE_CONFIG_DIR", ""), ("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(root, Some(path("C:\\Users\\u\\.claude\\projects")));
    }

    #[cfg(windows)]
    #[test]
    fn logs_root_falls_back_to_userprofile() {
        let root = logs_root(None, env(&[("USERPROFILE", "C:\\Users\\u")]));
        assert_eq!(root, Some(path("C:\\Users\\u\\.claude\\projects")));
    }

    #[test]
    fn logs_root_without_any_environment_is_none() {
        assert_eq!(logs_root(None, env(&[])), None);
    }

    #[test]
    fn opencode_db_prefers_the_flag() {
        let db = opencode_db(
            Some(Path::new("D:\\fixture.db")),
            Some(Path::new("D:\\l")),
            env(&[("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(db, Some(path("D:\\fixture.db")));
    }

    #[test]
    fn opencode_db_without_the_flag_is_none_when_logs_dir_is_given() {
        let db = opencode_db(
            None,
            Some(Path::new("D:\\l")),
            env(&[("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(db, None);
    }

    #[cfg(windows)]
    #[test]
    fn opencode_db_uses_xdg_data_home() {
        let db = opencode_db(
            None,
            None,
            env(&[
                ("XDG_DATA_HOME", "D:\\xdg"),
                ("USERPROFILE", "C:\\Users\\u"),
            ]),
        );
        assert_eq!(db, Some(path("D:\\xdg\\opencode\\opencode.db")));
    }

    #[cfg(windows)]
    #[test]
    fn empty_xdg_data_home_falls_to_userprofile() {
        let db = opencode_db(
            None,
            None,
            env(&[("XDG_DATA_HOME", ""), ("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(
            db,
            Some(path("C:\\Users\\u\\.local\\share\\opencode\\opencode.db"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn opencode_db_falls_back_to_userprofile() {
        let db = opencode_db(None, None, env(&[("USERPROFILE", "C:\\Users\\u")]));
        assert_eq!(
            db,
            Some(path("C:\\Users\\u\\.local\\share\\opencode\\opencode.db"))
        );
    }

    #[test]
    fn opencode_db_without_any_environment_is_none() {
        assert_eq!(opencode_db(None, None, env(&[])), None);
    }

    #[test]
    fn t3_db_prefers_the_flag() {
        let db = t3_db(
            Some(Path::new("D:\\t3.sqlite")),
            Some(Path::new("D:\\l")),
            env(&[("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(db, Some(path("D:\\t3.sqlite")));
    }

    #[test]
    fn t3_db_without_the_flag_is_none_when_logs_dir_is_given() {
        let db = t3_db(
            None,
            Some(Path::new("D:\\l")),
            env(&[("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(db, None);
    }

    #[cfg(windows)]
    #[test]
    fn t3_db_falls_back_to_userprofile() {
        let db = t3_db(None, None, env(&[("USERPROFILE", "C:\\Users\\u")]));
        assert_eq!(
            db,
            Some(path("C:\\Users\\u\\.t3\\userdata\\statev2.sqlite"))
        );
    }

    #[test]
    fn t3_db_without_any_environment_is_none() {
        assert_eq!(t3_db(None, None, env(&[])), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_log_sits_under_library_logs() {
        assert_eq!(
            log_file(env(&[("HOME", "/h")])),
            Some(path("/h/Library/Logs/magic-island/magic-island.log"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_log_sits_under_localappdata_logs() {
        assert_eq!(
            log_file(env(&[("LOCALAPPDATA", "C:\\Users\\u\\AppData\\Local")])),
            Some(path(
                "C:\\Users\\u\\AppData\\Local\\magic-island\\logs\\magic-island.log"
            ))
        );
    }

    #[test]
    fn settings_path_prefers_the_flag() {
        let settings = settings_path(Some(Path::new("D:\\s.toml")), env(&[("APPDATA", "X")]));
        assert_eq!(settings, Some(path("D:\\s.toml")));
    }

    #[cfg(windows)]
    #[test]
    fn settings_path_uses_appdata() {
        let settings = settings_path(None, env(&[("APPDATA", "C:\\Users\\u\\AppData\\Roaming")]));
        assert_eq!(
            settings,
            Some(path(
                "C:\\Users\\u\\AppData\\Roaming\\magic-island\\settings.toml"
            ))
        );
    }

    #[cfg(windows)]
    #[test]
    fn empty_or_missing_appdata_gives_no_settings_path() {
        assert_eq!(settings_path(None, env(&[("APPDATA", "")])), None);
        assert_eq!(settings_path(None, env(&[])), None);
    }

    #[test]
    fn the_ledger_flag_wins_over_every_other_rule() {
        let found = ledger_path(
            Some(Path::new("D:\\custom\\days.json")),
            Some(Path::new("D:\\cfg\\settings.toml")),
            Some(Path::new("D:\\logs")),
            env(&[("LOCALAPPDATA", "C:\\Users\\x\\AppData\\Local")]),
        );
        assert_eq!(found, Some(path("D:\\custom\\days.json")));
    }

    #[cfg(windows)]
    #[test]
    fn the_ledger_sits_next_to_an_explicit_settings_file() {
        let found = ledger_path(
            None,
            Some(Path::new("D:\\cfg\\settings.toml")),
            None,
            env(&[]),
        );
        assert_eq!(found, Some(path("D:\\cfg\\days.json")));
    }

    #[test]
    fn a_logs_dir_run_keeps_the_ledger_in_memory_only() {
        let found = ledger_path(
            None,
            None,
            Some(Path::new("D:\\logs")),
            env(&[("LOCALAPPDATA", "C:\\Users\\x\\AppData\\Local")]),
        );
        assert_eq!(found, None);
    }

    #[cfg(windows)]
    #[test]
    fn a_default_run_puts_the_ledger_under_localappdata() {
        let found = ledger_path(
            None,
            None,
            None,
            env(&[("LOCALAPPDATA", "C:\\Users\\x\\AppData\\Local")]),
        );
        assert_eq!(
            found,
            Some(path(
                "C:\\Users\\x\\AppData\\Local\\magic-island\\days.json"
            ))
        );
    }

    #[test]
    fn no_localappdata_means_no_ledger_file() {
        assert_eq!(ledger_path(None, None, None, env(&[])), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_data_paths_live_under_home_and_library() {
        let home = [("HOME", "/Users/u")];
        let cases = [
            (
                logs_root(None, env(&home)),
                Some("/Users/u/.claude/projects"),
            ),
            (
                logs_root(
                    None,
                    env(&[("CLAUDE_CONFIG_DIR", "/c"), ("HOME", "/Users/u")]),
                ),
                Some("/c/projects"),
            ),
            (
                logs_root(
                    None,
                    env(&[("CLAUDE_CONFIG_DIR", ""), ("HOME", "/Users/u")]),
                ),
                Some("/Users/u/.claude/projects"),
            ),
            (logs_root(None, env(&[])), None),
            (
                opencode_db(
                    None,
                    None,
                    env(&[("XDG_DATA_HOME", "/xdg"), ("HOME", "/Users/u")]),
                ),
                Some("/xdg/opencode/opencode.db"),
            ),
            (
                opencode_db(None, None, env(&home)),
                Some("/Users/u/.local/share/opencode/opencode.db"),
            ),
            (
                t3_db(None, None, env(&home)),
                Some("/Users/u/.t3/userdata/statev2.sqlite"),
            ),
            (
                settings_path(None, env(&home)),
                Some("/Users/u/Library/Application Support/magic-island/settings.toml"),
            ),
            (settings_path(None, env(&[("HOME", "")])), None),
            (
                ledger_path(None, None, None, env(&home)),
                Some("/Users/u/Library/Application Support/magic-island/days.json"),
            ),
            (
                ledger_path(None, Some(Path::new("/cfg/settings.toml")), None, env(&[])),
                Some("/cfg/days.json"),
            ),
        ];
        for (found, expected) in cases {
            assert_eq!(found, expected.map(path));
        }
    }
}
