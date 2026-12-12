#[cfg(target_os = "macos")]
pub use magic_island_mac::*;
#[cfg(windows)]
pub use magic_island_win::*;

use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::{Window as WinitWindow, WindowAttributes};

#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("Magic Island runs on Windows and macOS only");

#[cfg(windows)]
pub fn window_handle(winit_window: &WinitWindow) -> Option<WindowHandle> {
    match winit_window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd)),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
pub fn window_handle(winit_window: &WinitWindow) -> Option<WindowHandle> {
    match winit_window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(WindowHandle::from_ns_view(handle.ns_view)),
        _ => None,
    }
}

#[cfg(windows)]
pub fn overlay_attributes(attributes: WindowAttributes) -> WindowAttributes {
    use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
    attributes.with_skip_taskbar(true)
}

#[cfg(target_os = "macos")]
pub fn overlay_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

#[cfg(windows)]
pub fn with_event_loop(selector: slint::BackendSelector) -> slint::BackendSelector {
    selector
}

#[cfg(target_os = "macos")]
pub fn with_event_loop(selector: slint::BackendSelector) -> slint::BackendSelector {
    use slint::winit_030::EventLoopBuilder;
    use slint::winit_030::winit::event_loop::EventLoop;
    use slint::winit_030::winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    let mut builder: EventLoopBuilder = EventLoop::with_user_event();
    builder
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_activate_ignoring_other_apps(false)
        .with_default_menu(false);
    selector.with_winit_event_loop_builder(builder)
}

#[cfg(windows)]
pub fn set_activation_policy(_policy: magic_island_shared::activation::ActivationPolicy) {}

#[cfg(windows)]
pub struct MainMenu;

#[cfg(windows)]
pub fn install_main_menu(
    _on_command: Box<dyn Fn(magic_island_shared::menu::MenuCommand)>,
) -> Option<MainMenu> {
    None
}
