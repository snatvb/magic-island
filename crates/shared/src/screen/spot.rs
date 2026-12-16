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

    #[test]
    fn snap_spot_matches_its_cases() {
        let cases = [
            ("left top", Left, Top, WORK, spot(8, 8, Left, Top)),
            ("center top", Center, Top, WORK, spot(960, 8, Center, Top)),
            ("right top", Right, Top, WORK, spot(1912, 8, Right, Top)),
            (
                "left bottom",
                Left,
                Bottom,
                WORK,
                spot(8, 1032, Left, Bottom),
            ),
            (
                "center bottom",
                Center,
                Bottom,
                WORK,
                spot(960, 1032, Center, Bottom),
            ),
            (
                "right bottom",
                Right,
                Bottom,
                WORK,
                spot(1912, 1032, Right, Bottom),
            ),
            (
                "center top on side monitor",
                Center,
                Top,
                SIDE_WORK,
                spot(-960, 8, Center, Top),
            ),
            (
                "left top on side monitor",
                Left,
                Top,
                SIDE_WORK,
                spot(-1912, 8, Left, Top),
            ),
            (
                "center floors toward negative infinity",
                Center,
                Top,
                rect(-1921, 0, 0, 1040),
                spot(-961, 8, Center, Top),
            ),
            (
                "center of odd width rounds down",
                Center,
                Top,
                rect(0, 0, 1921, 1040),
                spot(960, 8, Center, Top),
            ),
        ];
        for (name, horizontal, vertical, work, expected) in cases {
            assert_eq!(
                snap_spot(horizontal, vertical, work, MARGIN),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn nearest_snap_matches_its_cases() {
        let cases = [
            (
                "nearest top center",
                island_at(887, 8),
                WORK,
                Some(spot(960, 8, Center, Top)),
            ),
            (
                "exactly at threshold distance",
                island_at(40, 8),
                WORK,
                Some(spot(8, 8, Left, Top)),
            ),
            (
                "just beyond threshold distance",
                island_at(41, 8),
                WORK,
                None,
            ),
            (
                "diagonal within threshold",
                island_at(30, 30),
                WORK,
                Some(spot(8, 8, Left, Top)),
            ),
            ("diagonal beyond threshold", island_at(31, 31), WORK, None),
            (
                "exact vertical threshold",
                island_at(887, 40),
                WORK,
                Some(spot(960, 8, Center, Top)),
            ),
            (
                "just beyond vertical threshold",
                island_at(887, 41),
                WORK,
                None,
            ),
            (
                "top right",
                island_at(1766, 8),
                WORK,
                Some(spot(1912, 8, Right, Top)),
            ),
            (
                "bottom left",
                island_at(8, 996),
                WORK,
                Some(spot(8, 1032, Left, Bottom)),
            ),
            (
                "bottom center",
                island_at(887, 996),
                WORK,
                Some(spot(960, 1032, Center, Bottom)),
            ),
            (
                "bottom right",
                island_at(1766, 996),
                WORK,
                Some(spot(1912, 1032, Right, Bottom)),
            ),
            (
                "closest of several candidates",
                rect(20, 8, 60, 44),
                rect(0, 0, 100, 1000),
                Some(spot(50, 8, Center, Top)),
            ),
            (
                "tie breaks toward the earlier spot",
                rect(19, 8, 59, 44),
                rect(0, 0, 100, 1000),
                Some(spot(8, 8, Left, Top)),
            ),
            (
                "snaps on a side monitor work area",
                rect(-1033, 8, -887, 44),
                SIDE_WORK,
                Some(spot(-960, 8, Center, Top)),
            ),
            ("middle of the screen", rect(500, 500, 646, 536), WORK, None),
            (
                "island center floors toward negative infinity",
                rect(-1066, 8, -919, 44),
                SIDE_WORK,
                None,
            ),
        ];
        for (name, island, work, expected) in cases {
            assert_eq!(
                nearest_snap(island, work, MARGIN, THRESHOLD),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn free_spot_matches_its_cases() {
        let halves_work = rect(0, 40, 1920, 1080);
        let cases = [
            (
                "left third",
                island_at(100, 300),
                WORK,
                spot(100, 300, Left, Top),
            ),
            (
                "last center pixel of left third",
                island_at(566, 300),
                WORK,
                spot(566, 300, Left, Top),
            ),
            (
                "first center pixel of middle third",
                island_at(567, 300),
                WORK,
                spot(640, 300, Center, Top),
            ),
            (
                "last center pixel of middle third",
                island_at(1206, 300),
                WORK,
                spot(1279, 300, Center, Top),
            ),
            (
                "first center pixel of right third",
                island_at(1207, 300),
                WORK,
                spot(1353, 300, Right, Top),
            ),
            (
                "last center pixel of top half",
                island_at(100, 501),
                WORK,
                spot(100, 501, Left, Top),
            ),
            (
                "first center pixel of bottom half",
                island_at(100, 502),
                WORK,
                spot(100, 538, Left, Bottom),
            ),
            (
                "side monitor by its own work area",
                rect(-1873, 300, -1727, 336),
                SIDE_WORK,
                spot(-1873, 300, Left, Top),
            ),
            (
                "halves measured from work area top",
                island_at(100, 541),
                halves_work,
                spot(100, 541, Left, Top),
            ),
            (
                "below work area middle is bottom half",
                island_at(100, 542),
                halves_work,
                spot(100, 578, Left, Bottom),
            ),
        ];
        for (name, island, work, expected) in cases {
            assert_eq!(free_spot(island, work), expected, "{name}");
        }
    }

    #[test]
    fn spot_from_point_matches_its_cases() {
        let right_work = rect(1920, 0, 3840, 1040);
        let cases = [
            ("left third", 639, 519, WORK, spot(639, 519, Left, Top)),
            (
                "both boundaries are center and bottom",
                640,
                520,
                WORK,
                spot(640, 520, Center, Bottom),
            ),
            ("top edge", 1279, 0, WORK, spot(1279, 0, Center, Top)),
            (
                "bottom right",
                1280,
                1039,
                WORK,
                spot(1280, 1039, Right, Bottom),
            ),
            (
                "side monitor by its own work area",
                -1281,
                10,
                SIDE_WORK,
                spot(-1281, 10, Left, Top),
            ),
            (
                "right monitor measured from its left",
                2560,
                10,
                right_work,
                spot(2560, 10, Center, Top),
            ),
        ];
        for (name, x, y, work, expected) in cases {
            assert_eq!(spot_from_point(x, y, work), expected, "{name}");
        }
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
