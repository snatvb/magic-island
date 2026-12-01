use agent_island_core::settings::{Anchor, Placement, Position};
use agent_island_win::{
    HorizontalAnchor, Monitor, ScreenRect, Spot, VerticalAnchor, snap_spot, spot_from_point,
};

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

fn primary_monitor(monitors: &[Monitor]) -> Option<&Monitor> {
    monitors
        .iter()
        .find(|monitor| monitor.primary)
        .or_else(|| monitors.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: i32 = 8;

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
}
