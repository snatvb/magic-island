use libc::pid_t;
use magic_island_core::screen::ScreenRect;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWorkspace};
use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
    kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID,
};
use objc2_foundation::NSPoint;

use crate::coords::Desktop;

const NO_RELATIVE_WINDOW: u32 = 0;
const NORMAL_WINDOW_LAYER: i32 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowFacts {
    pub rect: ScreenRect,
}

pub fn is_fullscreen(window: &WindowFacts, monitor_bounds: ScreenRect) -> bool {
    let rect = window.rect;
    rect.left <= monitor_bounds.left
        && rect.top <= monitor_bounds.top
        && rect.right >= monitor_bounds.right
        && rect.bottom >= monitor_bounds.bottom
}

pub fn foreground_window_facts() -> Option<WindowFacts> {
    let mtm = MainThreadMarker::new()?;
    let pid = NSWorkspace::sharedWorkspace()
        .frontmostApplication()?
        .processIdentifier();
    let bounds = frontmost_window_bounds(pid)?;
    let desktop = Desktop::current(1.0)?;
    let scale = screen_scale_at(mtm, desktop, window_center(bounds))?;
    Some(WindowFacts {
        rect: pixel_rect(bounds, scale),
    })
}

fn frontmost_window_bounds(pid: pid_t) -> Option<CGRect> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let windows = CGWindowListCopyWindowInfo(options, NO_RELATIVE_WINDOW)?;
    let windows = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary>>(windows) };
    for dictionary in windows.to_vec() {
        if let Some(bounds) = layer_zero_bounds_of(&dictionary, pid) {
            return Some(bounds);
        }
    }
    None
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

fn window_center(bounds: CGRect) -> NSPoint {
    NSPoint::new(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    )
}

fn screen_scale_at(mtm: MainThreadMarker, desktop: Desktop, point: NSPoint) -> Option<f64> {
    let (x, y) = (point.x.round() as i32, point.y.round() as i32);
    for screen in NSScreen::screens(mtm) {
        let rect = desktop.screen_rect(screen.frame());
        if contains(rect, x, y) {
            return Some(screen.backingScaleFactor());
        }
    }
    None
}

fn contains(rect: ScreenRect, x: i32, y: i32) -> bool {
    rect.left <= x && x < rect.right && rect.top <= y && y < rect.bottom
}

fn pixel_rect(bounds: CGRect, scale: f64) -> ScreenRect {
    ScreenRect {
        left: pixels(bounds.origin.x, scale),
        top: pixels(bounds.origin.y, scale),
        right: pixels(bounds.origin.x + bounds.size.width, scale),
        bottom: pixels(bounds.origin.y + bounds.size.height, scale),
    }
}

fn pixels(points: f64, scale: f64) -> i32 {
    (points * scale).round() as i32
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
            let window = WindowFacts { rect };
            assert_eq!(is_fullscreen(&window, MONITOR), expected, "case {index}");
        }
    }

    #[test]
    fn a_pixel_rect_scales_points_by_the_screen_scale() {
        let bounds = CGRect::new(CGPoint::new(10.0, 20.0), CGSize::new(100.0, 50.0));
        assert_eq!(
            pixel_rect(bounds, 2.0),
            ScreenRect {
                left: 20,
                top: 40,
                right: 220,
                bottom: 140,
            }
        );
    }
}
