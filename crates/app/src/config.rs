use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use chrono::{Local, Utc};
use magic_island_core::island::week_start;
use magic_island_core::ledger::Ledger;
use magic_island_core::pricing::{ModelPrice, PriceTable};
use magic_island_core::settings::{
    Choice, Position, SHARE_PERIOD, SHARE_RINGS, Settings, SharePeriod, ShareRings, Stored,
    with_choice, with_position, with_price_changes, with_share_rings, with_show_speed,
};
use magic_island_core::store::SessionStore;

use crate::cli::Options;
use crate::data::{Clock, DataSource, LedgerConfig, SpeedWindowSwitches};

pub fn logs_root(flag: Option<&Path>, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if let Some(config_dir) = non_empty(&env, "CLAUDE_CONFIG_DIR") {
        return Some(config_dir.join("projects"));
    }
    let profile = non_empty(&env, "USERPROFILE")?;
    Some(profile.join(".claude").join("projects"))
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
    let profile = non_empty(&env, "USERPROFILE")?;
    Some(
        profile
            .join(".local")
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
    let profile = non_empty(&env, "USERPROFILE")?;
    Some(profile.join(".t3").join("userdata").join("statev2.sqlite"))
}

pub fn settings_path(
    flag: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    let app_data = non_empty(&env, "APPDATA")?;
    Some(app_data.join(DATA_FOLDER).join(SETTINGS_FILE))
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
    let local_app_data = non_empty(&env, "LOCALAPPDATA")?;
    Some(local_app_data.join(DATA_FOLDER).join(LEDGER_FILE))
}

pub fn ledger_file(options: &Options) -> Option<PathBuf> {
    ledger_path(
        options.ledger.as_deref(),
        options.settings.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    )
}

#[derive(Debug)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub warning: Option<String>,
}

pub fn load_settings(path: Option<&Path>) -> LoadedSettings {
    let Some(path) = path else {
        return LoadedSettings {
            settings: Settings::default(),
            warning: None,
        };
    };
    match std::fs::read_to_string(path) {
        Ok(text) => match Settings::from_toml(&text) {
            Ok(settings) => LoadedSettings {
                settings,
                warning: None,
            },
            Err(error) => fallback(path, &error),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => LoadedSettings {
            settings: Settings::default(),
            warning: None,
        },
        Err(error) => fallback(path, &error),
    }
}

pub fn settings_from_options(options: &Options) -> LoadedSettings {
    load_settings(settings_file(options).as_deref())
}

pub fn save_target(path: Option<PathBuf>, loaded: &LoadedSettings) -> Option<PathBuf> {
    match loaded.warning {
        Some(_) => None,
        None => path,
    }
}

fn save_field(
    path: &Path,
    not_saved: &str,
    rewrite: impl Fn(&str) -> Option<String>,
    fresh: impl FnOnce() -> String,
) -> std::io::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => rewrite(&text).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("settings file is not valid TOML; {not_saved}"),
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => fresh(),
        Err(error) => return Err(error),
    };
    write_atomically(path, &text)
}

pub fn save_position(path: &Path, position: &Position) -> std::io::Result<()> {
    save_field(
        path,
        "the position was not saved",
        |text| with_position(text, position),
        || {
            Settings {
                position: position.clone(),
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_share_rings(
    path: &Path,
    rings: ShareRings,
    period: SharePeriod,
) -> std::io::Result<()> {
    save_field(
        path,
        SHARE_RINGS.not_saved,
        |text| with_share_rings(text, rings, period),
        || {
            let mut settings = Settings::default();
            *(SHARE_RINGS.field)(&mut settings) = rings;
            *(SHARE_PERIOD.field)(&mut settings) = period;
            settings.to_toml()
        },
    )
}

pub fn save_choice<C: Choice>(path: &Path, stored: &Stored<C>, value: C) -> std::io::Result<()> {
    save_field(
        path,
        stored.not_saved,
        |text| with_choice(text, stored, value),
        || {
            let mut settings = Settings::default();
            *(stored.field)(&mut settings) = value;
            settings.to_toml()
        },
    )
}

pub fn save_show_speed(path: &Path, show_speed: bool) -> std::io::Result<()> {
    save_field(
        path,
        "the speed choice was not saved",
        |text| with_show_speed(text, show_speed),
        || {
            Settings {
                show_speed,
                ..Settings::default()
            }
            .to_toml()
        },
    )
}

pub fn save_prices(
    path: &Path,
    changes: &BTreeMap<String, Option<ModelPrice>>,
) -> std::io::Result<BTreeMap<String, ModelPrice>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => with_price_changes(&text, changes).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "settings file is not valid TOML; the prices were not saved",
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings {
            prices: added_prices(changes),
            ..Settings::default()
        }
        .to_toml(),
        Err(error) => return Err(error),
    };
    write_atomically(path, &text)?;
    Settings::from_toml(&text)
        .map(|settings| settings.prices)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))
}

fn added_prices(changes: &BTreeMap<String, Option<ModelPrice>>) -> BTreeMap<String, ModelPrice> {
    changes
        .iter()
        .filter_map(|(model, change)| change.clone().map(|price| (model.clone(), price)))
        .collect()
}

pub(crate) fn write_atomically(path: &Path, text: &str) -> std::io::Result<()> {
    let temporary = temporary_sibling(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if let Err(error) = std::fs::write(&temporary, text) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

fn temporary_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("settings.toml"));
    name.push(".tmp");
    path.with_file_name(name)
}

pub fn clock_from_options(options: &Options) -> Clock {
    match options.now {
        Some(at) => Box::new(move || at),
        None => Box::new(Utc::now),
    }
}

