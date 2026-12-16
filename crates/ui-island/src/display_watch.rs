use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use magic_island_settings::Settings;
use magic_island_ui_kit::platform::{
    Monitor, foreground_window_facts, is_fullscreen, monitor_bounds_at, monitors, set_window_shown,
    window_shown,
};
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
    use magic_island_shared::screen::ScreenRect;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn monitor(name: &str, work_area: ScreenRect) -> Monitor {
        magic_island_ui_kit::test_platform::monitor(name, work_area, true)
    }

    fn first() -> Monitor {
        monitor("\\\\.\\DISPLAY1", rect(0, 0, 1920, 1040))
    }

    fn resized() -> Monitor {
        monitor("\\\\.\\DISPLAY1", rect(0, 0, 1920, 1000))
    }

    fn second() -> Monitor {
        magic_island_ui_kit::test_platform::monitor(
            "\\\\.\\DISPLAY2",
            rect(1920, 0, 4480, 1400),
            false,
        )
    }

    #[test]
    fn needs_replace_follows_display_and_scale_changes() {
        let rows = [
            (
                "first tick, same scale",
                None,
                vec![first()],
                1.0,
                1.0,
                false,
            ),
            (
                "nothing changed",
                Some(vec![first()]),
                vec![first()],
                1.0,
                1.0,
                false,
            ),
            (
                "work area changed",
                Some(vec![first()]),
                vec![resized()],
                1.0,
                1.0,
                true,
            ),
            (
                "monitor disappeared",
                Some(vec![first()]),
                vec![],
                1.0,
                1.0,
                true,
            ),
            (
                "monitor appeared",
                Some(vec![first()]),
                vec![first(), second()],
                1.0,
                1.0,
                true,
            ),
            (
                "scale changed on first tick",
                None,
                vec![first()],
                1.5,
                1.0,
                true,
            ),
            (
                "scale change below epsilon",
                Some(vec![first()]),
                vec![first()],
                1.0000001,
                1.0,
                false,
            ),
        ];
        for (name, seen, current, scale, placed_scale, expected) in rows {
            assert_eq!(
                needs_replace(seen.as_deref(), &current, scale, placed_scale),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn shown_change_follows_full_screen_and_user_hide() {
        let rows = [
            ("shown, not full screen", true, false, false, None),
            ("shown, full screen", true, true, false, Some(false)),
            ("hidden, full screen", false, true, false, None),
            ("hidden, full screen ends", false, false, false, Some(true)),
            ("shown, user hid it", true, false, true, Some(false)),
            ("hidden, user hid it", false, false, true, None),
            (
                "shown, full screen, user hid it",
                true,
                true,
                true,
                Some(false),
            ),
            ("hidden, full screen, user hid it", false, true, true, None),
        ];
        for (name, shown, full_screen, user_hidden, expected) in rows {
            assert_eq!(
                shown_change(shown, full_screen, user_hidden),
                expected,
                "{name}"
            );
        }
    }
}
