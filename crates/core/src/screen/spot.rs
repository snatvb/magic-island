use super::geometry::{HorizontalAnchor, ScreenRect, VerticalAnchor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub horizontal: HorizontalAnchor,
    pub vertical: VerticalAnchor,
}

const SNAP_ORDER: [(HorizontalAnchor, VerticalAnchor); 6] = [
    (HorizontalAnchor::Left, VerticalAnchor::Top),
    (HorizontalAnchor::Center, VerticalAnchor::Top),
    (HorizontalAnchor::Right, VerticalAnchor::Top),
    (HorizontalAnchor::Left, VerticalAnchor::Bottom),
    (HorizontalAnchor::Center, VerticalAnchor::Bottom),
    (HorizontalAnchor::Right, VerticalAnchor::Bottom),
];

pub fn snap_spot(
    horizontal: HorizontalAnchor,
    vertical: VerticalAnchor,
    work_area: ScreenRect,
    margin: i32,
) -> Spot {
    let x = match horizontal {
        HorizontalAnchor::Left => work_area.left + margin,
        HorizontalAnchor::Center => (work_area.left + work_area.right).div_euclid(2),
        HorizontalAnchor::Right => work_area.right - margin,
    };
    let y = match vertical {
        VerticalAnchor::Top => work_area.top + margin,
        VerticalAnchor::Bottom => work_area.bottom - margin,
    };
    Spot {
        x,
        y,
        horizontal,
        vertical,
    }
}

pub fn nearest_snap(
    island: ScreenRect,
    work_area: ScreenRect,
    margin: i32,
    threshold: i32,
) -> Option<Spot> {
    let limit = i64::from(threshold) * i64::from(threshold);
    SNAP_ORDER
        .iter()
        .map(|&(horizontal, vertical)| {
            let snap = snap_spot(horizontal, vertical, work_area, margin);
            let dx = i64::from(snap.x - aligned_x(island, horizontal));
            let dy = i64::from(snap.y - aligned_y(island, vertical));
            (dx * dx + dy * dy, snap)
        })
        .filter(|&(distance, _)| distance <= limit)
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, spot)| spot)
}

pub fn free_spot(island: ScreenRect, work_area: ScreenRect) -> Spot {
    let horizontal = horizontal_for(
        aligned_x(island, HorizontalAnchor::Center) - work_area.left,
        work_area.width(),
    );
    let vertical = vertical_for(
        (island.top + island.bottom).div_euclid(2) - work_area.top,
        work_area.bottom - work_area.top,
    );
    Spot {
        x: aligned_x(island, horizontal),
        y: aligned_y(island, vertical),
        horizontal,
        vertical,
    }
}

pub fn spot_from_point(x: i32, y: i32, work_area: ScreenRect) -> Spot {
    let horizontal = horizontal_for(x - work_area.left, work_area.width());
    let vertical = vertical_for(y - work_area.top, work_area.bottom - work_area.top);
    Spot {
        x,
        y,
        horizontal,
        vertical,
    }
}

fn aligned_x(island: ScreenRect, horizontal: HorizontalAnchor) -> i32 {
    match horizontal {
        HorizontalAnchor::Left => island.left,
        HorizontalAnchor::Center => (island.left + island.right).div_euclid(2),
        HorizontalAnchor::Right => island.right,
    }
}

fn aligned_y(island: ScreenRect, vertical: VerticalAnchor) -> i32 {
    match vertical {
        VerticalAnchor::Top => island.top,
        VerticalAnchor::Bottom => island.bottom,
    }
}

fn horizontal_for(offset: i32, span: i32) -> HorizontalAnchor {
    if 3 * offset < span {
        HorizontalAnchor::Left
    } else if 3 * offset < 2 * span {
        HorizontalAnchor::Center
    } else {
        HorizontalAnchor::Right
    }
}