pub fn source_from_options(
    options: &Options,
    settings: &Settings,
) -> Result<DataSource<Local>, String> {
    let root = logs_root(options.logs_dir.as_deref(), environment)
        .ok_or("cannot find the Claude logs folder; pass --logs-dir")?;
    let mut prices = PriceTable::embedded();
    prices.set_overrides(settings.prices.clone());
    let store = SessionStore::new(root, settings.session_filters.clone());
    let clock = clock_from_options(options);
    let memory_since = week_start(
        clock() - chrono::TimeDelta::seconds(magic_island_core::island::LEDGER_GRACE_SECONDS),
        &Local,
    );
    let mut source = DataSource::new(store, prices.clone(), clock, Local)
        .with_speed_switches(SpeedWindowSwitches::from_settings(settings));
    let (ledger, provisional) = match ledger_file(options) {
        Some(path) => (
            LedgerConfig {
                path: Some(path.clone()),
                ledger: load_ledger(&path, &prices, &settings.session_filters),
                memory_since,
            },
            load_provisional_ledger(&path, &prices, &settings.session_filters),
        ),
        None => (
            LedgerConfig {
                path: None,
                ledger: Ledger::new(prices.tiers(), settings.session_filters.clone()),
                memory_since,
            },
            None,
        ),
    };
    source = source.with_ledger(ledger);
    if let Some(provisional) = provisional {
        source = source.with_provisional_ledger(provisional);
    }
    if let Some(db) = t3_db(
        options.t3_db.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    ) {
        source = source.with_t3(db);
    }
    match opencode_db(
        options.opencode_db.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    ) {
        Some(db) => Ok(source.with_opencode(db)),
        None => Ok(source),
    }
}

pub(crate) fn load_ledger(path: &Path, prices: &PriceTable, filters: &[String]) -> Ledger {
    stored_ledger(path)
        .filter(|ledger| ledger.fits(&prices.tiers(), filters))
        .unwrap_or_else(|| Ledger::new(prices.tiers(), filters.to_vec()))
}

pub(crate) fn load_provisional_ledger(
    path: &Path,
    prices: &PriceTable,
    filters: &[String],
) -> Option<Ledger> {
    stored_ledger(path)
        .filter(|ledger| !ledger.is_empty() && !ledger.fits(&prices.tiers(), filters))
}

fn stored_ledger(path: &Path) -> Option<Ledger> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| Ledger::from_json(&text).ok())
}

fn environment(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

const DATA_FOLDER: &str = "magic-island";
const OLD_DATA_FOLDER: &str = "agent-island";
const SETTINGS_FILE: &str = "settings.toml";
const LEDGER_FILE: &str = "days.json";

pub fn carry_over_old_data(options: &Options) {
    for (base, file) in data_bases_to_carry_over(options, environment) {
        if let Err(error) = carry_over(&base.join(OLD_DATA_FOLDER), &base.join(DATA_FOLDER), file) {
            eprintln!("carry over {file}: {error}");
        }
    }
}

fn data_bases_to_carry_over(
    options: &Options,
    env: impl Fn(&str) -> Option<OsString>,
) -> Vec<(PathBuf, &'static str)> {
    let mut bases = Vec::new();
    if options.settings.is_some() {
        return bases;
    }
    if let Some(app_data) = non_empty(&env, "APPDATA") {
        bases.push((app_data, SETTINGS_FILE));
    }
    let default_ledger = options.ledger.is_none() && options.logs_dir.is_none();
    if default_ledger && let Some(local_app_data) = non_empty(&env, "LOCALAPPDATA") {
        bases.push((local_app_data, LEDGER_FILE));
    }
    bases
}

fn carry_over(old_dir: &Path, new_dir: &Path, file: &str) -> io::Result<bool> {
    let source = old_dir.join(file);
    if !source.is_file() {
        return Ok(false);
    }
    fs::create_dir_all(new_dir)?;
    let mut target = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(new_dir.join(file))
    {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Ok(false);
        }
        Err(error) => {
            return Err(error);
        }
    };
    io::copy(&mut fs::File::open(&source)?, &mut target)?;
    Ok(true)
}

