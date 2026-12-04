use std::time::Duration;

const FALLBACK_DOUBLE_CLICK: Duration = Duration::from_millis(500);

pub fn drag_modifier_pressed() -> bool {
    false
}

pub fn cursor_position() -> Option<(i32, i32)> {
    None
}

pub fn double_click_time() -> Duration {
    FALLBACK_DOUBLE_CLICK
}