fn vertical_for(offset: i32, span: i32) -> VerticalAnchor {
    if 2 * offset < span {
        VerticalAnchor::Top
    } else {
        VerticalAnchor::Bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HorizontalAnchor::{Center, Left, Right};
    use VerticalAnchor::{Bottom, Top};

    const MARGIN: i32 = 8;
    const THRESHOLD: i32 = 32;

    const WORK: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    const SIDE_WORK: ScreenRect = ScreenRect {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn island_at(left: i32, top: i32) -> ScreenRect {
        rect(left, top, left + 146, top + 36)
    }

    fn spot(x: i32, y: i32, horizontal: HorizontalAnchor, vertical: VerticalAnchor) -> Spot {
        Spot {
            x,
            y,
            horizontal,
            vertical,
        }
    }

    fn snapped(island: ScreenRect, work: ScreenRect) -> Option<Spot> {
        nearest_snap(island, work, MARGIN, THRESHOLD)
    }

    #[test]
    fn snap_spot_returns_the_six_margin_points() {
        assert_eq!(snap_spot(Left, Top, WORK, MARGIN), spot(8, 8, Left, Top));
        assert_eq!(
            snap_spot(Center, Top, WORK, MARGIN),
            spot(960, 8, Center, Top)
        );
        assert_eq!(
            snap_spot(Right, Top, WORK, MARGIN),
            spot(1912, 8, Right, Top)
        );
        assert_eq!(
            snap_spot(Left, Bottom, WORK, MARGIN),
            spot(8, 1032, Left, Bottom)
        );
        assert_eq!(
            snap_spot(Center, Bottom, WORK, MARGIN),
            spot(960, 1032, Center, Bottom)
        );
        assert_eq!(
            snap_spot(Right, Bottom, WORK, MARGIN),
            spot(1912, 1032, Right, Bottom)
        );
    }

    #[test]
    fn snap_spot_follows_a_side_monitors_work_area() {
        assert_eq!(
            snap_spot(Center, Top, SIDE_WORK, MARGIN),
            spot(-960, 8, Center, Top)
        );
        assert_eq!(
            snap_spot(Left, Top, SIDE_WORK, MARGIN),
            spot(-1912, 8, Left, Top)
        );
    }

    #[test]
    fn snap_spot_centers_floor_toward_negative_infinity() {
        assert_eq!(
            snap_spot(Center, Top, rect(0, 0, 1921, 1040), MARGIN),
            spot(960, 8, Center, Top)
        );
        assert_eq!(
            snap_spot(Center, Top, rect(-1921, 0, 0, 1040), MARGIN),
            spot(-961, 8, Center, Top)
        );
    }

    #[test]
    fn snaps_to_the_nearest_top_center_point() {
        assert_eq!(
            snapped(island_at(887, 8), WORK),
            Some(spot(960, 8, Center, Top))
        );
    }

    #[test]
    fn snaps_at_exactly_the_threshold_distance() {
        assert_eq!(snapped(island_at(40, 8), WORK), Some(spot(8, 8, Left, Top)));
    }

    #[test]
    fn does_not_snap_just_beyond_the_threshold_distance() {
        assert_eq!(snapped(island_at(41, 8), WORK), None);
    }

    #[test]
    fn snaps_on_a_diagonal_within_the_threshold() {
        assert_eq!(
            snapped(island_at(30, 30), WORK),
            Some(spot(8, 8, Left, Top))
        );
    }

    #[test]
    fn does_not_snap_on_a_diagonal_beyond_the_threshold() {
        assert_eq!(snapped(island_at(31, 31), WORK), None);
    }

    #[test]
    fn snaps_at_an_exact_vertical_threshold() {
        assert_eq!(
            snapped(island_at(887, 40), WORK),
            Some(spot(960, 8, Center, Top))
        );
    }

    #[test]
    fn does_not_snap_just_beyond_the_vertical_threshold() {
        assert_eq!(snapped(island_at(887, 41), WORK), None);
    }

    #[test]
    fn snaps_to_the_top_right_point() {
        assert_eq!(
            snapped(island_at(1766, 8), WORK),
            Some(spot(1912, 8, Right, Top))
        );
    }

    #[test]
    fn snaps_to_the_bottom_left_point() {
        assert_eq!(
            snapped(island_at(8, 996), WORK),
            Some(spot(8, 1032, Left, Bottom))
        );
    }

    #[test]
    fn snaps_to_the_bottom_center_point() {
        assert_eq!(
            snapped(island_at(887, 996), WORK),
            Some(spot(960, 1032, Center, Bottom))
        );
    }

    #[test]
    fn snaps_to_the_bottom_right_point() {
        assert_eq!(
            snapped(island_at(1766, 996), WORK),
            Some(spot(1912, 1032, Right, Bottom))
        );
    }

    #[test]
    fn picks_the_closest_of_several_candidates() {
        assert_eq!(
            snapped(rect(20, 8, 60, 44), rect(0, 0, 100, 1000)),
            Some(spot(50, 8, Center, Top))
        );
    }

    #[test]
    fn breaks_a_tie_toward_the_earlier_spot() {
        assert_eq!(
            snapped(rect(19, 8, 59, 44), rect(0, 0, 100, 1000)),
            Some(spot(8, 8, Left, Top))
        );
    }

    #[test]
    fn snaps_on_a_side_monitors_work_area() {
        assert_eq!(
            snapped(rect(-1033, 8, -887, 44), SIDE_WORK),
            Some(spot(-960, 8, Center, Top))
        );
    }

    #[test]
    fn returns_none_in_the_middle_of_the_screen() {
        assert_eq!(snapped(rect(500, 500, 646, 536), WORK), None);
    }

    #[test]
    fn measures_an_island_center_toward_negative_infinity() {
        assert_eq!(snapped(rect(-1066, 8, -919, 44), SIDE_WORK), None);
    }

    #[test]
    fn classifies_an_island_in_the_left_third_as_left() {
        assert_eq!(
            free_spot(island_at(100, 300), WORK),
            spot(100, 300, Left, Top)
        );
    }

    #[test]
    fn classifies_the_last_center_pixel_of_the_left_third_as_left() {
        assert_eq!(
            free_spot(island_at(566, 300), WORK),
            spot(566, 300, Left, Top)
        );
    }

    #[test]
    fn classifies_the_first_center_pixel_of_the_middle_third_as_center() {
        assert_eq!(
            free_spot(island_at(567, 300), WORK),
            spot(640, 300, Center, Top)
        );
    }

    #[test]
    fn classifies_the_last_center_pixel_of_the_middle_third_as_center() {
        assert_eq!(
            free_spot(island_at(1206, 300), WORK),
            spot(1279, 300, Center, Top)
        );
    }

    #[test]
    fn classifies_the_first_center_pixel_of_the_right_third_as_right() {
        assert_eq!(
            free_spot(island_at(1207, 300), WORK),
            spot(1353, 300, Right, Top)
        );
    }

    #[test]
    fn classifies_the_last_center_pixel_of_the_top_half_as_top() {
        assert_eq!(
            free_spot(island_at(100, 501), WORK),
            spot(100, 501, Left, Top)
        );
    }

    #[test]
    fn classifies_the_first_center_pixel_of_the_bottom_half_as_bottom() {
        assert_eq!(
            free_spot(island_at(100, 502), WORK),
            spot(100, 538, Left, Bottom)
        );
    }

    #[test]
    fn classifies_an_island_on_a_side_monitor_by_its_own_work_area() {
        assert_eq!(
            free_spot(rect(-1873, 300, -1727, 336), SIDE_WORK),
            spot(-1873, 300, Left, Top)
        );
    }

    #[test]
    fn measures_the_halves_from_the_work_area_top() {
        assert_eq!(
            free_spot(island_at(100, 541), rect(0, 40, 1920, 1080)),
            spot(100, 541, Left, Top)
        );
    }

    #[test]
    fn puts_an_island_below_the_work_area_middle_in_the_bottom_half() {
        assert_eq!(
            free_spot(island_at(100, 542), rect(0, 40, 1920, 1080)),
            spot(100, 578, Left, Bottom)
        );
    }

    #[test]
    fn classifies_a_point_in_the_left_third_as_left() {
        assert_eq!(spot_from_point(639, 519, WORK), spot(639, 519, Left, Top));
    }

    #[test]
    fn classifies_a_point_on_both_boundaries_as_center_and_bottom() {
        assert_eq!(
            spot_from_point(640, 520, WORK),
            spot(640, 520, Center, Bottom)
        );
    }

    #[test]
    fn classifies_a_point_at_the_top_edge_as_top() {
        assert_eq!(spot_from_point(1279, 0, WORK), spot(1279, 0, Center, Top));
    }

    #[test]
    fn classifies_a_point_at_the_bottom_right_as_right_and_bottom() {
        assert_eq!(
            spot_from_point(1280, 1039, WORK),
            spot(1280, 1039, Right, Bottom)
        );
    }

    #[test]
    fn classifies_a_point_on_a_side_monitor_by_its_own_work_area() {
        assert_eq!(
            spot_from_point(-1281, 10, SIDE_WORK),
            spot(-1281, 10, Left, Top)
        );
    }

    #[test]
    fn measures_a_point_from_a_right_monitors_work_left() {
        let right_work = rect(1920, 0, 3840, 1040);
        assert_eq!(
            spot_from_point(2560, 10, right_work),
            spot(2560, 10, Center, Top)
        );
    }

    #[test]
    fn a_free_spot_reads_back_from_its_own_point() {
        for left in (-100..=1900).step_by(37) {
            for top in (-20..=1040).step_by(23) {
                let island = island_at(left, top);
                let placed = free_spot(island, WORK);
                assert_eq!(
                    spot_from_point(placed.x, placed.y, WORK),
                    placed,
                    "island {island:?}"
                );
            }
        }
    }
}
