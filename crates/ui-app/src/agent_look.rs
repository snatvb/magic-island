use magic_island_settings::GrokName;
use magic_island_ui_kit::set_agent_look;
use slint::ComponentHandle;

use crate::{AgentLook, AppWindow};

pub fn apply_to_app(window: &AppWindow, grok_name: GrokName) {
    set_agent_look!(window.global::<AgentLook>(), grok_name);
}
