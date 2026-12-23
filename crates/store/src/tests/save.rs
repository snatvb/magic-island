use super::*;
use std::collections::BTreeSet;

use magic_island_settings::{AgentSwitches, SyncSettings};

type Saver = fn(&Path) -> std::io::Result<()>;

struct FreshRow {
    name: &'static str,
    save: Saver,
    written: &'static [&'static str],
    expected: Settings,
}

struct KeepRow {
    name: &'static str,
    save: Saver,
    fixture: &'static str,
    written: &'static [&'static str],
    kept: &'static [&'static str],
    absent: &'static [&'static str],
}

fn loaded_with(warning: Option<&str>) -> LoadedSettings {
    LoadedSettings {
        settings: Settings::default(),
        warning: warning.map(str::to_string),
    }
}

fn named_sync() -> SyncSettings {
    SyncSettings {
        name: Some("pc".to_string()),
        connect: vec!["mac".to_string()],
        ..SyncSettings::default()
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
fn save_target_is_the_path_only_when_the_file_read_cleanly() {
    let broken = "settings D:\\s.toml: broken; using defaults";
    let rows = [
        (
            "a file that read cleanly",
            Some(path("D:\\s.toml")),
            None,
            Some(path("D:\\s.toml")),
        ),
        (
            "a file that did not read",
            Some(path("D:\\s.toml")),
            Some(broken),
            None,
        ),
        ("no file", None, None, None),
    ];
    for (name, file, warning, want) in rows {
        assert_eq!(save_target(file, &loaded_with(warning)), want, "{name}");
    }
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
fn savers_refuse_a_half_typed_file_and_leave_its_bytes() {
    const HALF_TYPED: &str = "session_filters = []\n[prices.other\n";
    let rows: [(&str, Saver, &str); 5] = [
        (
            "position",
            |file| save_position(file, &moved_position()),
            "the position was not saved",
        ),
        (
            "share_rings",
            |file| save_share_rings(file, ShareRings::Money, SharePeriod::Week),
            "the share rings were not saved",
        ),
        (
            "limit_ring",
            |file| save_choice(file, &LIMIT_RING, LimitRingMode::Both),
            "the limit ring was not saved",
        ),
        (
            "show_speed",
            |file| save_show_speed(file, true),
            "the speed choice was not saved",
        ),
        (
            "sync",
            |file| save_sync(file, &named_sync()),
            "the machines were not saved",
        ),
    ];
    for (name, save, not_saved) in rows {
        let dir = TempDir::new(&format!("half-typed-{name}"));
        let file = dir.write("settings.toml", HALF_TYPED);
        let error = save(&file).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{name}");
        assert!(error.to_string().contains(not_saved), "{name}: {error}");
        assert_eq!(fs::read(&file).unwrap(), HALF_TYPED.as_bytes(), "{name}");
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{name}: {:?}",
            tmp_files(&dir.path)
        );
    }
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
fn savers_create_a_missing_file_with_their_choice() {
    let rows = [
        FreshRow {
            name: "position",
            save: |file| save_position(file, &moved_position()),
            written: &[],
            expected: settings_at(moved_position()),
        },
        FreshRow {
            name: "share_rings",
            save: |file| save_share_rings(file, ShareRings::Tokens, SharePeriod::Month),
            written: &["share_rings = \"tokens\"", "share_period = \"month\""],
            expected: Settings {
                share_rings: ShareRings::Tokens,
                share_period: SharePeriod::Month,
                ..Settings::default()
            },
        },
        FreshRow {
            name: "island_speed_mode",
            save: |file| save_choice(file, &ISLAND_SPEED_MODE, IslandSpeedMode::Combined),
            written: &["island_speed_mode = \"combined\""],
            expected: Settings {
                island_speed_mode: IslandSpeedMode::Combined,
                ..Settings::default()
            },
        },
        FreshRow {
            name: "limit_ring",
            save: |file| save_choice(file, &LIMIT_RING, LimitRingMode::Week),
            written: &["limit_ring = \"week\""],
            expected: Settings {
                limit_ring: LimitRingMode::Week,
                ..Settings::default()
            },
        },
        FreshRow {
            name: "row_speed_window",
            save: |file| save_choice(file, &ROW_SPEED_WINDOW, SpeedWindow::M2),
            written: &["row_speed_window = \"2m\"", "island_speed_window = \"60s\""],
            expected: Settings {
                row_speed_window: SpeedWindow::M2,
                ..Settings::default()
            },
        },
        FreshRow {
            name: "show_speed",
            save: |file| save_show_speed(file, true),
            written: &["show_speed = true"],
            expected: Settings {
                show_speed: true,
                ..Settings::default()
            },
        },
        FreshRow {
            name: "agent_switches",
            save: |file| {
                save_agent_switches(
                    file,
                    &AgentSwitches {
                        sessions_off: BTreeSet::from(["codex".to_string()]),
                        limits_off: BTreeSet::from(["claude".to_string()]),
                    },
                )
            },
            written: &[
                "[agents]",
                "sessions_off = [\"codex\"]",
                "limits_off = [\"claude\"]",
            ],
            expected: Settings {
                agents: AgentSwitches {
                    sessions_off: BTreeSet::from(["codex".to_string()]),
                    limits_off: BTreeSet::from(["claude".to_string()]),
                },
                ..Settings::default()
            },
        },
        FreshRow {
            name: "sync",
            save: |file| save_sync(file, &named_sync()),
            written: &["[sync]", "name = \"pc\"", "connect = [\"mac\"]"],
            expected: Settings {
                sync: named_sync(),
                ..Settings::default()
            },
        },
    ];
    for row in rows {
        let dir = TempDir::new(&format!("fresh-{}", row.name));
        let file = dir.path.join("settings.toml");
        (row.save)(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        for line in row.written {
            assert!(text.contains(line), "{}: {text}", row.name);
        }
        assert_eq!(read_back(&file), row.expected, "{}", row.name);
        assert!(
            tmp_files(&dir.path).is_empty(),
            "{}: {:?}",
            row.name,
            tmp_files(&dir.path)
        );
    }
}

#[test]
fn savers_keep_the_other_keys_and_write_only_their_own() {
    let rows = [
        KeepRow {
            name: "sync",
            save: |file| save_sync(file, &named_sync()),
            fixture: "start_hidden = true\n[sync]\nname = \"old\"\naccept = [\"nas\"]\n",
            written: &["[sync]", "name = \"pc\"", "connect = [\"mac\"]"],
            kept: &["start_hidden = true"],
            absent: &["old", "accept", "enabled"],
        },
        KeepRow {
            name: "share_rings",
            save: |file| save_share_rings(file, ShareRings::Off, SharePeriod::Week),
            fixture: "start_hidden = true\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.\"my-model\"]\ninput = 1.0\n",
            written: &["share_rings = \"off\"", "share_period = \"week\""],
            kept: &["start_hidden = true"],
            absent: &[],
        },
        KeepRow {
            name: "share_rings_month",
            save: |file| save_share_rings(file, ShareRings::Money, SharePeriod::Month),
            fixture: "session_filters = []\n",
            written: &["share_period = \"month\"", "share_rings = \"money\""],
            kept: &[],
            absent: &[],
        },
        KeepRow {
            name: "island_speed_mode",
            save: |file| save_choice(file, &ISLAND_SPEED_MODE, IslandSpeedMode::Combined),
            fixture: "start_hidden = true\nshow_speed = true\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.\"my-model\"]\ninput = 1.0\n",
            written: &["island_speed_mode = \"combined\""],
            kept: &["start_hidden = true", "show_speed = true"],
            absent: &[],
        },
        KeepRow {
            name: "limit_ring",
            save: |file| save_choice(file, &LIMIT_RING, LimitRingMode::Fuller),
            fixture: "start_hidden = true\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.my-model]\ninput = 1.0\n",
            written: &["limit_ring = \"fuller\""],
            kept: &["start_hidden = true"],
            absent: &["outer_ring"],
        },
        KeepRow {
            name: "outer_ring",
            save: |file| save_choice(file, &OUTER_RING, OuterRing::Week),
            fixture: "session_filters = []\n",
            written: &["outer_ring = \"week\""],
            kept: &[],
            absent: &["limit_ring"],
        },
        KeepRow {
            name: "island_speed_window",
            save: |file| save_choice(file, &ISLAND_SPEED_WINDOW, SpeedWindow::S15),
            fixture: "session_filters = []\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"my-model\"]\ninput = 1.0\n",
            written: &["island_speed_window = \"15s\""],
            kept: &[],
            absent: &["row_speed_window"],
        },
        KeepRow {
            name: "show_speed",
            save: |file| save_show_speed(file, true),
            fixture: "start_hidden = true\nshare_rings = \"tokens\"\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY1\"\n[prices.my-model]\ninput = 1.0\n",
            written: &["show_speed = true"],
            kept: &["start_hidden = true", "share_rings = \"tokens\""],
            absent: &[],
        },
        KeepRow {
            name: "show_speed_replaced",
            save: |file| save_show_speed(file, false),
            fixture: "show_speed = true\nshare_period = \"month\"\n",
            written: &["show_speed = false"],
            kept: &["share_period = \"month\""],
            absent: &["show_speed = true"],
        },
    ];
    for row in rows {
        let dir = TempDir::new(&format!("keep-{}", row.name));
        let file = dir.write("settings.toml", row.fixture);
        let before = Settings::from_toml(row.fixture).unwrap();
        (row.save)(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        for line in row.written {
            assert!(text.contains(line), "{}: {text}", row.name);
        }
        for line in row.kept {
            assert!(text.contains(line), "{} lost {line}: {text}", row.name);
        }
        for line in row.absent {
            assert!(!text.contains(line), "{} wrote {line}: {text}", row.name);
        }
        let after = read_back(&file);
        assert_eq!(after.position, before.position, "{}", row.name);
        assert_eq!(after.prices, before.prices, "{}", row.name);
    }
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
fn save_shared_writes_only_what_changed_and_refuses_a_broken_file() {
    let dir = TempDir::new("save-shared");
    let before = Settings::default();
    let mut after = before.clone();
    after.show_speed = true;
    let file = dir.write("settings.toml", "start_hidden = true\nperiod = \"7d\"\n");
    save_shared(&file, &before, &after).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "cache_zero_migrated = true",
            "period = \"7d\"",
            "show_speed = true",
            "start_hidden = true"
        ]
    );

    let broken = dir.write("settings.toml", "half = ");
    let error = save_shared(&broken, &before, &after).unwrap_err();
    assert!(error.to_string().contains("were not saved"), "{error}");
    assert_eq!(fs::read_to_string(&broken).unwrap(), "half = ");

    let missing = dir.path.join("missing.toml");
    save_shared(&missing, &before, &after).unwrap();
    assert_eq!(read_back(&missing), after);
}
