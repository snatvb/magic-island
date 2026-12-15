use super::*;

const COLLAPSED_HEIGHT: f32 = 36.0;
const EXPANDED_WIDTH: f32 = 380.0;
const PANEL_THREE_ROWS: f32 = 188.0;

fn frame() -> LogicalSize {
    frame_size(
        COLLAPSED_HEIGHT,
        LogicalSize {
            width: EXPANDED_WIDTH,
            height: PANEL_THREE_ROWS,
        },
        None,
    )
}

fn frame_on_screen(
    spot: Spot,
    work_area: ScreenRect,
    frame: LogicalSize,
    scale: f64,
) -> ScreenRect {
    let size = PhysicalSize {
        width: (f64::from(frame.width) * scale).round() as i32,
        height: (f64::from(frame.height) * scale).round() as i32,
    };
    let anchor = rect(spot.x, spot.y, spot.x, spot.y);
    anchored_rect(anchor, size, spot.horizontal, spot.vertical, work_area)
}

fn collapsed_island_on_screen(
    spot: Spot,
    work_area: ScreenRect,
    frame: LogicalSize,
    collapsed_width: f32,
    scale: f64,
) -> ScreenRect {
    let frame_rect = frame_on_screen(spot, work_area, frame, scale);
    let root_width = (frame_rect.right - frame_rect.left) as f32 / scale as f32;
    let root_height = (frame_rect.bottom - frame_rect.top) as f32 / scale as f32;
    let collapsed = CollapsedRect {
        x: (root_width - collapsed_width) * horizontal_align(spot.horizontal),
        y: (root_height - COLLAPSED_HEIGHT) * vertical_align(spot.vertical),
        width: collapsed_width,
        height: COLLAPSED_HEIGHT,
    };
    island_screen_rect((frame_rect.left, frame_rect.top), collapsed, scale)
}

fn ctrl_click_without_moving(
    position: &Position,
    monitors: &[Monitor],
    collapsed_width: f32,
    scale: f64,
) -> Position {
    let margin = (8.0 * scale).round() as i32;
    let threshold = (32.0 * scale).round() as i32;
    let resolved = resolve(position, monitors, margin, false).expect("a monitor");
    let collapsed = collapsed_island_on_screen(
        resolved.spot,
        resolved.work_area,
        frame(),
        collapsed_width,
        scale,
    );
    let target = monitors
        .iter()
        .find(|candidate| candidate.work_area == resolved.work_area)
        .expect("the monitor of the spot");
    dropped(collapsed, target, margin, threshold, resolved.spot).1
}

#[test]
fn a_ctrl_click_without_moving_never_shifts_a_free_position() {
    let screen = monitor("\\\\.\\DISPLAY1", work(0, 0, 1920, 1040), true);
    let monitors = [screen.clone()];
    let mut drifted = Vec::new();
    for scale in [1.0, 1.25, 1.5, 1.75] {
        for collapsed_width in [146.0_f32, 181.5, 219.0] {
            for (x, y) in [(900, 300), (1500, 300), (900, 800), (300, 800)] {
                let start = position(Some("\\\\.\\DISPLAY1"), Placement::Free { x, y });
                let mut current = start.clone();
                for _ in 0..10 {
                    current =
                        ctrl_click_without_moving(&current, &monitors, collapsed_width, scale);
                }
                if current != start {
                    drifted.push(format!(
                        "scale {scale} collapsed {collapsed_width}: {:?} -> {:?}",
                        start.placement, current.placement
                    ));
                }
            }
        }
    }
    assert!(
        drifted.is_empty(),
        "{} of 48 free positions move after 10 Ctrl+clicks without moving the mouse:\n{}",
        drifted.len(),
        drifted.join("\n")
    );
}
