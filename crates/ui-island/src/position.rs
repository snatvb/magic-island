use magic_island_motion::hover::CollapsedRect;
use magic_island_settings::{Anchor, Placement, Position};
use magic_island_shared::screen::{
    HorizontalAnchor, ScreenRect, Spot, VerticalAnchor, free_spot, nearest_snap,
};

use magic_island_ui_kit::platform::Monitor;

#[cfg(test)]
mod fixtures;
mod resolve;
pub use resolve::*;

pub fn anchor_alignment(anchor: Anchor) -> (HorizontalAnchor, VerticalAnchor) {
    match anchor {
        Anchor::TopLeft => (HorizontalAnchor::Left, VerticalAnchor::Top),
        Anchor::TopCenter => (HorizontalAnchor::Center, VerticalAnchor::Top),
        Anchor::TopRight => (HorizontalAnchor::Right, VerticalAnchor::Top),
        Anchor::BottomLeft => (HorizontalAnchor::Left, VerticalAnchor::Bottom),
        Anchor::BottomCenter => (HorizontalAnchor::Center, VerticalAnchor::Bottom),
        Anchor::BottomRight => (HorizontalAnchor::Right, VerticalAnchor::Bottom),
    }
}

pub fn horizontal_align(horizontal: HorizontalAnchor) -> f32 {
    match horizontal {
        HorizontalAnchor::Left => 0.0,
        HorizontalAnchor::Center => 0.5,
        HorizontalAnchor::Right => 1.0,
    }
}

pub fn vertical_align(vertical: VerticalAnchor) -> f32 {
    match vertical {
        VerticalAnchor::Top => 0.0,
        VerticalAnchor::Bottom => 1.0,
    }
}

pub fn anchor_for(horizontal: HorizontalAnchor, vertical: VerticalAnchor) -> Anchor {
    match (horizontal, vertical) {
        (HorizontalAnchor::Left, VerticalAnchor::Top) => Anchor::TopLeft,
        (HorizontalAnchor::Center, VerticalAnchor::Top) => Anchor::TopCenter,
        (HorizontalAnchor::Right, VerticalAnchor::Top) => Anchor::TopRight,
        (HorizontalAnchor::Left, VerticalAnchor::Bottom) => Anchor::BottomLeft,
        (HorizontalAnchor::Center, VerticalAnchor::Bottom) => Anchor::BottomCenter,
        (HorizontalAnchor::Right, VerticalAnchor::Bottom) => Anchor::BottomRight,
    }
}

pub fn island_screen_rect(
    window_origin: (i32, i32),
    collapsed: CollapsedRect,
    scale: f64,
) -> ScreenRect {
    let left = window_origin.0 + (f64::from(collapsed.x) * scale).round() as i32;
    let top = window_origin.1 + (f64::from(collapsed.y) * scale).round() as i32;
    let width = (f64::from(collapsed.width) * scale).round() as i32;
    let height = (f64::from(collapsed.height) * scale).round() as i32;
    ScreenRect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

pub fn dragged_origin(
    start_cursor: (i32, i32),
    start_origin: (i32, i32),
    cursor: (i32, i32),
) -> (i32, i32) {
    (
        start_origin.0 + (cursor.0 - start_cursor.0),
        start_origin.1 + (cursor.1 - start_cursor.1),
    )
}

pub fn dropped(
    island: ScreenRect,
    monitor: &Monitor,
    margin: i32,
    threshold: i32,
    moved: Spot,
) -> (Spot, Position) {
    let (spot, placement) = match nearest_snap(island, monitor.work_area, margin, threshold) {
        Some(snap) => (
            snap,
            Placement::Snapped {
                anchor: anchor_for(snap.horizontal, snap.vertical),
            },
        ),
        None => {
            let free = free_spot(island, monitor.work_area);
            let spot = if free.horizontal == moved.horizontal && free.vertical == moved.vertical {
                moved
            } else {
                free
            };
            (
                spot,
                Placement::Free {
                    x: spot.x - monitor.work_area.left,
                    y: spot.y - monitor.work_area.top,
                },
            )
        }
    };
    (
        spot,
        Position {
            monitor: Some(monitor.name.clone()),
            placement,
        },
    )
}

#[cfg(test)]
mod tests;
