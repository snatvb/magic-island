use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, WS_CAPTION,
};

use crate::geometry::ScreenRect;

const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFacts {
    pub rect: ScreenRect,
    pub has_caption: bool,
    pub class_name: String,
}

pub fn is_fullscreen(window: &WindowFacts, monitor_bounds: ScreenRect) -> bool {
    let covers_monitor = window.rect.left <= monitor_bounds.left
        && window.rect.top <= monitor_bounds.top
        && window.rect.right >= monitor_bounds.right
        && window.rect.bottom >= monitor_bounds.bottom;
    covers_monitor && !window.has_caption && !DESKTOP_CLASSES.contains(&window.class_name.as_str())
}

pub fn foreground_window_facts() -> Option<WindowFacts> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.ok()?;
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) };
    if style == 0 {
        return None;
    }
    let mut class = [0u16; 256];
    let length = unsafe { GetClassNameW(window, &mut class) };
    if length <= 0 {
        return None;
    }
    let caption_bits = WS_CAPTION.0 as isize;
    Some(WindowFacts {
        rect: ScreenRect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        },
        has_caption: style & caption_bits == caption_bits,
        class_name: String::from_utf16_lossy(&class[..length as usize]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 3840,
        bottom: 1600,
    };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn covers(left: i32, top: i32, right: i32, bottom: i32, caption: bool, class: &str) -> bool {
        is_fullscreen(
            &WindowFacts {
                rect: rect(left, top, right, bottom),
                has_caption: caption,
                class_name: class.to_string(),
            },
            MONITOR,
        )
    }

    fn facts(left: i32, top: i32, right: i32, bottom: i32) -> WindowFacts {
        WindowFacts {
            rect: rect(left, top, right, bottom),
            has_caption: false,
            class_name: "X".to_string(),
        }
    }

    #[test]
    fn a_borderless_window_covering_the_monitor_is_full_screen() {
        assert!(covers(0, 0, 3840, 1600, false, "Chrome_WidgetWin_1"));
    }

    #[test]
    fn a_window_larger_than_the_monitor_still_covers_it() {
        assert!(covers(-8, -8, 3848, 1608, false, "UnityWndClass"));
    }

    #[test]
    fn a_maximized_window_with_the_taskbar_visible_is_not_full_screen() {
        assert!(!covers(-8, -8, 3848, 1560, true, "Chrome_WidgetWin_1"));
    }

    #[test]
    fn a_maximized_window_with_an_auto_hiding_taskbar_is_not_full_screen() {
        assert!(!covers(-8, -8, 3848, 1608, true, "Notepad"));
    }

    #[test]
    fn a_window_one_pixel_short_at_the_bottom_is_not_full_screen() {
        assert!(!covers(0, 0, 3840, 1599, false, "X"));
    }

    #[test]
    fn a_window_one_pixel_short_at_the_left_is_not_full_screen() {
        assert!(!covers(1, 0, 3840, 1600, false, "X"));
    }

    #[test]
    fn the_progman_desktop_is_not_full_screen() {
        assert!(!covers(0, 0, 3840, 1600, false, "Progman"));
    }

    #[test]
    fn the_workerw_desktop_is_not_full_screen() {
        assert!(!covers(0, 0, 3840, 1600, false, "WorkerW"));
    }

    #[test]
    fn a_window_full_screen_on_another_monitor_does_not_cover_this_one() {
        assert!(!covers(3840, 0, 5760, 1080, false, "X"));
    }

    #[test]
    fn a_window_full_screen_on_its_own_monitor_covers_it() {
        assert!(is_fullscreen(
            &facts(3840, 0, 5760, 1080),
            rect(3840, 0, 5760, 1080)
        ));
    }

    #[test]
    fn a_window_full_screen_on_a_monitor_left_of_the_primary_covers_it() {
        assert!(is_fullscreen(
            &facts(-1920, 0, 0, 1080),
            rect(-1920, 0, 0, 1080)
        ));
    }
}
