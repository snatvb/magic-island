use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use agent_island_core::settings::Settings;
use agent_island_win::{
    Monitor, foreground_window_facts, is_fullscreen, monitor_bounds_at, monitors, set_window_shown,
    window_shown,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::IslandWindow;
use crate::placement::{Placed, replace_from_settings};

pub const CHECK_EVERY: Duration = Duration::from_secs(1);

const SCALE_EPSILON: f64 = 1e-6;

pub fn watch_display(
    island: &IslandWindow,
    placed: Rc<Cell<Option<Placed>>>,
    settings: Rc<RefCell<Settings>>,
) -> Timer {
    let weak = island.as_weak();
    let mut seen: Option<Vec<Monitor>> = None;
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, CHECK_EVERY, move || {
        let Some(on_screen) = placed.get() else {
            return;
        };
        let Some(island) = weak.upgrade() else {
            return;
        };
        let scale = f64::from(island.window().scale_factor());
        let current = monitors();
        let display_changed = seen.as_ref().is_some_and(|last| *last != current);
        let scale_changed = (scale - on_screen.scale).abs() > SCALE_EPSILON;
        if display_changed || scale_changed {
            replace_from_settings(&island, &placed, &settings.borrow().position, scale);
        }
        seen = Some(current);
        let Some(on_screen) = placed.get() else {
            return;
        };
        let center_x = (on_screen.work_area.left + on_screen.work_area.right).div_euclid(2);
        let center_y = (on_screen.work_area.top + on_screen.work_area.bottom).div_euclid(2);
        let Some(bounds) = monitor_bounds_at(center_x, center_y) else {
            return;
        };
        let hide = foreground_window_facts().is_some_and(|facts| is_fullscreen(&facts, bounds));
        if hide == window_shown(on_screen.handle) {
            set_window_shown(on_screen.handle, !hide);
        }
    });
    timer
}
