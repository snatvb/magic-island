use std::time::Duration;

use objc2_app_kit::NSEvent;
use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID};

use crate::coords::Desktop;
use crate::monitor::scale_at;

pub fn drag_modifier_pressed() -> bool {
    is_drag_modifier(CGEventSource::flags_state(
        CGEventSourceStateID::CombinedSessionState,
    ))
}

fn is_drag_modifier(flags: CGEventFlags) -> bool {
    flags.intersects(CGEventFlags::MaskControl | CGEventFlags::MaskCommand)
}

pub fn cursor_position() -> Option<(i32, i32)> {
    let mouse = NSEvent::mouseLocation();
    Desktop::current(scale_at(mouse)?).map(|desktop| desktop.screen_point(mouse))
}

pub fn double_click_time() -> Duration {
    Duration::from_secs_f64(NSEvent::doubleClickInterval())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_or_command_held_counts_as_the_drag_modifier() {
        let cases = [
            (CGEventFlags(0), false),
            (CGEventFlags::MaskControl, true),
            (CGEventFlags::MaskCommand, true),
            (CGEventFlags::MaskShift | CGEventFlags::MaskAlternate, false),
            (CGEventFlags::MaskShift | CGEventFlags::MaskCommand, true),
        ];
        for (flags, expected) in cases {
            assert_eq!(is_drag_modifier(flags), expected);
        }
    }
}
