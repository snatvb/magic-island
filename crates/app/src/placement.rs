use std::cell::Cell;
use std::rc::Rc;

use magic_island_core::motion::{LogicalSize, frame_size};
use magic_island_core::screen::{
    HorizontalAnchor, PhysicalSize, ScreenRect, Spot, VerticalAnchor, anchored_rect, snap_spot,
};
use magic_island_core::settings::{Position, Settings};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use crate::IslandWindow;
use crate::island_size;
use crate::platform::{
    HAS_MENU_BAR, WindowHandle, colorref, make_layered, make_non_activating, monitors,
    paint_title_bar, primary_work_area, set_click_through, set_over_menu_bar, set_window_rect,
    window_handle,
};
use crate::position::{Resolved, TopEdge, horizontal_align, resolve, vertical_align};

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
    settings: Settings,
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
        let Some(handle) = window_handle(&winit_window) else {
            return;
        };
        make_non_activating(handle);
        make_layered(handle);
        set_click_through(handle, true);
        let Some(scale) = island_size::apply(&island, &settings) else {
            return;
        };
        let frame = frame_of(&island, None);
        let resolved = resolve_position(&settings.position, scale);
        island.set_h_align(horizontal_align(resolved.spot.horizontal));
        island.set_v_align(vertical_align(resolved.spot.vertical));
        place_resolved(&island, handle, scale, frame, resolved);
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
    apply_top_edge(island, previous.handle, scale, None);
    place_frame(previous.handle, scale, previous.frame, spot, work_area);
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
    place_frame(
        previous.handle,
        previous.scale,
        frame,
        previous.spot,
        previous.work_area,
    );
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
    place_resolved(island, previous.handle, scale, previous.frame, resolved);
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
    resolve(position, &monitors(), margin, HAS_MENU_BAR).unwrap_or_else(|| {
        let work_area = primary_work_area();
        let spot = snap_spot(
            HorizontalAnchor::Center,
            VerticalAnchor::Top,
            work_area,
            margin,
        );
        Resolved {
            spot,
            work_area,
            top_edge: None,
        }
    })
}

fn place_resolved(
    island: &IslandWindow,
    handle: WindowHandle,
    scale: f64,
    frame: LogicalSize,
    resolved: Resolved,
) {
    apply_top_edge(island, handle, scale, resolved.top_edge);
    place_frame(handle, scale, frame, resolved.spot, resolved.work_area);
}

fn apply_top_edge(
    island: &IslandWindow,
    handle: WindowHandle,
    scale: f64,
    top_edge: Option<TopEdge>,
) {
    let over_menu_bar = top_edge.is_some();
    set_over_menu_bar(handle, over_menu_bar);
    island.set_top_edge(over_menu_bar);
    let gap = top_edge
        .and_then(|edge| edge.camera)
        .map_or(0.0, |camera| notch_gap(camera, scale));
    island.set_notch_gap(gap);
}

fn notch_gap(camera: ScreenRect, scale: f64) -> f32 {
    (f64::from(camera.width()) / scale) as f32
}

fn place_frame(
    handle: WindowHandle,
    scale: f64,
    frame: LogicalSize,
    spot: Spot,
    work_area: ScreenRect,
) {
    let size = PhysicalSize {
        width: (f64::from(frame.width) * scale).round() as i32,
        height: (f64::from(frame.height) * scale).round() as i32,
    };
    let anchor = ScreenRect {
        left: spot.x,
        top: spot.y,
        right: spot.x,
        bottom: spot.y,
    };
    let rect = anchored_rect(anchor, size, spot.horizontal, spot.vertical, work_area);
    let _ = set_window_rect(handle, rect);
}

pub fn show_in_front<C: ComponentHandle + 'static>(component: &C) {
    let _ = component.window().show();
    let weak = component.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(component) = weak.upgrade() else {
            return;
        };
        let Ok(winit_window) = component.window().winit_window().await else {
            return;
        };
        winit_window.focus_window();
    });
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
        if let Some(handle) = window_handle(&winit_window) {
            paint_title_bar(handle, rgb(caption), rgb(text), rgb(border));
        }
    });
}

fn rgb(color: slint::Color) -> u32 {
    colorref(color.red(), color.green(), color.blue())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_platform::island_in_bundled_font;

    #[test]
    fn the_notch_gap_is_the_camera_width_in_island_px() {
        let camera = ScreenRect {
            left: 1542,
            top: 0,
            right: 1912,
            bottom: 64,
        };
        for (scale, expected_px) in [(2.0, 185.0), (66.0 / 36.0, 370.0 * 36.0 / 66.0)] {
            assert_eq!(
                notch_gap(camera, scale),
                expected_px as f32,
                "scale {scale}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    fn dummy_handle() -> WindowHandle {
        WindowHandle::from_ns_view(std::ptr::NonNull::dangling())
    }

    #[cfg(windows)]
    fn dummy_handle() -> WindowHandle {
        WindowHandle::from_raw(std::num::NonZeroIsize::MIN)
    }

    #[test]
    fn place_at_drops_the_flat_top_and_the_gap() {
        let island = island_in_bundled_font();
        island.set_top_edge(true);
        island.set_notch_gap(185.0);
        let spot = Spot {
            x: 500,
            y: 100,
            horizontal: HorizontalAnchor::Center,
            vertical: VerticalAnchor::Top,
        };
        let work_area = ScreenRect {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 1000,
        };
        let placed = Cell::new(Some(Placed {
            handle: dummy_handle(),
            scale: 2.0,
            frame: LogicalSize {
                width: 300.0,
                height: 100.0,
            },
            spot,
            work_area,
        }));
        place_at(&island, &placed, spot, work_area, 2.0);
        assert!(!island.get_top_edge());
        assert_eq!(island.get_notch_gap(), 0.0);
    }
}
