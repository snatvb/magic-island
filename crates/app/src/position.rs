use magic_island_core::hover::CollapsedRect;
use magic_island_core::screen::{
    HorizontalAnchor, ScreenRect, Spot, VerticalAnchor, free_spot, nearest_snap, snap_spot,
    spot_from_point,
};
use magic_island_core::settings::{Anchor, Placement, Position};

use crate::platform::Monitor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub spot: Spot,
    pub work_area: ScreenRect,
}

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

pub fn resolve(position: &Position, monitors: &[Monitor], margin: i32) -> Option<Resolved> {
    let primary = primary_monitor(monitors)?;
    let (monitor, apply_placement) = match position.monitor.as_deref() {
        None => (primary, true),
        Some(name) => match monitors.iter().find(|monitor| monitor.name == name) {
            Some(monitor) => (monitor, true),
            None => (primary, false),
        },
    };
    let work_area = monitor.work_area;
    let spot = if apply_placement {
        placement_spot(&position.placement, work_area, margin)
    } else {
        snap_spot(
            HorizontalAnchor::Center,
            VerticalAnchor::Top,
            work_area,
            margin,
        )
    };
    Some(Resolved { spot, work_area })
}

fn placement_spot(placement: &Placement, work_area: ScreenRect, margin: i32) -> Spot {
    match placement {
        Placement::Snapped { anchor } => {
            let (horizontal, vertical) = anchor_alignment(*anchor);
            snap_spot(horizontal, vertical, work_area, margin)
        }
        Placement::Free { x, y } => {
            spot_from_point(work_area.left + x, work_area.top + y, work_area)
        }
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

fn primary_monitor(monitors: &[Monitor]) -> Option<&Monitor> {
    monitors
        .iter()
        .find(|monitor| monitor.primary)
        .or_else(|| monitors.first())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_core::motion::{LogicalSize, frame_size};
    use magic_island_core::screen::{PhysicalSize, anchored_rect};

    const MARGIN: i32 = 8;
    const THRESHOLD: i32 = 32;

    fn work(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn monitor(name: &str, area: ScreenRect, primary: bool) -> Monitor {
        Monitor {
            name: name.to_string(),
            work_area: area,
            primary,
        }
    }

    fn first() -> Monitor {
        monitor("\\\\.\\DISPLAY1", work(0, 0, 1920, 1040), true)
    }

    fn second() -> Monitor {
        monitor("\\\\.\\DISPLAY2", work(1920, 0, 4480, 1400), false)
    }

    fn spot(x: i32, y: i32, horizontal: HorizontalAnchor, vertical: VerticalAnchor) -> Spot {
        Spot {
            x,
            y,
            horizontal,
            vertical,
        }
    }

    fn position(monitor: Option<&str>, placement: Placement) -> Position {
        Position {
            monitor: monitor.map(str::to_string),
            placement,
        }
    }

    fn snapped(anchor: Anchor) -> Placement {
        Placement::Snapped { anchor }
    }

    fn resolved(spot: Spot, work_area: ScreenRect) -> Resolved {
        Resolved { spot, work_area }
    }

    #[test]
    fn anchor_alignment_maps_top_left() {
        assert_eq!(
            anchor_alignment(Anchor::TopLeft),
            (HorizontalAnchor::Left, VerticalAnchor::Top)
        );
    }

    #[test]
    fn anchor_alignment_maps_top_center() {
        assert_eq!(
            anchor_alignment(Anchor::TopCenter),
            (HorizontalAnchor::Center, VerticalAnchor::Top)
        );
    }

    #[test]
    fn anchor_alignment_maps_top_right() {
        assert_eq!(
            anchor_alignment(Anchor::TopRight),
            (HorizontalAnchor::Right, VerticalAnchor::Top)
        );
    }

    #[test]
    fn anchor_alignment_maps_bottom_left() {
        assert_eq!(
            anchor_alignment(Anchor::BottomLeft),
            (HorizontalAnchor::Left, VerticalAnchor::Bottom)
        );
    }

    #[test]
    fn anchor_alignment_maps_bottom_center() {
        assert_eq!(
            anchor_alignment(Anchor::BottomCenter),
            (HorizontalAnchor::Center, VerticalAnchor::Bottom)
        );
    }

    #[test]
    fn anchor_alignment_maps_bottom_right() {
        assert_eq!(
            anchor_alignment(Anchor::BottomRight),
            (HorizontalAnchor::Right, VerticalAnchor::Bottom)
        );
    }

    #[test]
    fn horizontal_align_left_is_zero() {
        assert_eq!(horizontal_align(HorizontalAnchor::Left), 0.0);
    }

    #[test]
    fn horizontal_align_center_is_one_half() {
        assert_eq!(horizontal_align(HorizontalAnchor::Center), 0.5);
    }

    #[test]
    fn horizontal_align_right_is_one() {
        assert_eq!(horizontal_align(HorizontalAnchor::Right), 1.0);
    }

    #[test]
    fn vertical_align_top_is_zero() {
        assert_eq!(vertical_align(VerticalAnchor::Top), 0.0);
    }

    #[test]
    fn vertical_align_bottom_is_one() {
        assert_eq!(vertical_align(VerticalAnchor::Bottom), 1.0);
    }

    #[test]
    fn an_unnamed_monitor_resolves_on_the_primary_with_the_placement() {
        let position = position(None, snapped(Anchor::TopCenter));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                first().work_area
            ))
        );
    }

    #[test]
    fn a_named_monitor_snaps_on_its_own_work_area() {
        let position = position(Some("\\\\.\\DISPLAY2"), snapped(Anchor::BottomRight));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(4472, 1392, HorizontalAnchor::Right, VerticalAnchor::Bottom),
                second().work_area
            ))
        );
    }

    #[test]
    fn a_named_monitor_places_a_free_point_relative_to_its_work_area() {
        let position = position(Some("\\\\.\\DISPLAY2"), Placement::Free { x: 100, y: 600 });
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(2020, 600, HorizontalAnchor::Left, VerticalAnchor::Top),
                second().work_area
            ))
        );
    }

    #[test]
    fn a_free_point_on_the_primary_keeps_its_edges() {
        let position = position(None, Placement::Free { x: 1500, y: 900 });
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(1500, 900, HorizontalAnchor::Right, VerticalAnchor::Bottom),
                first().work_area
            ))
        );
    }

    #[test]
    fn an_unplugged_monitor_falls_back_to_the_primary_top_center() {
        let position = position(Some("\\\\.\\DISPLAY3"), snapped(Anchor::BottomLeft));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                first().work_area
            ))
        );
    }

    #[test]
    fn an_unplugged_monitor_ignores_a_free_placement() {
        let position = position(Some("\\\\.\\DISPLAY3"), Placement::Free { x: 5, y: 5 });
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                first().work_area
            ))
        );
    }

    #[test]
    fn a_monitor_name_must_match_exactly() {
        let position = position(Some("\\\\.\\display2"), snapped(Anchor::TopLeft));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                first().work_area
            ))
        );
    }

    #[test]
    fn the_primary_is_found_by_flag_not_by_order() {
        let position = position(None, snapped(Anchor::TopLeft));
        assert_eq!(
            resolve(&position, &[second(), first()], MARGIN),
            Some(resolved(
                spot(8, 8, HorizontalAnchor::Left, VerticalAnchor::Top),
                first().work_area
            ))
        );
    }

    #[test]
    fn the_first_monitor_is_used_when_none_is_primary() {
        let position = position(None, snapped(Anchor::TopCenter));
        assert_eq!(
            resolve(&position, &[second()], MARGIN),
            Some(resolved(
                spot(3200, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                second().work_area
            ))
        );
    }

    #[test]
    fn no_monitors_resolves_to_none() {
        let position = position(None, snapped(Anchor::TopCenter));
        assert_eq!(resolve(&position, &[], MARGIN), None);
    }

    #[test]
    fn the_named_primary_snaps_where_the_placement_says() {
        let position = position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::BottomCenter));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(960, 1032, HorizontalAnchor::Center, VerticalAnchor::Bottom),
                first().work_area
            ))
        );
    }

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

    #[test]
    fn anchor_for_maps_left_top() {
        assert_eq!(
            anchor_for(HorizontalAnchor::Left, VerticalAnchor::Top),
            Anchor::TopLeft
        );
    }

    #[test]
    fn anchor_for_maps_center_top() {
        assert_eq!(
            anchor_for(HorizontalAnchor::Center, VerticalAnchor::Top),
            Anchor::TopCenter
        );
    }

    #[test]
    fn anchor_for_maps_right_top() {
        assert_eq!(
            anchor_for(HorizontalAnchor::Right, VerticalAnchor::Top),
            Anchor::TopRight
        );
    }

    #[test]
    fn anchor_for_maps_left_bottom() {
        assert_eq!(
            anchor_for(HorizontalAnchor::Left, VerticalAnchor::Bottom),
            Anchor::BottomLeft
        );
    }

    #[test]
    fn anchor_for_maps_center_bottom() {
        assert_eq!(
            anchor_for(HorizontalAnchor::Center, VerticalAnchor::Bottom),
            Anchor::BottomCenter
        );
    }

    #[test]
    fn anchor_for_maps_right_bottom() {
        assert_eq!(
            anchor_for(HorizontalAnchor::Right, VerticalAnchor::Bottom),
            Anchor::BottomRight
        );
    }

    #[test]
    fn anchor_for_inverts_anchor_alignment() {
        let anchors = [
            Anchor::TopLeft,
            Anchor::TopCenter,
            Anchor::TopRight,
            Anchor::BottomLeft,
            Anchor::BottomCenter,
            Anchor::BottomRight,
        ];
        for anchor in anchors {
            let (horizontal, vertical) = anchor_alignment(anchor);
            assert_eq!(anchor_for(horizontal, vertical), anchor);
        }
    }

    #[test]
    fn island_screen_rect_follows_the_window_origin() {
        assert_eq!(
            island_screen_rect((1707, 8), collapsed(140.0, 0.0, 146.0, 36.0), 1.0),
            rect(1847, 8, 1993, 44)
        );
    }

    #[test]
    fn island_screen_rect_scales_and_rounds_half_away_from_zero() {
        assert_eq!(
            island_screen_rect((0, 0), collapsed(10.4, 0.0, 100.0, 36.0), 1.5),
            rect(16, 0, 166, 54)
        );
    }

    #[test]
    fn island_screen_rect_rounds_on_a_negative_side_monitor() {
        assert_eq!(
            island_screen_rect((-1920, 100), collapsed(0.0, 0.0, 146.0, 36.0), 1.25),
            rect(-1920, 100, -1737, 145)
        );
    }

    #[test]
    fn dragged_origin_follows_the_cursor_offset() {
        assert_eq!(dragged_origin((500, 20), (100, 8), (530, 10)), (130, -2));
    }

    #[test]
    fn dragged_origin_stays_when_the_cursor_does_not_move() {
        assert_eq!(dragged_origin((500, 20), (100, 8), (500, 20)), (100, 8));
    }

    #[test]
    fn dragged_origin_handles_negative_coordinates() {
        assert_eq!(
            dragged_origin((-10, 5), (-400, 0), (-900, 300)),
            (-1290, 295)
        );
    }

    #[test]
    fn dropped_snaps_an_island_near_top_center() {
        let (landed, saved) = dropped(
            rect(887, 8, 1033, 44),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::TopCenter))
        );
    }

    #[test]
    fn dropped_snaps_at_exactly_the_threshold() {
        let (landed, saved) = dropped(
            rect(40, 8, 186, 44),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(8, 8, HorizontalAnchor::Left, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(8, 8, HorizontalAnchor::Left, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::TopLeft))
        );
    }

    #[test]
    fn dropped_keeps_an_island_one_pixel_beyond_the_threshold() {
        let (landed, saved) = dropped(
            rect(41, 8, 187, 44),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(41, 8, HorizontalAnchor::Left, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(41, 8, HorizontalAnchor::Left, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 41, y: 8 })
        );
    }

    #[test]
    fn dropped_places_an_island_dropped_in_the_open() {
        let (landed, saved) = dropped(
            rect(100, 300, 246, 336),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(100, 300, HorizontalAnchor::Left, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(100, 300, HorizontalAnchor::Left, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 100, y: 300 })
        );
    }

    #[test]
    fn dropped_measures_a_free_point_from_the_island_edges() {
        let (landed, saved) = dropped(
            rect(1207, 600, 1353, 636),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(1353, 636, HorizontalAnchor::Right, VerticalAnchor::Bottom),
        );
        assert_eq!(
            landed,
            spot(1353, 636, HorizontalAnchor::Right, VerticalAnchor::Bottom)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 1353, y: 636 })
        );
    }

    #[test]
    fn dropped_stores_a_free_point_relative_to_the_monitor_work_area() {
        let (landed, saved) = dropped(
            rect(2020, 600, 2166, 636),
            &second(),
            MARGIN,
            THRESHOLD,
            spot(2020, 600, HorizontalAnchor::Left, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(2020, 600, HorizontalAnchor::Left, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY2"), Placement::Free { x: 100, y: 600 })
        );
    }

    #[test]
    fn dropped_snaps_an_island_near_the_far_bottom_right() {
        let (landed, saved) = dropped(
            rect(4326, 1356, 4472, 1392),
            &second(),
            MARGIN,
            THRESHOLD,
            spot(4472, 1392, HorizontalAnchor::Right, VerticalAnchor::Bottom),
        );
        assert_eq!(
            landed,
            spot(4472, 1392, HorizontalAnchor::Right, VerticalAnchor::Bottom)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY2"), snapped(Anchor::BottomRight))
        );
    }

    #[test]
    fn every_dropped_position_resolves_back_to_its_spot() {
        let monitors = [first(), second()];
        let drops = [
            (rect(887, 8, 1033, 44), first()),
            (rect(40, 8, 186, 44), first()),
            (rect(41, 8, 187, 44), first()),
            (rect(100, 300, 246, 336), first()),
            (rect(1207, 600, 1353, 636), first()),
            (rect(2020, 600, 2166, 636), second()),
            (rect(4326, 1356, 4472, 1392), second()),
        ];
        for (island, monitor) in drops {
            let moved = free_spot(island, monitor.work_area);
            let (landed, saved) = dropped(island, &monitor, MARGIN, THRESHOLD, moved);
            let placed = resolve(&saved, &monitors, MARGIN).expect("two monitors");
            assert_eq!(placed.spot, landed, "island {island:?} on {}", monitor.name);
            assert_eq!(placed.work_area, monitor.work_area);
        }
    }

    #[test]
    fn dropped_keeps_the_moved_spot_when_the_free_alignment_matches() {
        let (landed, saved) = dropped(
            rect(827, 300, 1008, 336),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(917, 300, HorizontalAnchor::Center, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(917, 300, HorizontalAnchor::Center, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 917, y: 300 })
        );
    }

    #[test]
    fn dropped_prefers_the_moved_spot_over_the_rounded_free_spot() {
        let (landed, saved) = dropped(
            rect(826, 300, 1008, 336),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(918, 300, HorizontalAnchor::Center, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(918, 300, HorizontalAnchor::Center, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 918, y: 300 })
        );
    }

    #[test]
    fn dropped_uses_the_free_spot_when_the_moved_alignment_differs() {
        let (landed, saved) = dropped(
            rect(100, 300, 246, 336),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(173, 318, HorizontalAnchor::Center, VerticalAnchor::Top),
        );
        assert_eq!(
            landed,
            spot(100, 300, HorizontalAnchor::Left, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 100, y: 300 })
        );
    }

    #[test]
    fn dropped_snaps_even_when_the_moved_spot_is_far_away() {
        let (landed, saved) = dropped(
            rect(887, 8, 1033, 44),
            &first(),
            MARGIN,
            THRESHOLD,
            spot(500, 900, HorizontalAnchor::Right, VerticalAnchor::Bottom),
        );
        assert_eq!(
            landed,
            spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top)
        );
        assert_eq!(
            saved,
            position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::TopCenter))
        );
    }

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
        let resolved = resolve(position, monitors, margin).expect("a monitor");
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
}
