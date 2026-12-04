use magic_island_core::screen::ScreenRect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub work_area: ScreenRect,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    Vec::new()
}

pub fn monitor_at(_x: i32, _y: i32) -> Option<Monitor> {
    None
}

pub fn monitor_bounds_at(_x: i32, _y: i32) -> Option<ScreenRect> {
    None
}
