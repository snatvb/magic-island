use agent_island_win::{
    PhysicalSize, WindowHandle, make_non_activating, move_to_top_center_of_primary_monitor,
};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;

use crate::IslandWindow;

const TOP_MARGIN: f64 = 8.0;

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
        let scale = winit_window.scale_factor();
        let logical = island.window().size().to_logical(scale as f32);
        let size = PhysicalSize {
            width: (f64::from(logical.width) * scale).round() as i32,
            height: (f64::from(logical.height) * scale).round() as i32,
        };
        make_non_activating(handle);
        let _ = move_to_top_center_of_primary_monitor(
            handle,
            size,
            (TOP_MARGIN * scale).round() as i32,
        );
    })?;
    Ok(())
}

fn win32_handle(winit_window: &WinitWindow) -> Option<WindowHandle> {
    match winit_window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd)),
        _ => None,
    }
}
