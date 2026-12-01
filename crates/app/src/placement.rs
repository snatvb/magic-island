use agent_island_win::{
    PhysicalSize, WindowHandle, make_non_activating, move_to_top_center_of_primary_monitor,
};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;

use crate::IslandWindow;

const TOP_MARGIN: f64 = 8.0;
const PILL_HEIGHT: f64 = 36.0;

pub fn place_once_created(island: &IslandWindow) -> Result<(), slint::EventLoopError> {
    let island = island.as_weak();
    slint::spawn_local(async move {
        let Some(island) = island.upgrade() else {
            return;
        };
        let Ok(winit_window) = island.window().winit_window().await else {
            return;
        };
        let Some(handle) = win32_handle(&winit_window) else {
            return;
        };
        make_non_activating(handle);
        place_at_top_center(&island, &winit_window, handle);
    })?;
    Ok(())
}

pub fn fit_width_keeping_center(island: &IslandWindow) {
    let _ = island.window().with_winit_window(|winit_window| {
        if let Some(handle) = win32_handle(winit_window) {
            place_at_top_center(island, winit_window, handle);
        }
    });
}

fn place_at_top_center(island: &IslandWindow, winit_window: &WinitWindow, handle: WindowHandle) {
    let scale = winit_window.scale_factor();
    let size = PhysicalSize {
        width: (f64::from(island.get_content_width()) * scale).round() as i32,
        height: (PILL_HEIGHT * scale).round() as i32,
    };
    let _ =
        move_to_top_center_of_primary_monitor(handle, size, (TOP_MARGIN * scale).round() as i32);
}

fn win32_handle(winit_window: &WinitWindow) -> Option<WindowHandle> {
    match winit_window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd)),
        _ => None,
    }
}
