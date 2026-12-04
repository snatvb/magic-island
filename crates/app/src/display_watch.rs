use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use crate::platform::{
    Monitor, foreground_window_facts, is_fullscreen, monitor_bounds_at, monitors, set_window_shown,
    window_shown,
};
use magic_island_core::settings::Settings;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::IslandWindow;
use crate::island_size;
use crate::placement::{Placed, replace_from_settings};

pub const CHECK_EVERY: Duration = Duration::from_secs(1);

const SCALE_EPSILON: f64 = 1e-6;

pub fn needs_replace(
    seen: Option<&[Monitor]>,
    current: &[Monitor],
    scale: f64,
    placed_scale: f64,
) -> bool {
    let display_changed = seen.is_some_and(|last| last != current);
    let scale_changed = (scale - placed_scale).abs() > SCALE_EPSILON;
    display_changed || scale_changed
}

pub fn shown_change(shown: bool, full_screen: bool, user_hidden: bool) -> Option<bool> {
    let wanted = !full_screen && !user_hidden;
    (shown != wanted).then_some(wanted)
}

pub fn watch_display(
    island: &IslandWindow,
    placed: Rc<Cell<Option<Placed>>>,
    settings: Rc<RefCell<Settings>>,
    user_hidden: Rc<Cell<bool>>,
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
        let Some(scale) = island_size::apply(&island, &settings.borrow()) else {
            return;
        };
        let current = monitors();
        if needs_replace(seen.as_deref(), &current, scale, on_screen.scale) {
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
        let full_screen =
            foreground_window_facts().is_some_and(|facts| is_fullscreen(&facts, bounds));
        if let Some(wanted) = shown_change(
            window_shown(on_screen.handle),
            full_screen,
            user_hidden.get(),
        ) {
            set_window_shown(on_screen.handle, wanted);
        }
    });
    timer
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_core::screen::ScreenRect;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn monitor(name: &str, work_area: ScreenRect) -> Monitor {
        Monitor {
            name: name.to_string(),
            work_area,
            primary: true,
        }
    }

    fn first() -> Monitor {
        monitor("\\\\.\\DISPLAY1", rect(0, 0, 1920, 1040))
    }

    fn resized() -> Monitor {
        monitor("\\\\.\\DISPLAY1", rect(0, 0, 1920, 1000))
    }

    fn second() -> Monitor {
        Monitor {
            name: "\\\\.\\DISPLAY2".to_string(),
            work_area: rect(1920, 0, 4480, 1400),
            primary: false,
        }
    }

    #[test]
    fn needs_replace_is_false_on_the_first_tick_with_the_same_scale() {
        assert!(!needs_replace(None, &[first()], 1.0, 1.0));
    }

    #[test]
    fn needs_replace_is_false_when_nothing_changed() {
        assert!(!needs_replace(Some(&[first()]), &[first()], 1.0, 1.0));
    }

    #[test]
    fn needs_replace_replaces_after_a_work_area_change() {
        assert!(needs_replace(Some(&[first()]), &[resized()], 1.0, 1.0));
    }

    #[test]
    fn needs_replace_replaces_when_a_monitor_disappears() {
        assert!(needs_replace(Some(&[first()]), &[], 1.0, 1.0));
    }

    #[test]
    fn needs_replace_replaces_when_a_monitor_appears() {
        assert!(needs_replace(
            Some(&[first()]),
            &[first(), second()],
            1.0,
            1.0
        ));
    }

    #[test]
    fn needs_replace_replaces_when_the_scale_changes() {
        assert!(needs_replace(None, &[first()], 1.5, 1.0));
    }

    #[test]
    fn needs_replace_ignores_a_scale_change_below_the_epsilon() {
        assert!(!needs_replace(Some(&[first()]), &[first()], 1.0000001, 1.0));
    }

    #[test]
    fn shown_change_keeps_a_shown_island_when_not_full_screen() {
        assert_eq!(shown_change(true, false, false), None);
    }

    #[test]
    fn shown_change_hides_the_island_on_full_screen() {
        assert_eq!(shown_change(true, true, false), Some(false));
    }

    #[test]
    fn shown_change_keeps_a_hidden_island_during_full_screen() {
        assert_eq!(shown_change(false, true, false), None);
    }

    #[test]
    fn shown_change_shows_the_island_when_full_screen_ends() {
        assert_eq!(shown_change(false, false, false), Some(true));
    }

    #[test]
    fn shown_change_hides_a_shown_island_the_user_hidden() {
        assert_eq!(shown_change(true, false, true), Some(false));
    }

    #[test]
    fn shown_change_keeps_a_hidden_island_the_user_hidden() {
        assert_eq!(shown_change(false, false, true), None);
    }

    #[test]
    fn shown_change_hides_a_shown_island_the_user_hidden_on_full_screen() {
        assert_eq!(shown_change(true, true, true), Some(false));
    }

    #[test]
    fn shown_change_keeps_a_hidden_island_the_user_hidden_on_full_screen() {
        assert_eq!(shown_change(false, true, true), None);
    }
}
