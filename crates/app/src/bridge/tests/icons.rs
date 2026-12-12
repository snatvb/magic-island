use magic_island_domain::session::Provider;
use std::path::Path;

const COMMON_SLINT: &str = include_str!("../../../ui/common.slint");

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
