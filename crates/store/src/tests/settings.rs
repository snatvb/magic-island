use super::*;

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
    let path = dir.write("settings.toml", "session_filters = 5");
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
    let path = dir.write("settings.toml", "session_filters = 5");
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
        magic_island_settings::Position {
            monitor: Some("\\\\.\\DISPLAY2".to_string()),
            placement: magic_island_settings::Placement::Free { x: 40, y: 20 },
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
