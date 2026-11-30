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

#[cfg(test)]
mod tests {
    use super::*;

    const PILL: PhysicalSize = PhysicalSize {
        width: 220,
        height: 36,
    };

    #[test]
    fn centers_on_primary_monitor() {
        let monitor = ScreenRect {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 1600,
        };
        assert_eq!(top_center_origin(monitor, PILL, 8), (1810, 8));
    }

    #[test]
    fn respects_monitor_offset() {
        let monitor = ScreenRect {
            left: -1920,
            top: 200,
            right: 0,
            bottom: 1280,
        };
        assert_eq!(top_center_origin(monitor, PILL, 8), (-1070, 208));
    }
}
