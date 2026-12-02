use std::cell::Cell;
use std::rc::Rc;

use agent_island_core::motion::{LogicalSize, frame_size};
use agent_island_core::settings::Position;
use agent_island_win::{
    HorizontalAnchor, PhysicalSize, ScreenRect, Spot, VerticalAnchor, WindowHandle, anchored_rect,
    colorref, make_layered, make_non_activating, monitors, paint_title_bar, primary_work_area,
    set_click_through, set_window_rect, snap_spot,
};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;

use crate::IslandWindow;
use crate::position::{Resolved, horizontal_align, resolve, vertical_align};

pub const SNAP_MARGIN: f64 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub handle: WindowHandle,
    pub scale: f64,
    pub frame: LogicalSize,
    pub spot: Spot,
    pub work_area: ScreenRect,
}

pub fn place_once_created(
    island: &IslandWindow,
    position: Position,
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
        let resolved = resolve_position(&position, scale);
        island.set_h_align(horizontal_align(resolved.spot.horizontal));
        island.set_v_align(vertical_align(resolved.spot.vertical));
        place_frame(handle, scale, frame, resolved);
        placed.set(Some(Placed {
            handle,
            scale,
            frame,
            spot: resolved.spot,
            work_area: resolved.work_area,
        }));
    })?;
    Ok(())
}

pub fn place_at(
    island: &IslandWindow,
    placed: &Cell<Option<Placed>>,
    spot: Spot,
    work_area: ScreenRect,
    scale: f64,
) {
    let Some(previous) = placed.get() else {
        return;
    };
    island.set_h_align(horizontal_align(spot.horizontal));
    island.set_v_align(vertical_align(spot.vertical));
    place_frame(
        previous.handle,
        scale,
        previous.frame,
        Resolved { spot, work_area },
    );
    placed.set(Some(Placed {
        handle: previous.handle,
        scale,
        frame: previous.frame,
        spot,
        work_area,
    }));
}

pub fn grow_frame(island: &IslandWindow, placed: &Cell<Option<Placed>>) {
    let Some(previous) = placed.get() else {
        return;
    };
    let frame = frame_of(island, Some(previous.frame));
    if frame == previous.frame {
        return;
    }
    let position = Resolved {
        spot: previous.spot,
        work_area: previous.work_area,
    };
    place_frame(previous.handle, previous.scale, frame, position);
    placed.set(Some(Placed {
        handle: previous.handle,
        scale: previous.scale,
        frame,
        spot: previous.spot,
        work_area: previous.work_area,
    }));
}

pub fn replace_from_settings(
    island: &IslandWindow,
    placed: &Cell<Option<Placed>>,
    position: &Position,
    scale: f64,
) {
    let Some(previous) = placed.get() else {
        return;
    };
    let resolved = resolve_position(position, scale);
    island.set_h_align(horizontal_align(resolved.spot.horizontal));
    island.set_v_align(vertical_align(resolved.spot.vertical));
    place_frame(previous.handle, scale, previous.frame, resolved);
    placed.set(Some(Placed {
        handle: previous.handle,
        scale,
        frame: previous.frame,
        spot: resolved.spot,
        work_area: resolved.work_area,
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

fn resolve_position(position: &Position, scale: f64) -> Resolved {
    let margin = (SNAP_MARGIN * scale).round() as i32;
    resolve(position, &monitors(), margin).unwrap_or_else(|| {
        let work_area = primary_work_area();
        let spot = snap_spot(
            HorizontalAnchor::Center,
            VerticalAnchor::Top,
            work_area,
            margin,
        );
        Resolved { spot, work_area }
    })
}

fn place_frame(handle: WindowHandle, scale: f64, frame: LogicalSize, position: Resolved) {
    let size = PhysicalSize {
        width: (f64::from(frame.width) * scale).round() as i32,
        height: (f64::from(frame.height) * scale).round() as i32,
    };
    let spot = position.spot;
    let anchor = ScreenRect {
        left: spot.x,
        top: spot.y,
        right: spot.x,
        bottom: spot.y,
    };
    let rect = anchored_rect(
        anchor,
        size,
        spot.horizontal,
        spot.vertical,
        position.work_area,
    );
    let _ = set_window_rect(handle, rect);
}

pub fn paint_title_bar_once_created<C: ComponentHandle + 'static>(
    component: &C,
    caption: slint::Color,
    text: slint::Color,
    border: slint::Color,
) {
    let weak = component.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(component) = weak.upgrade() else {
            return;
        };
        let Ok(winit_window) = component.window().winit_window().await else {
            return;
        };
        if let Some(handle) = win32_handle(&winit_window) {
            paint_title_bar(handle, rgb(caption), rgb(text), rgb(border));
        }
    });
}

fn rgb(color: slint::Color) -> u32 {
    colorref(color.red(), color.green(), color.blue())
}

fn win32_handle(winit_window: &WinitWindow) -> Option<WindowHandle> {
    match winit_window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(WindowHandle::from_raw(handle.hwnd)),
        _ => None,
    }
}
