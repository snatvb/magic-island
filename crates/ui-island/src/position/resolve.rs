use magic_island_settings::{Placement, Position};
use magic_island_shared::screen::{
    HorizontalAnchor, ScreenRect, Spot, VerticalAnchor, snap_spot, spot_from_point,
};

use super::anchor_alignment;
use magic_island_ui_kit::platform::Monitor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopEdge {
    pub camera: Option<ScreenRect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub spot: Spot,
    pub work_area: ScreenRect,
    pub top_edge: Option<TopEdge>,
}

pub fn resolve(
    position: &Position,
    monitors: &[Monitor],
    margin: i32,
    menu_bar: bool,
) -> Option<Resolved> {
    match &position.placement {
        Placement::MenuBar => resolve_menu_bar(monitors, menu_bar)
            .or_else(|| resolve_on(None, &Placement::MenuBar, monitors, margin)),
        placement => resolve_on(position.monitor.as_deref(), placement, monitors, margin),
    }
}

fn resolve_menu_bar(monitors: &[Monitor], menu_bar: bool) -> Option<Resolved> {
    match monitors
        .iter()
        .find_map(|monitor| Some((monitor, monitor.camera?)))
    {
        Some((monitor, camera)) => Some(top_edge_on(monitor, Some(camera))),
        None if menu_bar => Some(top_edge_on(primary_monitor(monitors)?, None)),
        None => None,
    }
}

fn top_edge_on(monitor: &Monitor, camera: Option<ScreenRect>) -> Resolved {
    let centred_on = camera.unwrap_or(monitor.frame);
    let spot = Spot {
        x: (centred_on.left + centred_on.right).div_euclid(2),
        y: monitor.frame.top,
        horizontal: HorizontalAnchor::Center,
        vertical: VerticalAnchor::Top,
    };
    Resolved {
        spot,
        work_area: monitor.frame,
        top_edge: Some(TopEdge { camera }),
    }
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
        top_edge: None,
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
        Placement::MenuBar => top_center_spot(work_area, margin),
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
    use magic_island_settings::Anchor;

    #[test]
    fn an_unnamed_monitor_resolves_on_the_primary_with_the_placement() {
        let position = position(None, snapped(Anchor::TopCenter));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[first(), second()], MARGIN, false),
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
            resolve(&position, &[second(), first()], MARGIN, false),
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
            resolve(&position, &[second()], MARGIN, false),
            Some(resolved(
                spot(3200, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                second().work_area
            ))
        );
    }

    #[test]
    fn no_monitors_resolves_to_none() {
        let position = position(None, snapped(Anchor::TopCenter));
        assert_eq!(resolve(&position, &[], MARGIN, false), None);
    }

    #[test]
    fn the_named_primary_snaps_where_the_placement_says() {
        let position = position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::BottomCenter));
        assert_eq!(
            resolve(&position, &[first(), second()], MARGIN, false),
            Some(resolved(
                spot(960, 1032, HorizontalAnchor::Center, VerticalAnchor::Bottom),
                first().work_area
            ))
        );
    }

    #[test]
    fn menu_bar_sits_over_the_camera_centre_on_the_full_frame() {
        let position = position(None, Placement::MenuBar);
        assert_eq!(
            resolve(&position, &[notched("\\\\.\\BUILTIN", true)], MARGIN, false),
            Some(Resolved {
                spot: spot(1727, 0, HorizontalAnchor::Center, VerticalAnchor::Top),
                work_area: work(0, 0, 3456, 2234),
                top_edge: Some(TopEdge {
                    camera: Some(work(1542, 0, 1912, 64)),
                }),
            })
        );
    }

    #[test]
    fn menu_bar_takes_the_camera_screen_even_when_another_is_named() {
        let position = position(Some("\\\\.\\DISPLAY1"), Placement::MenuBar);
        assert_eq!(
            resolve(
                &position,
                &[first(), notched("\\\\.\\BUILTIN", false)],
                MARGIN,
                false,
            ),
            Some(Resolved {
                spot: spot(1727, 0, HorizontalAnchor::Center, VerticalAnchor::Top),
                work_area: work(0, 0, 3456, 2234),
                top_edge: Some(TopEdge {
                    camera: Some(work(1542, 0, 1912, 64)),
                }),
            })
        );
    }

    #[test]
    fn menu_bar_without_a_camera_follows_the_menu_bar_fact() {
        let position = position(Some("\\\\.\\DISPLAY2"), Placement::MenuBar);
        for (menu_bar, expected) in [
            (
                true,
                Resolved {
                    spot: spot(
                        960,
                        first().frame.top,
                        HorizontalAnchor::Center,
                        VerticalAnchor::Top,
                    ),
                    work_area: first().frame,
                    top_edge: Some(TopEdge { camera: None }),
                },
            ),
            (
                false,
                resolved(
                    spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
                    first().work_area,
                ),
            ),
        ] {
            assert_eq!(
                resolve(&position, &[first(), second()], MARGIN, menu_bar),
                Some(expected),
                "menu bar {menu_bar}"
            );
        }
    }
}
