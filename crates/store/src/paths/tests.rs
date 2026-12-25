use super::*;
use crate::test_support::{env, path};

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
fn codex_home_prefers_the_flag() {
    let home = codex_home(
        Some(Path::new("D:\\codex")),
        Some(Path::new("D:\\l")),
        env(&[("CODEX_HOME", "D:\\other"), ("USERPROFILE", "C:\\Users\\u")]),
    );
    assert_eq!(home, Some(path("D:\\codex")));
}

#[test]
fn grok_home_prefers_the_flag() {
    let home = grok_home(
        Some(Path::new("D:\\grok")),
        Some(Path::new("D:\\l")),
        env(&[("GROK_HOME", "D:\\other"), ("USERPROFILE", "C:\\Users\\u")]),
    );
    assert_eq!(home, Some(path("D:\\grok")));
}

#[test]
fn grok_home_without_the_flag_is_none_when_logs_dir_is_given() {
    let home = grok_home(
        None,
        Some(Path::new("D:\\l")),
        env(&[("GROK_HOME", "D:\\grok"), ("USERPROFILE", "C:\\Users\\u")]),
    );
    assert_eq!(home, None);
}

#[test]
fn codex_home_without_the_flag_is_none_when_logs_dir_is_given() {
    let home = codex_home(
        None,
        Some(Path::new("D:\\l")),
        env(&[("CODEX_HOME", "D:\\codex"), ("USERPROFILE", "C:\\Users\\u")]),
    );
    assert_eq!(home, None);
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
            codex_home(
                None,
                None,
                env(&[("CODEX_HOME", "/codex"), ("HOME", "/Users/u")]),
            ),
            Some("/codex"),
        ),
        (
            codex_home(None, None, env(&[("CODEX_HOME", ""), ("HOME", "/Users/u")])),
            Some("/Users/u/.codex"),
        ),
        (codex_home(None, None, env(&home)), Some("/Users/u/.codex")),
        (
            grok_home(
                None,
                None,
                env(&[("GROK_HOME", "/grok"), ("HOME", "/Users/u")]),
            ),
            Some("/grok"),
        ),
        (grok_home(None, None, env(&home)), Some("/Users/u/.grok")),
        (
            gemini_home(None, None, env(&home)),
            Some("/Users/u/.gemini"),
        ),
        (gemini_home(None, Some(Path::new("/l")), env(&home)), None),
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

#[test]
fn the_xdg_folders_come_from_their_variables_or_from_home() {
    use std::path::absolute;
    let place = |parts: &[&str]| {
        let root = absolute(std::path::MAIN_SEPARATOR_STR).unwrap();
        root.join(parts.iter().collect::<PathBuf>())
    };
    let (home, set) = (place(&["home", "u"]), place(&["set"]));
    let (home_var, set_var) = (home.to_str().unwrap(), set.to_str().unwrap());
    type Resolver = fn(&dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf>;
    let resolvers: [(&str, Resolver, PathBuf, &[&str]); 3] = [
        (
            "XDG_CONFIG_HOME",
            |env| xdg::settings_base(&env),
            home.join(".config"),
            &[],
        ),
        (
            "XDG_DATA_HOME",
            |env| xdg::ledger_base(&env),
            home.join(".local").join("share"),
            &[],
        ),
        (
            "XDG_STATE_HOME",
            |env| xdg::log_file(&env),
            home.join(".local").join("state"),
            &["magic-island", "magic-island.log"],
        ),
    ];
    for (variable, resolve, under_home, file) in resolvers {
        let inside = |base: &Path| Some(base.join(file.iter().collect::<PathBuf>()));
        let cases = [
            (
                vec![(variable, set_var), (HOME_VAR, home_var)],
                inside(&set),
            ),
            (vec![(variable, set_var)], inside(&set)),
            (vec![(HOME_VAR, home_var)], inside(&under_home)),
            (
                vec![(variable, ""), (HOME_VAR, home_var)],
                inside(&under_home),
            ),
            (
                vec![(variable, "set"), (HOME_VAR, home_var)],
                inside(&under_home),
            ),
            (vec![(HOME_VAR, "")], None),
            (vec![(HOME_VAR, "home")], None),
            (vec![], None),
        ];
        for (variables, expected) in cases {
            let found = resolve(&env(&variables));
            assert_eq!(found, expected, "{variables:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_data_paths_follow_xdg() {
    let home = [("HOME", "/home/u")];
    let settings = "/home/u/.config/magic-island/settings.toml";
    assert_eq!(settings_path(None, env(&home)), Some(path(settings)));
    let ledger = "/home/u/.local/share/magic-island/days.json";
    let found = ledger_path(None, None, None, env(&home));
    assert_eq!(found, Some(path(ledger)));
    let log = "/home/u/.local/state/magic-island/magic-island.log";
    assert_eq!(log_file(env(&home)), Some(path(log)));
}

#[test]
fn the_update_note_lies_in_the_folder_of_the_ledger() {
    let base = if cfg!(target_os = "windows") {
        "LOCALAPPDATA"
    } else {
        "HOME"
    };
    let variables = [(base, "/Data Папка")];
    let ledger = ledger_path(None, None, None, env(&variables)).unwrap();
    let expected = ledger.with_file_name("update.json");
    assert_eq!(update_note_file(env(&variables)), Some(expected));
    assert_eq!(update_note_file(env(&[])), None);
}
