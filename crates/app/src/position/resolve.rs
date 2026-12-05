use magic_island_core::screen::{
    HorizontalAnchor, ScreenRect, Spot, VerticalAnchor, snap_spot, spot_from_point,
};
use magic_island_core::settings::{Placement, Position};

use super::anchor_alignment;
use crate::platform::Monitor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub spot: Spot,
    pub work_area: ScreenRect,
    pub camera: Option<ScreenRect>,
}

pub fn resolve(position: &Position, monitors: &[Monitor], margin: i32) -> Option<Resolved> {
    match &position.placement {
        Placement::Notch => resolve_notch(monitors)
            .or_else(|| resolve_on(None, &Placement::Notch, monitors, margin)),
        placement => resolve_on(position.monitor.as_deref(), placement, monitors, margin),
    }
}

fn resolve_notch(monitors: &[Monitor]) -> Option<Resolved> {
    let (monitor, camera) = monitors
        .iter()
        .find_map(|monitor| Some((monitor, monitor.camera?)))?;
    let spot = Spot {
        x: (camera.left + camera.right).div_euclid(2),
        y: monitor.frame.top,
        horizontal: HorizontalAnchor::Center,
        vertical: VerticalAnchor::Top,
    };
    Some(Resolved {
        spot,
        work_area: monitor.frame,
        camera: Some(camera),
    })
}

fn resolve_on(
    monitor_name: Option<&str>,
    placement: &Placement,
    monitors: &[Monitor],
    margin: i32,
) -> Option<Resolved> {
    let primary = primary_monitor(monitors)?;
    let (monitor, apply_placement) = match monitor_name {
        None => (primary, true),
        Some(name) => match monitors.iter().find(|monitor| monitor.name == name) {
            Some(monitor) => (monitor, true),
            None => (primary, false),
        },
    };
    let work_area = monitor.work_area;
    let spot = if apply_placement {
        placement_spot(placement, work_area, margin)
    } else {
        top_center_spot(work_area, margin)
    };
    Some(Resolved {
        spot,
        work_area,
        camera: None,
    })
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
        Placement::Notch => top_center_spot(work_area, margin),
    }
}

fn top_center_spot(work_area: ScreenRect, margin: i32) -> Spot {
    snap_spot(
        HorizontalAnchor::Center,
        VerticalAnchor::Top,
        work_area,
        margin,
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
    use crate::position::fixtures::*;
    use magic_island_core::settings::Anchor;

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

    #[test]
    fn notch_sits_over_the_camera_centre_on_the_full_frame() {
        let position = position(None, Placement::Notch);
        assert_eq!(
            resolve(&position, &[notched("\\\\.\\BUILTIN", true)], MARGIN),
            Some(Resolved {
                spot: spot(1727, 0, HorizontalAnchor::Center, VerticalAnchor::Top),
                work_area: work(0, 0, 3456, 2234),
                camera: Some(work(1542, 0, 1912, 64)),
            })
        );
    }

    #[test]
    fn notch_takes_the_camera_screen_even_when_another_is_named() {
        let position = position(Some("\\\\.\\DISPLAY1"), Placement::Notch);
        assert_eq!(
            resolve(
                &position,
                &[first(), notched("\\\\.\\BUILTIN", false)],
                MARGIN
            ),
            Some(Resolved {
                spot: spot(1727, 0, HorizontalAnchor::Center, VerticalAnchor::Top),
                work_area: work(0, 0, 3456, 2234),
                camera: Some(work(1542, 0, 1912, 64)),
            })
        );
    }

    #[test]
    fn notch_without_a_camera_is_the_primary_top_center() {
        let position = position(Some("\\\\.\\DISPLAY2"), Placement::Notch);
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN),
            Some(resolved(
                spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                first().work_area
            ))
        );
    }
}
