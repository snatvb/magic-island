#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalSize {
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ScreenRect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
}

pub fn top_center_origin(monitor: ScreenRect, size: PhysicalSize, top_margin: i32) -> (i32, i32) {
    let x = monitor.left + (monitor.width() - size.width) / 2;
    let y = monitor.top + top_margin;
    (x, y)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HorizontalAnchor {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalAnchor {
    Top,
    Bottom,
}

pub fn anchored_rect(
    anchor: ScreenRect,
    size: PhysicalSize,
    horizontal: HorizontalAnchor,
    vertical: VerticalAnchor,
    work_area: ScreenRect,
) -> ScreenRect {
    let left = match horizontal {
        HorizontalAnchor::Left => anchor.left,
        HorizontalAnchor::Center => (anchor.left + anchor.right - size.width).div_euclid(2),
        HorizontalAnchor::Right => anchor.right - size.width,
    };
    let top = match vertical {
        VerticalAnchor::Top => anchor.top,
        VerticalAnchor::Bottom => anchor.bottom - size.height,
    };
    let left = keep_inside(left, size.width, work_area.left, work_area.right);
    let top = keep_inside(top, size.height, work_area.top, work_area.bottom);
    ScreenRect {
        left,
        top,
        right: left + size.width,
        bottom: top + size.height,
    }
}

fn keep_inside(origin: i32, extent: i32, work_start: i32, work_end: i32) -> i32 {
    let last = work_end - extent;
    if last < work_start {
        work_start
    } else {
        origin.clamp(work_start, last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISLAND: PhysicalSize = PhysicalSize {
        width: 220,
        height: 36,
    };

    const PANEL: PhysicalSize = PhysicalSize {
        width: 380,
        height: 200,
    };

    const WORK_AREA: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 1920,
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

    fn placed(left: i32, top: i32) -> ScreenRect {
        ScreenRect {
            left,
            top,
            right: left + PANEL.width,
            bottom: top + PANEL.height,
        }
    }

    fn anchored(
        anchor: ScreenRect,
        horizontal: HorizontalAnchor,
        vertical: VerticalAnchor,
    ) -> ScreenRect {
        anchored_rect(anchor, PANEL, horizontal, vertical, WORK_AREA)
    }

    #[test]
    fn centers_on_primary_monitor() {
        let monitor = ScreenRect {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 1600,
        };
        assert_eq!(top_center_origin(monitor, ISLAND, 8), (1810, 8));
    }

    #[test]
    fn respects_monitor_offset() {
        let monitor = ScreenRect {
            left: -1920,
            top: 200,
            right: 0,
            bottom: 1280,
        };
        assert_eq!(top_center_origin(monitor, ISLAND, 8), (-1070, 208));
    }

    #[test]
    fn a_point_anchor_grows_down_from_its_top() {
        assert_eq!(
            anchored(
                rect(960, 8, 960, 8),
                HorizontalAnchor::Center,
                VerticalAnchor::Top
            ),
            placed(770, 8)
        );
    }

    #[test]
    fn an_island_anchor_grows_from_its_left_and_right_edges() {
        assert_eq!(
            anchored(
                rect(100, 8, 246, 44),
                HorizontalAnchor::Left,
                VerticalAnchor::Top
            ),
            placed(100, 8)
        );
        assert_eq!(
            anchored(
                rect(1700, 8, 1846, 44),
                HorizontalAnchor::Right,
                VerticalAnchor::Top
            ),
            placed(1466, 8)
        );
    }

    #[test]
    fn a_bottom_anchor_grows_upward() {
        assert_eq!(
            anchored(
                rect(960, 1000, 960, 1032),
                HorizontalAnchor::Center,
                VerticalAnchor::Bottom
            ),
            placed(770, 832)
        );
        assert_eq!(
            anchored(
                rect(100, 1000, 246, 1032),
                HorizontalAnchor::Left,
                VerticalAnchor::Bottom
            ),
            placed(100, 832)
        );
        assert_eq!(
            anchored(
                rect(1700, 1000, 1846, 1032),
                HorizontalAnchor::Right,
                VerticalAnchor::Bottom
            ),
            placed(1466, 832)
        );
    }

    #[test]
    fn an_overhanging_window_is_clamped_to_the_work_area_edges() {
        assert_eq!(
            anchored(
                rect(1800, 8, 1946, 44),
                HorizontalAnchor::Left,
                VerticalAnchor::Top
            ),
            placed(1540, 8)
        );
        assert_eq!(
            anchored(
                rect(10, 8, 156, 44),
                HorizontalAnchor::Right,
                VerticalAnchor::Top
            ),
            placed(0, 8)
        );
        assert_eq!(
            anchored(
                rect(960, 950, 960, 950),
                HorizontalAnchor::Center,
                VerticalAnchor::Top
            ),
            placed(770, 840)
        );
    }

    #[test]
    fn a_monitor_left_of_the_primary_keeps_its_own_work_area() {
        assert_eq!(
            anchored_rect(
                rect(-960, 8, -960, 8),
                PANEL,
                HorizontalAnchor::Center,
                VerticalAnchor::Top,
                rect(-1920, 0, 0, 1040)
            ),
            placed(-1150, 8)
        );
    }

    #[test]
    fn a_window_wider_than_the_work_area_starts_at_its_left_edge() {
        assert_eq!(
            anchored_rect(
                rect(960, 8, 960, 8),
                PhysicalSize {
                    width: 2000,
                    height: 200,
                },
                HorizontalAnchor::Center,
                VerticalAnchor::Top,
                WORK_AREA
            ),
            ScreenRect {
                left: 0,
                top: 8,
                right: 2000,
                bottom: 208,
            }
        );
    }

    #[test]
    fn an_odd_center_of_an_odd_width_floors_toward_the_left() {
        assert_eq!(
            anchored_rect(
                rect(961, 8, 961, 8),
                PhysicalSize {
                    width: 381,
                    height: 200,
                },
                HorizontalAnchor::Center,
                VerticalAnchor::Top,
                WORK_AREA
            ),
            ScreenRect {
                left: 770,
                top: 8,
                right: 1151,
                bottom: 208,
            }
        );
    }
}
