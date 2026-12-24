use super::*;

fn sync_with_icon(written: &str) -> SyncSettings {
    let text = format!("[sync]\nname = \"mac\"\n{written}\nconnect = [\"pc\"]\n");
    Settings::from_toml(&text).unwrap().sync
}

#[test]
fn every_icon_has_its_word_and_its_label() {
    let known: Vec<(&str, &str)> = MachineIcon::ALL
        .iter()
        .map(|icon| (icon.word(), icon.label()))
        .collect();
    let expected = [
        ("laptop", "Laptop"),
        ("desktop", "Desktop"),
        ("server", "Server"),
        ("terminal", "Terminal"),
        ("home", "Home"),
        ("briefcase", "Work"),
        ("gamepad", "Games"),
        ("cloud", "Cloud"),
        ("tower", "Tower"),
        ("cube", "Cube"),
        ("robot", "Robot"),
        ("office", "Office"),
        ("flask", "Flask"),
        ("plane", "Plane"),
        ("bolt", "Bolt"),
        ("star", "Star"),
    ];
    assert_eq!(known, expected);
}

#[test]
fn an_unknown_icon_is_not_chosen_and_the_rest_of_the_section_reads() {
    for (written, icon) in [
        ("icon = \"server\"", Some(MachineIcon::Server)),
        ("icon = \"toaster\"", None),
        ("icon = 5", None),
        ("", None),
    ] {
        let expected = SyncSettings {
            name: Some("mac".to_string()),
            icon,
            connect: vec!["pc".to_string()],
            ..SyncSettings::default()
        };
        assert_eq!(sync_with_icon(written), expected, "{written}");
    }
}

#[test]
fn the_icon_is_written_only_when_it_is_chosen() {
    let mut sync = sync_with_icon("");
    assert!(!with_sync("", &sync).unwrap().contains("icon"));
    sync.icon = Some(MachineIcon::Briefcase);
    let written = with_sync("", &sync).unwrap();
    assert!(written.contains("icon = \"briefcase\""), "{written}");
    assert_eq!(Settings::from_toml(&written).unwrap().sync, sync);
}

#[test]
fn the_shown_icon_is_the_chosen_one_or_the_usual_one_of_the_system() {
    let usual = if cfg!(target_os = "macos") {
        MachineIcon::Laptop
    } else {
        MachineIcon::Desktop
    };
    for (chosen, shown) in [(None, usual), (Some(MachineIcon::Home), MachineIcon::Home)] {
        let sync = SyncSettings {
            icon: chosen,
            ..SyncSettings::default()
        };
        assert_eq!(sync.shown_icon(), shown);
    }
}
