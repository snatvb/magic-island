use magic_island_shared::screen::ScreenRect;

pub fn nearest_index(frames: &[ScreenRect], x: i32, y: i32) -> Option<usize> {
    frames
        .iter()
        .position(|frame| contains(frame, x, y))
        .or_else(|| nearest_by_distance(frames, x, y))
}

fn contains(frame: &ScreenRect, x: i32, y: i32) -> bool {
    (frame.left..frame.right).contains(&x) && (frame.top..frame.bottom).contains(&y)
}

fn nearest_by_distance(frames: &[ScreenRect], x: i32, y: i32) -> Option<usize> {
    frames
        .iter()
        .enumerate()
        .min_by_key(|(_, frame)| distance_squared(frame, x, y))
        .map(|(index, _)| index)
}

fn distance_squared(frame: &ScreenRect, x: i32, y: i32) -> i64 {
    let dx = axis_gap(x, frame.left, frame.right);
    let dy = axis_gap(y, frame.top, frame.bottom);
    dx * dx + dy * dy
}

fn axis_gap(value: i32, start: i32, end: i32) -> i64 {
    let value = i64::from(value);
    if value < i64::from(start) {
        i64::from(start) - value
    } else if value >= i64::from(end) {
        value - i64::from(end) + 1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    const RIGHT: ScreenRect = ScreenRect {
        left: 200,
        top: 0,
        right: 300,
        bottom: 100,
    };
    const AFTER_RIGHT: ScreenRect = ScreenRect {
        left: 300,
        top: 0,
        right: 400,
        bottom: 100,
    };

    #[test]
    fn the_monitor_holding_the_point_else_the_nearest_one_is_chosen() {
        let frames = [LEFT, RIGHT, AFTER_RIGHT];
        let cases = [
            (50, 50, Some(0)),
            (99, 99, Some(0)),
            (250, 50, Some(1)),
            (150, 50, Some(1)),
            (-40, 50, Some(0)),
            (150, 200, Some(1)),
            (300, 50, Some(2)),
        ];
        for (x, y, expected) in cases {
            assert_eq!(nearest_index(&frames, x, y), expected, "point ({x}, {y})");
        }
    }

    #[test]
    fn no_monitor_means_no_choice() {
        assert_eq!(nearest_index(&[], 0, 0), None);
    }
}
