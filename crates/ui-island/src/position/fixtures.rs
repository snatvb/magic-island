use magic_island_settings::{Anchor, Placement, Position};
use magic_island_shared::screen::{HorizontalAnchor, ScreenRect, Spot, VerticalAnchor};

use super::Resolved;
use magic_island_ui_kit::platform::Monitor;

pub(super) const MARGIN: i32 = 8;

pub(super) fn work(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
    ScreenRect {
        left,
        top,
        right,
        bottom,
    }
}

const MENU_BAR_PX: i32 = 25;

pub(super) fn monitor(name: &str, area: ScreenRect, primary: bool) -> Monitor {
    let frame = ScreenRect {
        top: area.top - MENU_BAR_PX,
        ..area
    };
    Monitor {
        frame,
        ..magic_island_ui_kit::test_platform::monitor(name, area, primary)
    }
}

pub(super) fn first() -> Monitor {
    monitor("\\\\.\\DISPLAY1", work(0, 0, 1920, 1040), true)
}

pub(super) fn second() -> Monitor {
    monitor("\\\\.\\DISPLAY2", work(1920, 0, 4480, 1400), false)
}

pub(super) fn spot(x: i32, y: i32, horizontal: HorizontalAnchor, vertical: VerticalAnchor) -> Spot {
    Spot {
        x,
        y,
        horizontal,
        vertical,
    }
}

pub(super) fn position(monitor: Option<&str>, placement: Placement) -> Position {
    Position {
        monitor: monitor.map(str::to_string),
        placement,
    }
}

pub(super) fn snapped(anchor: Anchor) -> Placement {
    Placement::Snapped { anchor }
}

pub(super) fn resolved(spot: Spot, work_area: ScreenRect) -> Resolved {
    Resolved {
        spot,
        work_area,
        top_edge: None,
    }
}

pub(super) fn notched(name: &str, primary: bool) -> Monitor {
    Monitor {
        frame: work(0, 0, 3456, 2234),
        camera: Some(work(1542, 0, 1912, 64)),
        ..monitor(name, work(0, 66, 3456, 2234), primary)
    }
}
