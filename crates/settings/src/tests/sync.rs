use super::*;
use toml::{Table, Value};

const EXAMPLE: &str = "[sync]\nname = \"mac\"\nport = 47615\nconnect = [\"home-pc\"]\naccept = [\"work-pc\"]\nshare_prices = true\n";

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn sync_in(text: &str) -> SyncSettings {
    Settings::from_toml(text).unwrap().sync
}

fn sync_section(text: &str) -> Option<Value> {
    text.parse::<Table>().unwrap().remove("sync")
}

#[test]
fn without_a_section_there_is_no_sync_and_the_port_is_the_usual_one() {
    let settings = Settings::from_toml("").unwrap();
    assert_eq!(settings.sync, SyncSettings::default());
    assert!(settings.sync.is_empty());
    assert_eq!(settings.sync.port(), 47615);
    assert_eq!(sync_section(&settings.to_toml()), None);
}

#[test]
fn the_sync_section_reads_and_writes_back_the_same_fields() {
    let settings = Settings::from_toml(EXAMPLE).unwrap();
    assert_eq!(
        settings.sync,
        SyncSettings {
            enabled: true,
            name: Some("mac".to_string()),
            icon: None,
            port: Some(47615),
            connect: names(&["home-pc"]),
            accept: names(&["work-pc"]),
            incoming: false,
            share_settings: false,
            share_prices: true,
        }
    );
    assert_eq!(Settings::from_toml(&settings.to_toml()).unwrap(), settings);
}

#[test]
fn one_listed_machine_in_either_list_is_enough_for_sync() {
    let rows = [
        ("connect = [\"pc\"]", false),
        ("accept = [\"pc\"]", false),
        ("name = \"mac\"\nport = 5000", true),
    ];
    for (fields, empty) in rows {
        assert_eq!(
            sync_in(&format!("[sync]\n{fields}\n")).is_empty(),
            empty,
            "{fields}"
        );
    }
}

#[test]
fn a_section_without_machines_survives_a_full_rewrite() {
    for fields in ["name = \"mac\"", "port = 5000"] {
        let text = format!("[sync]\n{fields}\n");
        let settings = Settings::from_toml(&text).unwrap();
        assert!(settings.sync.is_empty(), "{fields}");
        assert_eq!(
            sync_section(&settings.to_toml()),
            sync_section(&text),
            "{fields}"
        );
    }
}

#[test]
fn a_broken_section_or_field_drops_only_that_part() {
    let broken = Settings::from_toml("show_speed = true\nsync = 3\n").unwrap();
    assert!(broken.show_speed);
    assert_eq!(broken.sync, SyncSettings::default());

    let mixed = Settings::from_toml(
        "show_speed = true\n[sync]\nconnect = \"pc\"\naccept = [1, \"mac\", true]\n",
    )
    .unwrap();
    assert!(mixed.show_speed);
    assert_eq!(
        mixed.sync,
        SyncSettings {
            accept: names(&["mac"]),
            ..Default::default()
        }
    );
}

#[test]
fn listed_names_are_trimmed_and_kept_once_in_their_order() {
    for key in ["connect", "accept"] {
        let sync = sync_in(&format!(
            "[sync]\n{key} = [\" pc \", \"\", \"  \", \"pc\", \"mac\", \"pc\"]\n"
        ));
        let read = if key == "connect" {
            sync.connect
        } else {
            sync.accept
        };
        assert_eq!(read, names(&["pc", "mac"]), "{key}");
    }
}

#[test]
fn the_own_name_is_trimmed_and_absent_when_blank_or_not_text() {
    let rows = [
        ("\" mac \"", Some("mac")),
        ("\"  \"", None),
        ("\"\"", None),
        ("5", None),
    ];
    for (written, expected) in rows {
        assert_eq!(
            sync_in(&format!("[sync]\nname = {written}\n"))
                .name
                .as_deref(),
            expected,
            "{written}"
        );
    }
}

#[test]
fn an_unusable_port_reads_as_absent_and_falls_back() {
    let rows = [
        ("0", None, 47615),
        ("1", Some(1), 1),
        ("65535", Some(65535), 65535),
        ("65536", None, 47615),
        ("-1", None, 47615),
        ("\"47615\"", None, 47615),
    ];
    for (written, stored, used) in rows {
        let sync = sync_in(&format!("[sync]\nport = {written}\n"));
        assert_eq!((sync.port, sync.port()), (stored, used), "{written}");
    }
}

#[test]
fn saving_another_setting_keeps_the_section_as_written() {
    let hand_written =
        "[sync]\nname = 5\nport = \"47615\"\nconnect = [\" pc \", \"pc\", 1]\naccept = \"mac\"\n";
    let switches = AgentSwitches {
        sessions_off: ["codex".to_string()].into(),
        ..Default::default()
    };
    for text in [EXAMPLE, hand_written] {
        let saved = [
            ("agents", with_agent_switches(text, &switches)),
            ("show_speed", with_show_speed(text, true)),
            ("font", with_font(text, Some("Inter"))),
        ];
        for (setting, written) in saved {
            let written = written.unwrap();
            assert!(written.contains(setting), "{written}");
            assert_eq!(sync_section(&written), sync_section(text), "{setting}");
        }
    }
}
