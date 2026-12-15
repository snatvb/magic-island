use super::fixtures::*;
use super::*;
use magic_island_motion::{LogicalSize, frame_size};
use magic_island_shared::screen::{PhysicalSize, anchored_rect};

mod anchors;
mod ctrl_click;
mod drag;
mod dropped;
mod rects;

const THRESHOLD: i32 = 32;

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
    ScreenRect {
        left,
        top,
        right,
        bottom,
    }
}

fn collapsed(x: f32, y: f32, width: f32, height: f32) -> CollapsedRect {
    CollapsedRect {
        x,
        y,
        width,
        height,
    }
}
