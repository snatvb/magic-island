use magic_island_domain::session::Provider;
use magic_island_settings::{Choice, MachineIcon};
use std::collections::BTreeSet;
use std::path::Path;

const COMMON_SLINT: &str = include_str!("../ui/common.slint");

#[test]
fn every_provider_has_an_agent_icon_branch_and_file() {
    for provider in Provider::ALL {
        let key = provider.key();
        let branch = format!(r#"root.provider == "{key}" ? @image-url("assets/{key}.svg")"#);
        assert!(
            COMMON_SLINT.contains(&branch),
            "AgentIcon has no branch: {branch}"
        );
        let file = format!(
            "{}{key}.svg",
            concat!(env!("CARGO_MANIFEST_DIR"), "/ui/assets/")
        );
        assert!(Path::new(&file).exists(), "missing icon file: {file}");
    }
}

#[test]
fn every_machine_icon_has_its_own_picture() {
    let mut pictures = BTreeSet::new();
    for icon in MachineIcon::ALL.iter().copied() {
        let word = icon.word();
        let picture = format!(r#"@image-url("assets/machines/{word}.svg")"#);
        let branch = if icon == MachineIcon::default() {
            format!(": {picture};")
        } else {
            format!(r#"root.icon == "{word}" ? {picture}"#)
        };
        assert!(COMMON_SLINT.contains(&branch), "MachineIcon: {branch}");
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/ui/assets/machines/");
        let drawn = std::fs::read_to_string(format!("{folder}{word}.svg")).unwrap();
        assert!(pictures.insert(drawn), "{word} repeats another picture");
    }
}
