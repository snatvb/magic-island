mod panel;

use std::ffi::c_void;
use std::io;
use std::ptr::NonNull;

use magic_island_shared::screen::ScreenRect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSColor,
    NSFloatingWindowLevel, NSScreen, NSStatusWindowLevel, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowLevel,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::coords::Desktop;

const OVER_MENU_BAR_LEVEL: NSWindowLevel = NSStatusWindowLevel + 2;

#[derive(Clone, Copy, Debug)]
pub struct WindowHandle(NonNull<c_void>);

impl WindowHandle {
    pub fn from_ns_view(ns_view: NonNull<c_void>) -> Self {
        Self(ns_view)
    }

    pub fn ns_view(self) -> NonNull<c_void> {
        self.0
    }
}

pub fn make_non_activating(window: WindowHandle) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    panel::become_panel(&ns_window);
    ns_window.setHidesOnDeactivate(false);
    apply_level(&ns_window, false);
}

pub fn set_over_menu_bar(window: WindowHandle, over: bool) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    apply_level(&ns_window, over);
}

fn apply_level(ns_window: &NSWindow, over: bool) {
    let level = if over {
        OVER_MENU_BAR_LEVEL
    } else {
        NSFloatingWindowLevel
    };
    ns_window.setLevel(level);
    ns_window.setCollectionBehavior(collection_behavior(over));
}

fn collection_behavior(over: bool) -> NSWindowCollectionBehavior {
    let base = NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle;
    if over {
        base | NSWindowCollectionBehavior::FullScreenAuxiliary
    } else {
        base
    }
}

pub fn make_layered(window: WindowHandle) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    ns_window.setOpaque(false);
    ns_window.setBackgroundColor(Some(&NSColor::clearColor()));
    ns_window.setHasShadow(false);
}

pub fn set_click_through(window: WindowHandle, through: bool) {
    if let Some(ns_window) = ns_window(window) {
        ns_window.setIgnoresMouseEvents(through);
    }
}

pub fn set_window_shown(window: WindowHandle, shown: bool) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    if shown {
        ns_window.orderFrontRegardless();
    } else {
        ns_window.orderOut(None);
    }
}

pub fn window_shown(window: WindowHandle) -> bool {
    ns_window(window).is_some_and(|ns_window| ns_window.isVisible())
}

pub fn window_origin(window: WindowHandle) -> Option<(i32, i32)> {
    let ns_window = ns_window(window)?;
    let rect = Desktop::current()?.screen_rect(ns_window.frame());
    Some((rect.left, rect.top))
}

pub fn primary_work_area() -> ScreenRect {
    primary_visible_rect().unwrap_or(ScreenRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    })
}

pub fn set_window_rect(window: WindowHandle, rect: ScreenRect) -> io::Result<()> {
    let unreachable = || io::Error::other("the island window is reachable only on the main thread");
    let ns_window = ns_window(window).ok_or_else(unreachable)?;
    let desktop = Desktop::current().ok_or_else(unreachable)?;
    let frame = cocoa_frame(&desktop, ns_window.backingScaleFactor(), rect);
    ns_window.setFrame_display(frame, true);
    Ok(())
}

pub fn move_window(window: WindowHandle, x: i32, y: i32) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    let Some(desktop) = Desktop::current() else {
        return;
    };
    ns_window.setFrameTopLeftPoint(desktop.cocoa_point(x, y));
}

pub fn colorref(red: u8, green: u8, blue: u8) -> u32 {
    u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16)
}

pub fn paint_title_bar(window: WindowHandle, caption: u32, _text: u32, _border: u32) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    ns_window.setTitlebarAppearsTransparent(true);
    ns_window.setBackgroundColor(Some(&srgb(caption)));
    let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
    ns_window.setAppearance(dark.as_deref());
}

fn srgb(color: u32) -> Retained<NSColor> {
    let channel = |shift: u32| f64::from((color >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(channel(0), channel(8), channel(16), 1.0)
}

fn ns_window(window: WindowHandle) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    let view = unsafe { window.0.cast::<NSView>().as_ref() };
    view.window()
}

fn primary_visible_rect() -> Option<ScreenRect> {
    let main_thread = MainThreadMarker::new()?;
    let screens = NSScreen::screens(main_thread);
    let primary = screens.firstObject()?;
    let desktop = Desktop::of_screens(&screens)?;
    Some(desktop.screen_rect(primary.visibleFrame()))
}

fn cocoa_frame(desktop: &Desktop, window_scale: f64, rect: ScreenRect) -> NSRect {
    let size = NSSize::new(
        f64::from(rect.width()) / window_scale,
        f64::from(rect.bottom - rect.top) / window_scale,
    );
    let top_left = desktop.cocoa_point(rect.left, rect.top);
    NSRect::new(NSPoint::new(top_left.x, top_left.y - size.height), size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::ScreenFrame;
    use crate::coords::tests::MIXED_SCALE_LAYOUTS;

    #[test]
    fn a_screen_rect_round_trips_through_a_cocoa_frame() {
        let retina = ScreenFrame {
            frame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)),
            scale: 2.0,
        };
        let desktop = Desktop::from_frames(&[retina]).expect("one screen");
        let rect = ScreenRect {
            left: 1200,
            top: 74,
            right: 1880,
            bottom: 194,
        };
        assert_eq!(desktop.screen_rect(cocoa_frame(&desktop, 2.0, rect)), rect);
    }

    #[test]
    fn a_rect_on_the_secondary_placed_from_a_primary_window_lands_on_the_secondary() {
        for layout in MIXED_SCALE_LAYOUTS {
            let desktop = layout.desktop();
            let secondary = layout.secondary.frame;
            let work_area = desktop.screen_rect(secondary);
            let frame = cocoa_frame(&desktop, layout.primary.scale, work_area);
            let top_left = NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height);
            let secondary_top_left = NSPoint::new(
                secondary.origin.x,
                secondary.origin.y + secondary.size.height,
            );
            assert_eq!(
                top_left, secondary_top_left,
                "{}: frame {frame:?}",
                layout.name
            );
        }
    }
}
