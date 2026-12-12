use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsZoomed,
    WS_CAPTION,
};

use magic_island_shared::screen::ScreenRect;

const DESKTOP_CLASSES: [&str; 2] = ["Progman", "WorkerW"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFacts {
    pub rect: ScreenRect,
    pub has_caption: bool,
    pub maximized: bool,
    pub class_name: String,
}

pub fn is_fullscreen(window: &WindowFacts, monitor_bounds: ScreenRect) -> bool {
    let covers_monitor = window.rect.left <= monitor_bounds.left
        && window.rect.top <= monitor_bounds.top
        && window.rect.right >= monitor_bounds.right
        && window.rect.bottom >= monitor_bounds.bottom;
    covers_monitor
        && !window.has_caption
        && !window.maximized
        && !DESKTOP_CLASSES.contains(&window.class_name.as_str())
}

fn has_caption(style: isize) -> bool {
    let caption_bits = WS_CAPTION.0 as isize;
    style & caption_bits == caption_bits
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
    Some(WindowFacts {
        rect: ScreenRect {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        },
        has_caption: has_caption(style),
        maximized: unsafe { IsZoomed(window) }.as_bool(),
        class_name: String::from_utf16_lossy(&class[..length as usize]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WS_BORDER, WS_DLGFRAME, WS_VISIBLE};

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

    fn covers(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        caption: bool,
        maximized: bool,
        class: &str,
    ) -> bool {
        is_fullscreen(
            &WindowFacts {
                rect: rect(left, top, right, bottom),
                has_caption: caption,
                maximized,
                class_name: class.to_string(),
            },
            MONITOR,
        )
    }

    fn facts(left: i32, top: i32, right: i32, bottom: i32) -> WindowFacts {
        WindowFacts {
            rect: rect(left, top, right, bottom),
            has_caption: false,
            maximized: false,
            class_name: "X".to_string(),
        }
    }

    #[test]
    fn a_borderless_window_covering_the_monitor_is_full_screen() {
        assert!(covers(0, 0, 3840, 1600, false, false, "Chrome_WidgetWin_1"));
    }

    #[test]
    fn a_window_larger_than_the_monitor_still_covers_it() {
        assert!(covers(-8, -8, 3848, 1608, false, false, "UnityWndClass"));
    }

    #[test]
    fn a_maximized_window_with_the_taskbar_visible_is_not_full_screen() {
        assert!(!covers(
            -8,
            -8,
            3848,
            1560,
            true,
            false,
            "Chrome_WidgetWin_1"
        ));
    }

    #[test]
    fn a_maximized_window_with_an_auto_hiding_taskbar_is_not_full_screen() {
        assert!(!covers(-8, -8, 3848, 1608, true, false, "Notepad"));
    }

    #[test]
    fn a_frameless_maximized_window_under_an_auto_hiding_taskbar_is_not_full_screen() {
        assert!(!covers(
            -8,
            -8,
            3848,
            1608,
            false,
            true,
            "MozillaWindowClass"
        ));
    }

    #[test]
    fn a_frameless_unmaximized_window_in_the_same_class_is_full_screen() {
        assert!(covers(0, 0, 3840, 1600, false, false, "MozillaWindowClass"));
    }

    #[test]
    fn a_window_one_pixel_short_at_the_bottom_is_not_full_screen() {
        assert!(!covers(0, 0, 3840, 1599, false, false, "X"));
    }

    #[test]
    fn a_window_one_pixel_short_at_the_left_is_not_full_screen() {
        assert!(!covers(1, 0, 3840, 1600, false, false, "X"));
    }

    #[test]
    fn the_progman_desktop_is_not_full_screen() {
        assert!(!covers(0, 0, 3840, 1600, false, false, "Progman"));
    }

    #[test]
    fn the_workerw_desktop_is_not_full_screen() {
        assert!(!covers(0, 0, 3840, 1600, false, false, "WorkerW"));
    }

    #[test]
    fn a_window_full_screen_on_another_monitor_does_not_cover_this_one() {
        assert!(!covers(3840, 0, 5760, 1080, false, false, "X"));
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

    #[test]
    fn ws_border_alone_is_not_a_caption() {
        assert!(!has_caption(WS_BORDER.0 as isize));
    }

    #[test]
    fn ws_dlgframe_alone_is_not_a_caption() {
        assert!(!has_caption(WS_DLGFRAME.0 as isize));
    }

    #[test]
    fn border_and_dlgframe_together_are_a_caption() {
        assert!(has_caption((WS_BORDER.0 | WS_DLGFRAME.0) as isize));
    }

    #[test]
    fn a_style_without_caption_bits_is_not_a_caption() {
        assert!(!has_caption(WS_VISIBLE.0 as isize));
    }
}
