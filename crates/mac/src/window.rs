mod panel;

use std::ffi::c_void;
use std::io;
use std::ptr::NonNull;

use magic_island_core::screen::ScreenRect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSColor,
    NSFloatingWindowLevel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSRect, NSSize};

use crate::coords::Desktop;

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
    ns_window.setLevel(NSFloatingWindowLevel);
    ns_window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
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
    let rect = desktop_of(&ns_window)?.screen_rect(ns_window.frame());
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
    let desktop = desktop_of(&ns_window).ok_or_else(unreachable)?;
    ns_window.setFrame_display(cocoa_frame(desktop, rect), true);
    Ok(())
}

pub fn move_window(window: WindowHandle, x: i32, y: i32) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    let Some(desktop) = desktop_of(&ns_window) else {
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

fn desktop_of(ns_window: &NSWindow) -> Option<Desktop> {
    Desktop::current(ns_window.backingScaleFactor())
}

fn primary_visible_rect() -> Option<ScreenRect> {
    let main_thread = MainThreadMarker::new()?;
    let primary = NSScreen::screens(main_thread).firstObject()?;
    let desktop = Desktop::current(primary.backingScaleFactor())?;
    Some(desktop.screen_rect(primary.visibleFrame()))
}

fn cocoa_frame(desktop: Desktop, rect: ScreenRect) -> NSRect {
    let size = NSSize::new(
        f64::from(rect.width()) / desktop.scale,
        f64::from(rect.bottom - rect.top) / desktop.scale,
    );
    NSRect::new(desktop.cocoa_point(rect.left, rect.bottom), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_rect_round_trips_through_a_cocoa_frame() {
        let desktop = Desktop {
            primary_height_points: 900.0,
            scale: 2.0,
        };
        let rect = ScreenRect {
            left: 1200,
            top: 74,
            right: 1880,
            bottom: 194,
        };
        assert_eq!(desktop.screen_rect(cocoa_frame(desktop, rect)), rect);
    }
}