pub fn instance_name(settings_file: Option<&Path>) -> String {
    let text = match settings_file {
        Some(path) => std::path::absolute(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .to_lowercase(),
        None => "default".to_string(),
    };
    format!("Local\\magic-island-{:016x}", fnv1a(text.as_bytes()))
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn non_empty(env: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    let value = env(name)?;
    if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

fn fallback(path: &Path, error: &dyn std::error::Error) -> LoadedSettings {
    LoadedSettings {
        settings: Settings::default(),
        warning: Some(format!(
            "settings {}: {error}; using defaults",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;

    use magic_island_core::settings::{
        ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING, LimitRingMode,
        OUTER_RING, OuterRing, ROW_SPEED_WINDOW, SpeedWindow,
    };

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path = std::env::temp_dir()
                .join(format!("magic-island-config-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir { path }
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.path.join(name);
            fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), OsString::from(value)))
            .collect();
        move |name| map.get(name).cloned()
    }

    fn path(text: &str) -> PathBuf {
        PathBuf::from(text)
    }

    #[test]
    fn logs_root_prefers_the_flag() {
        let root = logs_root(
            Some(Path::new("D:\\l")),
            env(&[("CLAUDE_CONFIG_DIR", "D:\\c")]),
        );
        assert_eq!(root, Some(path("D:\\l")));
    }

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

    #[test]
    fn empty_claude_config_dir_counts_as_unset() {
        let root = logs_root(
            None,
            env(&[("CLAUDE_CONFIG_DIR", ""), ("USERPROFILE", "C:\\Users\\u")]),
        );
        assert_eq!(root, Some(path("C:\\Users\\u\\.claude\\projects")));
    }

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

    #[test]
    fn settings_path_prefers_the_flag() {
        let settings = settings_path(Some(Path::new("D:\\s.toml")), env(&[("APPDATA", "X")]));
        assert_eq!(settings, Some(path("D:\\s.toml")));
    }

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

    #[test]
    fn empty_or_missing_appdata_gives_no_settings_path() {
        assert_eq!(settings_path(None, env(&[("APPDATA", "")])), None);
        assert_eq!(settings_path(None, env(&[])), None);
    }

    #[test]
    fn no_path_gives_default_settings_without_a_warning() {
        let loaded = load_settings(None);
        assert_eq!(loaded.settings, Settings::default());
        assert_eq!(loaded.warning, None);
    }

    #[test]
    fn a_missing_file_gives_default_settings_and_is_not_created() {
        let dir = TempDir::new("missing-settings");
        let path = dir.path.join("missing.toml");
        let loaded = load_settings(Some(&path));
        assert_eq!(loaded.settings, Settings::default());
        assert_eq!(loaded.warning, None);
        assert!(!path.exists());
    }

    #[test]
    fn a_parsing_file_keeps_its_values() {
        let dir = TempDir::new("good-settings");
        let path = dir.write("settings.toml", "session_filters = []");
        let loaded = load_settings(Some(&path));
        assert_eq!(loaded.settings.session_filters, Vec::<String>::new());
        assert_eq!(loaded.warning, None);
    }

    #[test]
    fn an_unparsable_file_warns_and_uses_defaults() {
        let dir = TempDir::new("bad-settings");
        let path = dir.write("settings.toml", "position = 5");
        let loaded = load_settings(Some(&path));
        assert_eq!(loaded.settings, Settings::default());
        let warning = loaded.warning.expect("a warning was produced");
        assert!(warning.starts_with("settings "), "{warning}");
        assert!(warning.contains(&path.display().to_string()), "{warning}");
        assert!(warning.contains("using defaults"), "{warning}");
    }

    #[test]
    fn settings_from_options_warns_on_a_broken_file_and_uses_defaults() {
        let dir = TempDir::new("options-broken");
        let path = dir.write("settings.toml", "position = 5");
        let options = Options {
            settings: Some(path.clone()),
            ..Options::default()
        };
        let loaded = settings_from_options(&options);
        assert_eq!(loaded.settings, Settings::default());
        let warning = loaded.warning.expect("a warning was produced");
        assert!(warning.starts_with("settings "), "{warning}");
        assert!(warning.contains(&path.display().to_string()), "{warning}");
        assert!(warning.contains("using defaults"), "{warning}");
    }

    #[test]
    fn settings_from_options_reads_the_position_of_a_valid_file() {
        let dir = TempDir::new("options-good");
        let path = dir.write(
            "settings.toml",
            "[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[position.placement]\nmode = \"free\"\nx = 40\ny = 20\n",
        );
        let options = Options {
            settings: Some(path),
            ..Options::default()
        };
        let loaded = settings_from_options(&options);
        assert_eq!(loaded.warning, None);
        assert_eq!(
            loaded.settings.position,
            magic_island_core::settings::Position {
                monitor: Some("\\\\.\\DISPLAY2".to_string()),
                placement: magic_island_core::settings::Placement::Free { x: 40, y: 20 },
            }
        );
    }

    #[test]
    fn settings_file_prefers_the_flag() {
        let options = Options {
            settings: Some(path("D:\\s.toml")),
            ..Options::default()
        };
        assert_eq!(settings_file(&options), Some(path("D:\\s.toml")));
    }

    fn loaded_with(warning: Option<&str>) -> LoadedSettings {
        LoadedSettings {
            settings: Settings::default(),
            warning: warning.map(str::to_string),
        }
    }

    #[test]
    fn save_target_keeps_the_path_without_a_warning() {
        let target = save_target(Some(path("D:\\s.toml")), &loaded_with(None));
        assert_eq!(target, Some(path("D:\\s.toml")));
    }

    #[test]
    fn save_target_refuses_to_overwrite_an_unreadable_file() {
        let warning = "settings D:\\s.toml: broken; using defaults";
        let target = save_target(Some(path("D:\\s.toml")), &loaded_with(Some(warning)));
        assert_eq!(target, None);
    }

    #[test]
    fn save_target_without_a_path_is_none() {
        assert_eq!(save_target(None, &loaded_with(None)), None);
    }

    fn moved_position() -> Position {
        Position {
            monitor: Some("\\\\.\\DISPLAY2".to_string()),
            placement: magic_island_core::settings::Placement::Free { x: 40, y: 20 },
        }
    }

    fn settings_at(position: Position) -> Settings {
        Settings {
            position,
            ..Settings::default()
        }
    }

    fn read_back(path: &Path) -> Settings {
        let text = fs::read_to_string(path).unwrap();
        Settings::from_toml(&text).unwrap()
    }

    fn tmp_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect()
    }

    #[test]
    fn save_position_creates_a_file_with_defaults_when_it_is_missing() {
        let dir = TempDir::new("save-new");
        let file = dir.path.join("settings.toml");
        save_position(&file, &moved_position()).unwrap();
        assert_eq!(read_back(&file), settings_at(moved_position()));
    }

    #[test]
    fn save_position_keeps_a_price_the_user_added_by_hand() {
        let dir = TempDir::new("save-price");
        let file = dir.write(
            "settings.toml",
            "[prices.\"my-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
        );
        save_position(&file, &moved_position()).unwrap();
        let settings = read_back(&file);
        assert_eq!(settings.position, moved_position());
        assert_eq!(
            settings.prices["my-model"],
            magic_island_core::pricing::ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: 0.1,
                cache_write_5m: 0.0,
                cache_write_1h: 0.0,
                long_context: None,
            }
        );
    }

    #[test]
    fn save_position_keeps_an_unknown_key() {
        let dir = TempDir::new("save-unknown");
        let file = dir.write("settings.toml", "start_hidden = true\n");
        save_position(&file, &moved_position()).unwrap();
        assert_eq!(read_back(&file), settings_at(moved_position()));
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("start_hidden = true"), "{text}");
    }

    #[test]
    fn save_position_refuses_a_half_typed_file_without_touching_it() {
        let dir = TempDir::new("save-half-typed");
        let half_typed = "session_filters = []\n[prices.other\n".to_string();
        let file = dir.write("settings.toml", &half_typed);
        let error = save_position(&file, &moved_position()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("the position was not saved"),
            "{error}"
        );
        assert_eq!(fs::read(&file).unwrap(), half_typed.as_bytes());
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{:?}",
            tmp_files(&dir.path)
        );
    }

    #[test]
    fn save_position_creates_a_missing_parent_directory() {
        let dir = TempDir::new("save-missing-dir");
        let file = dir.path.join("nested").join("deeper").join("settings.toml");
        save_position(&file, &moved_position()).unwrap();
        assert_eq!(read_back(&file), settings_at(moved_position()));
    }

    #[test]
    fn save_position_leaves_no_temporary_file_behind() {
        let dir = TempDir::new("save-temp");
        let file = dir.path.join("settings.toml");
        save_position(&file, &Position::default()).unwrap();
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{:?}",
            tmp_files(&dir.path)
        );
    }

    #[cfg(windows)]
    #[test]
    fn save_position_removes_the_temporary_file_when_the_rename_fails() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("save-rename-fail");
        let file = dir.write("settings.toml", "session_filters = []\n");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&file)
            .unwrap();
        let error = save_position(&file, &moved_position()).expect_err("the rename must fail");
        drop(held);
        assert!(!error.to_string().is_empty(), "the error must say why");
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{:?}",
            tmp_files(&dir.path)
        );
    }

    #[test]
    fn save_share_rings_creates_a_file_with_the_choice_when_it_is_missing() {
        let dir = TempDir::new("save-rings-new");
        let file = dir.path.join("settings.toml");
        save_share_rings(&file, ShareRings::Tokens, SharePeriod::Month).unwrap();
        let settings = read_back(&file);
        assert_eq!(settings.share_rings, ShareRings::Tokens);
        assert_eq!(settings.share_period, SharePeriod::Month);
    }

    #[test]
    fn save_share_rings_keeps_prices_position_and_unknown_keys() {
        let dir = TempDir::new("save-rings-keep");
        let file = dir.write(
            "settings.toml",
            "start_hidden = true\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.\"my-model\"]\ninput = 1.0\n",
        );
        save_share_rings(&file, ShareRings::Off, SharePeriod::Week).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("start_hidden = true"), "{text}");
        assert!(text.contains("share_rings = \"off\""), "{text}");
        assert!(text.contains("share_period = \"week\""), "{text}");
        let settings = read_back(&file);
        assert_eq!(settings.share_rings, ShareRings::Off);
        assert_eq!(settings.share_period, SharePeriod::Week);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY1".to_string())
        );
        assert_eq!(settings.prices["my-model"].input, 1.0);
    }

    #[test]
    fn save_share_rings_writes_the_thirty_day_choice() {
        let dir = TempDir::new("save-rings-month");
        let file = dir.write("settings.toml", "session_filters = []\n");
        save_share_rings(&file, ShareRings::Money, SharePeriod::Month).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("share_period = \"month\""), "{text}");
        assert!(text.contains("share_rings = \"money\""), "{text}");
        let settings = read_back(&file);
        assert_eq!(settings.share_rings, ShareRings::Money);
        assert_eq!(settings.share_period, SharePeriod::Month);
    }

    #[test]
    fn save_share_rings_replaces_a_period_word_the_old_version_stored_under_the_ring_key() {
        let dir = TempDir::new("save-rings-migrate");
        let file = dir.write(
            "settings.toml",
            "share_rings = \"month\"\n[prices.\"m\"]\ninput = 1.0\n",
        );
        let loaded = read_back(&file);
        assert_eq!(loaded.share_rings, ShareRings::Money);
        assert_eq!(loaded.share_period, SharePeriod::Month);
        save_share_rings(&file, loaded.share_rings, loaded.share_period).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("share_rings = \"money\""), "{text}");
        assert!(text.contains("share_period = \"month\""), "{text}");
        assert!(!text.contains("share_rings = \"month\""), "{text}");
        assert_eq!(read_back(&file).prices["m"].input, 1.0);
    }

    #[test]
    fn save_island_speed_mode_creates_a_file_with_the_choice_when_it_is_missing() {
        let dir = TempDir::new("save-speed-mode-new");
        let file = dir.path.join("settings.toml");
        save_choice(&file, &ISLAND_SPEED_MODE, IslandSpeedMode::Combined).unwrap();
        assert_eq!(
            read_back(&file).island_speed_mode,
            IslandSpeedMode::Combined
        );
    }

    #[test]
    fn save_island_speed_mode_keeps_prices_position_and_unknown_keys() {
        let dir = TempDir::new("save-speed-mode-keep");
        let file = dir.write(
            "settings.toml",
            "start_hidden = true\nshow_speed = true\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.\"my-model\"]\ninput = 1.0\n",
        );
        save_choice(&file, &ISLAND_SPEED_MODE, IslandSpeedMode::Combined).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("start_hidden = true"), "{text}");
        assert!(text.contains("island_speed_mode = \"combined\""), "{text}");
        assert_eq!(text.matches("island_speed_mode").count(), 1, "{text}");
        let settings = read_back(&file);
        assert_eq!(settings.island_speed_mode, IslandSpeedMode::Combined);
        assert!(settings.show_speed);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY1".to_string())
        );
        assert_eq!(settings.prices["my-model"].input, 1.0);
    }

    #[test]
    fn save_share_rings_refuses_a_half_typed_file_without_touching_it() {
        let dir = TempDir::new("save-rings-half-typed");
        let half_typed = "session_filters = []\n[prices.other\n".to_string();
        let file = dir.write("settings.toml", &half_typed);
        let error = save_share_rings(&file, ShareRings::Money, SharePeriod::Week).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("the share rings were not saved"),
            "{error}"
        );
        assert_eq!(fs::read(&file).unwrap(), half_typed.as_bytes());
    }

    #[test]
    fn save_limit_ring_creates_a_file_with_the_choice_when_it_is_missing() {
        let dir = TempDir::new("save-ring-new");
        let file = dir.path.join("settings.toml");
        save_choice(&file, &LIMIT_RING, LimitRingMode::Week).unwrap();
        assert_eq!(read_back(&file).limit_ring, LimitRingMode::Week);
    }

    #[test]
    fn save_limit_ring_keeps_prices_position_and_writes_only_its_own_key() {
        let dir = TempDir::new("save-ring-keep");
        let file = dir.write(
            "settings.toml",
            "start_hidden = true\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.my-model]\ninput = 1.0\n",
        );
        let before = fs::read_to_string(&file).unwrap();
        save_choice(&file, &LIMIT_RING, LimitRingMode::Fuller).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("limit_ring = \"fuller\""), "{text}");
        assert!(!text.contains("outer_ring"), "{text}");
        assert!(
            text.contains("[prices.my-model]\ninput = 1.0"),
            "the prices section changed: {text}"
        );
        assert!(
            before.contains("[prices.my-model]\ninput = 1.0"),
            "the fixture itself no longer matches the saved bytes: {before}"
        );
        let settings = read_back(&file);
        assert_eq!(settings.limit_ring, LimitRingMode::Fuller);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY1".to_string())
        );
        assert_eq!(settings.prices["my-model"].input, 1.0);
    }

    #[test]
    fn save_outer_ring_writes_the_week_choice_and_leaves_the_limit_ring_key_absent() {
        let dir = TempDir::new("save-outer-week");
        let file = dir.write("settings.toml", "session_filters = []\n");
        save_choice(&file, &OUTER_RING, OuterRing::Week).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("outer_ring = \"week\""), "{text}");
        assert!(!text.contains("limit_ring"), "{text}");
        assert_eq!(read_back(&file).outer_ring, OuterRing::Week);
    }

    #[test]
    fn save_island_speed_window_keeps_the_prices_and_the_position_and_writes_one_key() {
        let dir = TempDir::new("save-island-window");
        let file = dir.write(
            "settings.toml",
            "session_filters = []\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"my-model\"]\ninput = 1.0\n",
        );
        save_choice(&file, &ISLAND_SPEED_WINDOW, SpeedWindow::S15).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("island_speed_window = \"15s\""), "{text}");
        assert!(
            !text.contains("row_speed_window"),
            "one control wrote the other key: {text}"
        );
        let settings = read_back(&file);
        assert_eq!(settings.island_speed_window, SpeedWindow::S15);
        assert_eq!(settings.row_speed_window, SpeedWindow::M5);
        assert_eq!(settings.prices["my-model"].input, 1.0);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY2".to_string()),
            "{text}"
        );
    }

    #[test]
    fn save_island_speed_window_replaces_the_old_pill_key_and_keeps_everything_else() {
        let dir = TempDir::new("save-island-window-migrate");
        let file = dir.write(
            "settings.toml",
            "session_filters = [\"-x-\"]\nstart_hidden = true\npill_speed_window = \"30s\"\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"my-model\"]\ninput = 1.0\n",
        );
        save_choice(&file, &ISLAND_SPEED_WINDOW, SpeedWindow::S15).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("island_speed_window = \"15s\""), "{text}");
        assert!(!text.contains("pill_speed_window"), "{text}");
        assert_eq!(text.matches("island_speed_window").count(), 1, "{text}");
        assert!(text.contains("start_hidden = true"), "{text}");
        let settings = read_back(&file);
        assert_eq!(settings.island_speed_window, SpeedWindow::S15);
        assert_eq!(settings.session_filters, vec!["-x-".to_string()]);
        assert_eq!(settings.prices["my-model"].input, 1.0);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY2".to_string()),
            "{text}"
        );
    }

    #[test]
    fn save_row_speed_window_creates_a_file_with_the_choice_and_the_default_island() {
        let dir = TempDir::new("save-row-window");
        let file = dir.path.join("settings.toml");
        save_choice(&file, &ROW_SPEED_WINDOW, SpeedWindow::M2).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("row_speed_window = \"2m\""), "{text}");
        assert!(text.contains("island_speed_window = \"60s\""), "{text}");
        assert_eq!(read_back(&file).row_speed_window, SpeedWindow::M2);
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{:?}",
            tmp_files(&dir.path)
        );
    }

    #[test]
    fn save_limit_ring_refuses_a_half_typed_file_without_touching_it() {
        let dir = TempDir::new("save-ring-half-typed");
        let half_typed = "session_filters = []\n[prices.other\n".to_string();
        let file = dir.write("settings.toml", &half_typed);
        let error = save_choice(&file, &LIMIT_RING, LimitRingMode::Both).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("the limit ring was not saved"),
            "{error}"
        );
        assert_eq!(fs::read(&file).unwrap(), half_typed.as_bytes());
    }

    #[test]
    fn save_show_speed_creates_a_file_with_the_choice_when_it_is_missing() {
        let dir = TempDir::new("save-speed-new");
        let file = dir.path.join("settings.toml");
        save_show_speed(&file, true).unwrap();
        assert!(read_back(&file).show_speed);
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{:?}",
            tmp_files(&dir.path)
        );
    }

    #[test]
    fn save_show_speed_keeps_prices_position_and_writes_only_its_own_key() {
        let dir = TempDir::new("save-speed-keep");
        let file = dir.write(
            "settings.toml",
            "start_hidden = true\nshare_rings = \"tokens\"\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.my-model]\ninput = 1.0\n",
        );
        let before = fs::read_to_string(&file).unwrap();
        save_show_speed(&file, true).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("show_speed = true"), "{text}");
        assert_eq!(text.matches("show_speed").count(), 1, "{text}");
        assert!(
            text.contains("[prices.my-model]\ninput = 1.0"),
            "the prices section changed: {text}"
        );
        assert!(
            before.contains("[prices.my-model]\ninput = 1.0"),
            "the fixture itself no longer matches the saved bytes: {before}"
        );
        assert!(text.contains("start_hidden = true"), "{text}");
        let settings = read_back(&file);
        assert!(settings.show_speed);
        assert_eq!(settings.share_rings, ShareRings::Tokens);
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY1".to_string())
        );
        assert_eq!(settings.prices["my-model"].input, 1.0);
    }

    #[test]
    fn save_show_speed_replaces_the_saved_choice_without_duplicating_it() {
        let dir = TempDir::new("save-speed-replace");
        let file = dir.write(
            "settings.toml",
            "show_speed = true\nshare_period = \"month\"\n",
        );
        save_show_speed(&file, false).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("show_speed = false"), "{text}");
        assert_eq!(text.matches("show_speed").count(), 1, "{text}");
        let settings = read_back(&file);
        assert!(!settings.show_speed);
        assert_eq!(settings.share_period, SharePeriod::Month);
    }

    #[test]
    fn save_show_speed_refuses_a_half_typed_file_without_touching_it() {
        let dir = TempDir::new("save-speed-half-typed");
        let half_typed = "session_filters = []\n[prices.other\n".to_string();
        let file = dir.write("settings.toml", &half_typed);
        let error = save_show_speed(&file, true).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("the speed choice was not saved"),
            "{error}"
        );
        assert_eq!(fs::read(&file).unwrap(), half_typed.as_bytes());
    }

    fn qwen_price() -> magic_island_core::pricing::ModelPrice {
        magic_island_core::pricing::ModelPrice {
            input: 0.5,
            output: 2.0,
            cache_read: 0.05,
            cache_write_5m: 0.0,
            cache_write_1h: 0.0,
            long_context: None,
        }
    }

    fn qwen_changes() -> BTreeMap<String, Option<magic_island_core::pricing::ModelPrice>> {
        BTreeMap::from([("qwen3.8-flash-next".to_string(), Some(qwen_price()))])
    }

    fn qwen_prices() -> BTreeMap<String, magic_island_core::pricing::ModelPrice> {
        BTreeMap::from([("qwen3.8-flash-next".to_string(), qwen_price())])
    }

    #[test]
    fn save_prices_creates_a_file_with_defaults_when_it_is_missing() {
        let dir = TempDir::new("save-prices-new");
        let file = dir.path.join("settings.toml");
        let written = save_prices(&file, &qwen_changes()).unwrap();
        assert_eq!(written, qwen_prices());
        assert_eq!(read_back(&file).prices, qwen_prices());
        assert_eq!(read_back(&file).position, Position::default());
    }

    #[test]
    fn save_prices_on_a_missing_file_ignores_models_it_only_removes() {
        let dir = TempDir::new("save-prices-new-partial");
        let file = dir.path.join("settings.toml");
        let changes = BTreeMap::from([
            ("gone".to_string(), None),
            ("qwen3.8-flash-next".to_string(), Some(qwen_price())),
        ]);
        let written = save_prices(&file, &changes).unwrap();
        assert_eq!(written, qwen_prices());
        assert_eq!(read_back(&file).prices, qwen_prices());
    }

    #[test]
    fn save_prices_keeps_the_saved_position() {
        let dir = TempDir::new("save-prices-position");
        let file = dir.write(
            "settings.toml",
            "[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[position.placement]\nmode = \"free\"\nx = 40\ny = 20\n",
        );
        save_prices(&file, &qwen_changes()).unwrap();
        let settings = read_back(&file);
        assert_eq!(settings.position, moved_position());
        assert_eq!(settings.prices, qwen_prices());
    }

    #[test]
    fn save_prices_keeps_a_price_it_was_not_asked_about() {
        let dir = TempDir::new("save-prices-hand-added");
        let file = dir.write(
            "settings.toml",
            "[prices.\"gemini-cheap\"]\ninput = 0.075\noutput = 0.3\ncache_read = 0.01875\n",
        );
        save_prices(&file, &qwen_changes()).unwrap();
        let settings = read_back(&file);
        assert_eq!(settings.prices["qwen3.8-flash-next"], qwen_price());
        assert_eq!(settings.prices["gemini-cheap"].cache_read, 0.01875);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("input = 0.075"), "{text}");
        assert!(text.contains("cache_read = 0.01875"), "{text}");
    }

    #[test]
    fn save_prices_keeps_an_unknown_field_inside_a_price_table() {
        let dir = TempDir::new("save-prices-unknown-field");
        let file = dir.write(
            "settings.toml",
            "[prices.\"qwen3.8-flash-next\"]\ninput = 9.0\nbatch_discount = 0.5\n",
        );
        save_prices(&file, &qwen_changes()).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("batch_discount = 0.5"), "{text}");
        assert_eq!(read_back(&file).prices["qwen3.8-flash-next"], qwen_price());
    }

    #[test]
    fn save_prices_removes_only_the_named_model() {
        let dir = TempDir::new("save-prices-remove");
        let file = dir.write(
            "settings.toml",
            "[prices.\"gone\"]\ninput = 1.0\n[prices.\"kept\"]\ninput = 2.0\n",
        );
        let changes = BTreeMap::from([("gone".to_string(), None)]);
        let written = save_prices(&file, &changes).unwrap();
        assert_eq!(written.keys().collect::<Vec<_>>(), vec!["kept"]);
        assert_eq!(
            read_back(&file).prices.keys().collect::<Vec<_>>(),
            vec!["kept"]
        );
    }

    #[test]
    fn save_prices_keeps_keys_this_version_does_not_know() {
        let dir = TempDir::new("save-prices-unknown-keys");
        let file = dir.write(
            "settings.toml",
            "start_hidden = true\nsession_filters = [\"-x-\"]\n",
        );
        save_prices(&file, &qwen_changes()).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("start_hidden = true"), "{text}");
        let settings = read_back(&file);
        assert_eq!(settings.session_filters, vec!["-x-".to_string()]);
        assert_eq!(settings.prices, qwen_prices());
    }

    #[test]
    fn save_prices_refuses_a_half_typed_file_without_touching_it() {
        let dir = TempDir::new("save-prices-half-typed");
        let half_typed = "session_filters = []\n[prices.other\n".to_string();
        let file = dir.write("settings.toml", &half_typed);
        let error = save_prices(&file, &qwen_changes()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert!(
            error.to_string().contains("the prices were not saved"),
            "{error}"
        );
        assert_eq!(fs::read(&file).unwrap(), half_typed.as_bytes());
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{:?}",
            tmp_files(&dir.path)
        );
    }

    #[test]
    fn write_atomically_writes_the_given_text_verbatim() {
        let dir = TempDir::new("write-atomically");
        let file = dir.path.join("settings.toml");
        write_atomically(&file, "start_hidden = true\n").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "start_hidden = true\n");
    }

    #[test]
    fn a_fixed_now_makes_the_clock_repeat_that_instant() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-11-25T06:20:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let options = Options {
            now: Some(at),
            ..Options::default()
        };
        let clock = clock_from_options(&options);
        assert_eq!(clock(), at);
        assert_eq!(clock(), at);
    }

    #[test]
    fn a_live_clock_never_goes_backwards_and_tracks_the_world() {
        let clock = clock_from_options(&Options::default());
        let first = clock();
        let second = clock();
        assert!(second >= first, "{second:?} before {first:?}");
        let now = Utc::now();
        assert!(
            (now - first).num_seconds().abs() < 5,
            "{first:?} vs {now:?}"
        );
        assert!(
            (now - second).num_seconds().abs() < 5,
            "{second:?} vs {now:?}"
        );
    }

    #[test]
    fn fnv1a_matches_the_reference_values() {
        assert_eq!(fnv1a(b""), 0xcbf29ce484222325);
        assert_eq!(fnv1a(b"a"), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn instance_name_of_no_file_hashes_default() {
        assert_eq!(
            instance_name(None),
            format!("Local\\magic-island-{:016x}", fnv1a(b"default"))
        );
    }

    #[test]
    fn instance_name_ignores_the_case_of_the_path() {
        assert_eq!(
            instance_name(Some(Path::new("D:\\S.Toml"))),
            instance_name(Some(Path::new("d:\\s.toml")))
        );
    }

    #[test]
    fn instance_name_is_the_same_for_every_spelling_of_one_file() {
        let plain = instance_name(Some(Path::new(r"D:\a\settings.toml")));
        assert_eq!(instance_name(Some(Path::new("D:/a/settings.toml"))), plain);
        assert_eq!(
            instance_name(Some(Path::new(r"D:\a\b\..\settings.toml"))),
            plain
        );
    }

    #[test]
    fn instance_name_of_a_relative_path_depends_on_the_current_folder() {
        let relative = instance_name(Some(Path::new("settings.toml")));
        let here = std::env::current_dir().unwrap().join("settings.toml");
        assert_eq!(relative, instance_name(Some(&here)));
    }

    #[test]
    fn instance_name_separates_different_paths() {
        assert_ne!(
            instance_name(Some(Path::new("D:\\a\\settings.toml"))),
            instance_name(Some(Path::new("D:\\b\\settings.toml")))
        );
    }

    #[test]
    fn instance_name_is_a_local_mutex_with_sixteen_hex_digits() {
        let name = instance_name(Some(Path::new("D:\\s.toml")));
        let digits = name
            .strip_prefix("Local\\magic-island-")
            .expect("the name is a local mutex");
        assert_eq!(digits.len(), 16, "{digits}");
        assert!(
            digits
                .chars()
                .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase()),
            "{digits}"
        );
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

    #[test]
    fn a_garbage_ledger_file_is_replaced_by_a_fresh_one() {
        let dir = TempDir::new("ledger-garbage");
        let file = dir.write("days.json", "not json at all");
        let prices = PriceTable::embedded();
        let filters = vec!["p/**/*.jsonl".to_string()];
        assert!(load_ledger(&file, &prices, &filters).is_empty());
    }

    #[test]
    fn a_ledger_written_with_other_filters_is_rebuilt() {
        let dir = TempDir::new("ledger-filters");
        let prices = PriceTable::embedded();
        let kept = dir.write(
            "kept.json",
            &ledger_with_one_day(Ledger::new(
                prices.tiers(),
                vec!["p/**/*.jsonl".to_string()],
            ))
            .to_json(),
        );
        let foreign = dir.write(
            "foreign.json",
            &ledger_with_one_day(Ledger::new(
                prices.tiers(),
                vec!["other/**/*.jsonl".to_string()],
            ))
            .to_json(),
        );
        let filters = vec!["p/**/*.jsonl".to_string()];
        assert_eq!(load_ledger(&kept, &prices, &filters).len(), 1);
        assert!(load_ledger(&foreign, &prices, &filters).is_empty());
    }

    #[test]
    fn a_ledger_written_under_the_old_filtered_meaning_is_rebuilt() {
        let dir = TempDir::new("ledger-old-meaning");
        let prices = PriceTable::embedded();
        let filters = vec!["p/**/*.jsonl".to_string()];
        let saved = ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone()))
            .to_json()
            .replace("\"version\":2", "\"version\":1");
        let old = dir.write("old.json", &saved);
        assert!(
            load_ledger(&old, &prices, &filters).is_empty(),
            "days written while filters dropped sessions must not be reused"
        );
    }

    #[test]
    fn a_ledger_that_no_longer_fits_is_kept_as_provisional_days() {
        let dir = TempDir::new("ledger-provisional");
        let prices = PriceTable::embedded();
        let filters = vec!["p/**/*.jsonl".to_string()];
        let saved = ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone()))
            .to_json()
            .replace(
                &format!("\"version\":{}", magic_island_core::ledger::LEDGER_VERSION),
                "\"version\":0",
            );
        let old = dir.write("old.json", &saved);
        let provisional =
            load_provisional_ledger(&old, &prices, &filters).expect("the old days are kept");
        assert_eq!(provisional.len(), 1);
        assert!(load_ledger(&old, &prices, &filters).is_empty());
        let current = dir.write(
            "current.json",
            &ledger_with_one_day(Ledger::new(prices.tiers(), filters.clone())).to_json(),
        );
        assert!(load_provisional_ledger(&current, &prices, &filters).is_none());
        let garbage = dir.write("garbage.json", "not json at all");
        assert!(load_provisional_ledger(&garbage, &prices, &filters).is_none());
    }

    fn ledger_with_one_day(mut ledger: Ledger) -> Ledger {
        use magic_island_core::ledger::{LedgerDay, day_bounds};
        let today = Utc::now().date_naive();
        let (start, end) = day_bounds(today, &Utc);
        ledger.insert(
            today,
            LedgerDay {
                start,
                end,
                rows: Vec::new(),
                claude_absent: false,
            },
        );
        ledger
    }

    #[test]
    fn carry_over_copies_an_old_file_into_a_new_folder() {
        let dir = TempDir::new("carry-copy");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("settings.toml"), "position = 5").unwrap();
        assert!(carry_over(&old, &new, "settings.toml").unwrap());
        assert_eq!(
            fs::read_to_string(new.join("settings.toml")).unwrap(),
            "position = 5"
        );
        assert!(
            old.join("settings.toml").is_file(),
            "the old file must stay, it is copied, not moved"
        );
    }

    #[test]
    fn carry_over_happens_once() {
        let dir = TempDir::new("carry-once");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("days.json"), "first").unwrap();
        assert!(carry_over(&old, &new, "days.json").unwrap());
        fs::write(new.join("days.json"), "edited in the new folder").unwrap();
        fs::write(old.join("days.json"), "second").unwrap();
        assert!(!carry_over(&old, &new, "days.json").unwrap());
        assert_eq!(
            fs::read_to_string(new.join("days.json")).unwrap(),
            "edited in the new folder"
        );
    }

    #[test]
    fn carry_over_never_overwrites_a_new_file() {
        let dir = TempDir::new("carry-keep");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("settings.toml"), "old").unwrap();
        fs::write(new.join("settings.toml"), "new").unwrap();
        assert!(!carry_over(&old, &new, "settings.toml").unwrap());
        assert_eq!(
            fs::read_to_string(new.join("settings.toml")).unwrap(),
            "new"
        );
    }

    #[test]
    fn carry_over_does_nothing_without_the_old_folder() {
        let dir = TempDir::new("carry-absent");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        assert!(!carry_over(&old, &new, "settings.toml").unwrap());
        assert!(
            !new.exists(),
            "no new folder is made when there is nothing to carry over"
        );
    }

    #[test]
    fn default_run_carries_over_settings_and_ledger() {
        let bases = data_bases_to_carry_over(
            &Options::default(),
            env(&[("APPDATA", "C:\\r"), ("LOCALAPPDATA", "C:\\l")]),
        );
        assert_eq!(
            bases,
            [
                (PathBuf::from("C:\\r"), "settings.toml"),
                (PathBuf::from("C:\\l"), "days.json")
            ]
        );
    }

    #[test]
    fn a_settings_flag_carries_over_nothing() {
        let options = Options {
            settings: Some(PathBuf::from("D:\\s.toml")),
            ..Options::default()
        };
        let bases = data_bases_to_carry_over(
            &options,
            env(&[("APPDATA", "C:\\r"), ("LOCALAPPDATA", "C:\\l")]),
        );
        assert!(bases.is_empty());
    }

    #[test]
    fn a_ledger_or_logs_flag_carries_over_only_settings() {
        for options in [
            Options {
                ledger: Some(PathBuf::from("D:\\days.json")),
                ..Options::default()
            },
            Options {
                logs_dir: Some(PathBuf::from("D:\\logs")),
                ..Options::default()
            },
        ] {
            let bases = data_bases_to_carry_over(
                &options,
                env(&[("APPDATA", "C:\\r"), ("LOCALAPPDATA", "C:\\l")]),
            );
            assert_eq!(bases, [(PathBuf::from("C:\\r"), "settings.toml")]);
        }
    }
}
