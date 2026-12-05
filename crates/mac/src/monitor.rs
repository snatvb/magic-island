use magic_island_core::screen::ScreenRect;

mod nearest;
mod screens;

pub(crate) use nearest::nearest_index;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    pub work_area: ScreenRect,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    screens::all()
        .into_iter()
        .map(|screen| screen.monitor)
        .collect()
}

pub fn monitor_at(x: i32, y: i32) -> Option<Monitor> {
    nearest_screen(x, y).map(|screen| screen.monitor)
}

pub fn monitor_bounds_at(x: i32, y: i32) -> Option<ScreenRect> {
    nearest_screen(x, y).map(|screen| screen.frame)
}

fn nearest_screen(x: i32, y: i32) -> Option<screens::Screen> {
    let mut all = screens::all();
    let frames: Vec<ScreenRect> = all.iter().map(|screen| screen.frame).collect();
    let index = nearest::nearest_index(&frames, x, y)?;
    Some(all.swap_remove(index))
}

#[cfg(test)]
mod tests;
