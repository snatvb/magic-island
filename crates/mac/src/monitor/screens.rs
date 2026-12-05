use std::ptr::NonNull;

use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CFRetained, CFUUID};
use objc2_core_graphics::CGDirectDisplayID;
use objc2_foundation::{NSNumber, NSString};

use super::Monitor;
use super::camera::camera_housing;
use crate::coords::Desktop;

#[link(name = "ColorSync", kind = "framework")]
unsafe extern "C-unwind" {
    fn CGDisplayCreateUUIDFromDisplayID(display: CGDirectDisplayID) -> Option<NonNull<CFUUID>>;
}

pub fn all() -> Vec<Monitor> {
    let Some(main_thread) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let screens = NSScreen::screens(main_thread);
    let Some(desktop) = Desktop::of_screens(&screens) else {
        return Vec::new();
    };
    screens
        .iter()
        .enumerate()
        .map(|(index, screen)| screen_facts(&screen, index == 0, &desktop))
        .collect()
}

fn screen_facts(screen: &NSScreen, primary: bool, desktop: &Desktop) -> Monitor {
    let frame = screen.frame();
    let camera = camera_housing(
        frame,
        screen.safeAreaInsets().top,
        screen.auxiliaryTopLeftArea(),
        screen.auxiliaryTopRightArea(),
    );
    Monitor {
        name: display_name(screen),
        frame: desktop.screen_rect(frame),
        work_area: desktop.screen_rect(screen.visibleFrame()),
        camera: camera.map(|camera| desktop.screen_rect(camera)),
        primary,
    }
}

fn display_name(screen: &NSScreen) -> String {
    display_uuid(screen).unwrap_or_else(|| screen.localizedName().to_string())
}

fn display_uuid(screen: &NSScreen) -> Option<String> {
    let display = screen_number(screen)?;
    let uuid = unsafe { CGDisplayCreateUUIDFromDisplayID(display) }?;
    let uuid = unsafe { CFRetained::from_raw(uuid) };
    CFUUID::new_string(None, Some(&uuid)).map(|text| text.to_string())
}

fn screen_number(screen: &NSScreen) -> Option<CGDirectDisplayID> {
    let description = screen.deviceDescription();
    let number = description.objectForKey(&NSString::from_str("NSScreenNumber"))?;
    let number = number.downcast::<NSNumber>().ok()?;
    Some(number.unsignedIntValue())
}
