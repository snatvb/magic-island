use std::cell::Cell;
use std::rc::Rc;

use agent_island_core::motion::{LogicalSize, frame_size};
use agent_island_win::{
    HorizontalAnchor, PhysicalSize, VerticalAnchor, WindowHandle, anchored_rect, make_layered,
    make_non_activating, primary_top_center_anchor, primary_work_area, set_click_through,
    set_window_rect,
};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;

use crate::IslandWindow;

const TOP_MARGIN: f64 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub handle: WindowHandle,
    pub scale: f64,
    pub frame: LogicalSize,
}

pub fn place_once_created(
    island: &IslandWindow,
    placed: Rc<Cell<Option<Placed>>>,
) -> Result<(), slint::EventLoopError> {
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
        make_layered(handle);
        set_click_through(handle, true);
        let scale = winit_window.scale_factor();
        let frame = frame_of(&island, None);
        place_frame(handle, scale, frame);
        placed.set(Some(Placed {
            handle,
            scale,
            frame,
        }));
    })?;
    Ok(())
}

pub fn grow_frame(island: &IslandWindow, placed: &Cell<Option<Placed>>) {
    let Some(previous) = placed.get() else {
        return;
    };
    let frame = frame_of(island, Some(previous.frame));
    if frame == previous.frame {
        return;
    }
    place_frame(previous.handle, previous.scale, frame);
    placed.set(Some(Placed {
        handle: previous.handle,
        scale: previous.scale,
        frame,
    }));
}

fn frame_of(island: &IslandWindow, previous: Option<LogicalSize>) -> LogicalSize {
    frame_size(
        island.get_collapsed_height(),
        LogicalSize {
            width: island.get_expanded_width(),
            height: island.get_expanded_height(),
        },
        previous,
    )
}

fn place_frame(handle: WindowHandle, scale: f64, frame: LogicalSize) {
    let size = PhysicalSize {
        width: (f64::from(frame.width) * scale).round() as i32,
        height: (f64::from(frame.height) * scale).round() as i32,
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
