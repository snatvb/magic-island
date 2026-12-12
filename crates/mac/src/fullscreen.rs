use libc::pid_t;
use magic_island_shared::screen::ScreenRect;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID,
};

use crate::coords::Desktop;

const NO_RELATIVE_WINDOW: u32 = 0;
const NORMAL_WINDOW_LAYER: i32 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFacts {
    pub rects: Vec<ScreenRect>,
}

pub fn is_fullscreen(window: &WindowFacts, monitor_bounds: ScreenRect) -> bool {
    window
        .rects
        .iter()
        .any(|rect| covers(*rect, monitor_bounds))
}

fn covers(rect: ScreenRect, monitor_bounds: ScreenRect) -> bool {
    rect.left <= monitor_bounds.left
        && rect.top <= monitor_bounds.top
        && rect.right >= monitor_bounds.right
        && rect.bottom >= monitor_bounds.bottom
}

pub fn foreground_window_facts() -> Option<WindowFacts> {
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()?
        .processIdentifier();
    let desktop = Desktop::current()?;
    let rects = frontmost_windows_bounds(pid)
        .into_iter()
        .map(|bounds| desktop.screen_rect_of_quartz(bounds))
        .collect();
    Some(WindowFacts { rects })
}

fn frontmost_windows_bounds(pid: pid_t) -> Vec<CGRect> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(windows) = CGWindowListCopyWindowInfo(options, NO_RELATIVE_WINDOW) else {
        return Vec::new();
    };
    let windows = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary>>(windows) };
    windows
        .to_vec()
        .iter()
        .filter_map(|dictionary| layer_zero_bounds_of(dictionary, pid))
        .collect()
}

fn layer_zero_bounds_of(dictionary: &CFRetained<CFDictionary>, pid: pid_t) -> Option<CGRect> {
    let typed: &CFDictionary<CFString, CFType> = unsafe { dictionary.cast_unchecked() };
    let owner = number_value(typed, unsafe { kCGWindowOwnerPID })?;
    let layer = number_value(typed, unsafe { kCGWindowLayer })?;
    if owner != pid || layer != NORMAL_WINDOW_LAYER {
        return None;
    }
    bounds_value(typed)
}

fn number_value(dictionary: &CFDictionary<CFString, CFType>, key: &CFString) -> Option<i32> {
    let value = dictionary.get(key)?;
    value.downcast::<CFNumber>().ok()?.as_i32()
}

fn bounds_value(dictionary: &CFDictionary<CFString, CFType>) -> Option<CGRect> {
    let value = dictionary.get(unsafe { kCGWindowBounds })?;
    let bounds = value.downcast::<CFDictionary>().ok()?;
    let mut rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
    let read = unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) };
    read.then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 3024,
        bottom: 1964,
    };

    const COVERING_CASES: [(ScreenRect, bool); 6] = [
        (
            ScreenRect {
                left: 0,
                top: 0,
                right: 3024,
                bottom: 1964,
            },
            true,
        ),
        (
            ScreenRect {
                left: -8,
                top: -8,
                right: 3032,
                bottom: 1972,
            },
            true,
        ),
        (
            ScreenRect {
                left: 0,
                top: 50,
                right: 3024,
                bottom: 1964,
            },
            false,
        ),
        (
            ScreenRect {
                left: 0,
                top: 0,
                right: 3024,
                bottom: 1963,
            },
            false,
        ),
        (
            ScreenRect {
                left: 1,
                top: 0,
                right: 3024,
                bottom: 1964,
            },
            false,
        ),
        (
            ScreenRect {
                left: 3024,
                top: 0,
                right: 6048,
                bottom: 1964,
            },
            false,
        ),
    ];

    #[test]
    fn a_window_covers_the_monitor_only_when_it_spans_all_of_it() {
        for (index, (rect, expected)) in COVERING_CASES.into_iter().enumerate() {
            let window = WindowFacts { rects: vec![rect] };
            assert_eq!(is_fullscreen(&window, MONITOR), expected, "case {index}");
        }
    }

    #[test]
    fn a_full_screen_window_behind_a_toolbar_strip_covers_the_monitor() {
        let toolbar_strip = ScreenRect {
            bottom: 136,
            ..MONITOR
        };
        let window = WindowFacts {
            rects: vec![toolbar_strip, MONITOR],
        };
        assert!(is_fullscreen(&window, MONITOR));
    }
}
