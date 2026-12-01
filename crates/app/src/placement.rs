use agent_island_win::{
    HorizontalAnchor, PhysicalSize, VerticalAnchor, WindowHandle, anchored_rect,
    make_non_activating, primary_top_center_anchor, primary_work_area, set_window_rect,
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
        make_non_activating(handle);
        place_at_anchor(&island, &winit_window, handle);
    })?;
    Ok(())
}

pub fn fit_to_content(island: &IslandWindow) {
    let _ = island.window().with_winit_window(|winit_window| {
        if let Some(handle) = win32_handle(winit_window) {
            place_at_anchor(island, winit_window, handle);
        }
    });
}

fn place_at_anchor(island: &IslandWindow, winit_window: &WinitWindow, handle: WindowHandle) {
    let scale = winit_window.scale_factor();
    let size = PhysicalSize {
        width: (f64::from(island.get_content_width()) * scale).round() as i32,
        height: (f64::from(island.get_content_height()) * scale).round() as i32,
    };
    let rect = anchored_rect(
        primary_top_center_anchor((TOP_MARGIN * scale).round() as i32),
        size,
        HorizontalAnchor::Center,
        VerticalAnchor::Top,
        primary_work_area(),
    );
    let _ = set_window_rect(handle, rect);
}

fn win32_handle(winit_window: &WinitWindow) -> Option<WindowHandle> {
    match winit_window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd)),
        _ => None,
    }
}
