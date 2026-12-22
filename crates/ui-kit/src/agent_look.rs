#[macro_export]
macro_rules! set_agent_look {
    ($look:expr, $grok_name:expr) => {{
        let look = &$look;
        let grok_name: ::magic_island_settings::GrokName = $grok_name;
        look.set_grok_as_cursor(grok_name == ::magic_island_settings::GrokName::Cursor);
        look.set_grok_name(::magic_island_settings::Choice::label(grok_name).into());
    }};
}
