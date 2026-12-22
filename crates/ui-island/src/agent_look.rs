use magic_island_domain::session::Provider;
use magic_island_settings::GrokName;
use magic_island_ui_kit::set_agent_look;
use slint::{ComponentHandle, SharedString};

use crate::{AgentLook, IslandWindow};

pub fn apply(island: &IslandWindow, grok_name: GrokName) {
    set_agent_look!(island.global::<AgentLook>(), grok_name);
}

pub fn shown_name(island: &IslandWindow, provider: Provider) -> SharedString {
    island
        .global::<AgentLook>()
        .invoke_shown_name(provider.key().into(), provider.name().into())
}
