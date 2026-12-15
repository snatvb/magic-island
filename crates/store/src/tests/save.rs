use super::*;

fn loaded_with(warning: Option<&str>) -> LoadedSettings {
    LoadedSettings {
        settings: Settings::default(),
        warning: warning.map(str::to_string),
    }
}

fn settings_at(position: Position) -> Settings {
    Settings {
        position,
        ..Settings::default()
    }
}

fn save_choice<C: Choice + Sync>(path: &Path, stored: &Stored<C>, value: C) -> std::io::Result<()> {
    save_choices(path, &[(stored, value.index())])
}

fn save_share_rings(path: &Path, rings: ShareRings, period: SharePeriod) -> std::io::Result<()> {
    save_choices(
        path,
        &[
            (&SHARE_RINGS, rings.index()),
            (&SHARE_PERIOD, period.index()),
        ],
    )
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
        settings.prices["my-model"].as_custom().unwrap(),
        &magic_island_pricing::ModelPrice {
            input: 1.0,
            output: 2.0,
            cache_read: Some(0.1),
            ..Default::default()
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

#[cfg(unix)]
#[test]
fn save_position_refuses_a_file_it_cannot_read_and_keeps_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("save-unreadable");
    let file = dir.write("settings.toml", "start_hidden = true\n");
    let readable = fs::metadata(&file).unwrap().permissions();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o200)).unwrap();
    let result = save_position(&file, &moved_position());
    fs::set_permissions(&file, readable).unwrap();
    let error = result.expect_err("a file that cannot be read is kept");
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read_to_string(&file).unwrap(), "start_hidden = true\n");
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
    assert_eq!(settings.prices["my-model"].as_custom().unwrap().input, 1.0);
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
    assert_eq!(read_back(&file).prices["m"].as_custom().unwrap().input, 1.0);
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
    assert_eq!(settings.prices["my-model"].as_custom().unwrap().input, 1.0);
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
    assert_eq!(settings.prices["my-model"].as_custom().unwrap().input, 1.0);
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
    assert_eq!(settings.prices["my-model"].as_custom().unwrap().input, 1.0);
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
    assert_eq!(settings.prices["my-model"].as_custom().unwrap().input, 1.0);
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
    assert_eq!(settings.prices["my-model"].as_custom().unwrap().input, 1.0);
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
