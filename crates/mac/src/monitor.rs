use magic_island_shared::screen::ScreenRect;

mod camera;
mod nearest;
mod screens;

pub(crate) use nearest::nearest_index;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub frame: ScreenRect,
    pub work_area: ScreenRect,
    pub camera: Option<ScreenRect>,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    screens::all()
}

pub fn monitor_at(x: i32, y: i32) -> Option<Monitor> {
    nearest_monitor(x, y)
}

pub fn monitor_bounds_at(x: i32, y: i32) -> Option<ScreenRect> {
    nearest_monitor(x, y).map(|monitor| monitor.frame)
}

fn nearest_monitor(x: i32, y: i32) -> Option<Monitor> {
    let mut all = screens::all();
    let frames: Vec<ScreenRect> = all.iter().map(|monitor| monitor.frame).collect();
    let index = nearest::nearest_index(&frames, x, y)?;
    Some(all.swap_remove(index))
}

#[cfg(test)]
mod tests;
