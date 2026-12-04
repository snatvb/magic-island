use magic_island_core::screen::ScreenRect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFacts {
    pub rect: ScreenRect,
}

pub fn is_fullscreen(window: &WindowFacts, monitor_bounds: ScreenRect) -> bool {
    window.rect == monitor_bounds
}

pub fn foreground_window_facts() -> Option<WindowFacts> {
    None
}
