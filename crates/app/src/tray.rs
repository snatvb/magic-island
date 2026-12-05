use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::platform::{
    RUN_KEY, autostart_command, carry_over_autostart, disable_autostart, double_click_time,
    enable_autostart, set_window_shown,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::NORMAL_WINDOW;
use crate::placement::{Placed, paint_title_bar_once_created, show_in_front};
use crate::{AboutWindow, IslandTray, Theme};

pub const AUTOSTART_NAME: &str = "magic-island";
const OLD_AUTOSTART_NAME: &str = "agent-island";

#[cfg(windows)]
pub fn autostart_value(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

#[cfg(not(windows))]
pub fn autostart_value(exe: &Path) -> String {
    exe.display().to_string()
}

pub fn autostart_on(stored: Option<&str>, exe: &Path) -> bool {
    stored.is_some_and(|stored| stored.to_lowercase() == autostart_value(exe).to_lowercase())
}

pub fn carry_over_old_autostart() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if let Err(error) = carry_over_autostart(
        RUN_KEY,
        OLD_AUTOSTART_NAME,
        AUTOSTART_NAME,
        &autostart_value(&exe),
    ) {
        eprintln!("autostart carry over: {error}");
    }
}

pub fn read_autostart() -> bool {
    let stored = autostart_command(RUN_KEY, AUTOSTART_NAME).ok().flatten();
    std::env::current_exe().is_ok_and(|exe| autostart_on(stored.as_deref(), &exe))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconClick {
    First,
    Second,
}

#[derive(Default)]
pub struct ClickPairing {
    first_at: Option<Instant>,
}

impl ClickPairing {
    pub fn click(&mut self, now: Instant, window: Duration) -> IconClick {
        match self.first_at.take() {
            Some(first) if now.saturating_duration_since(first) <= window => IconClick::Second,
            _ => {
                self.first_at = Some(now);
                IconClick::First
            }
        }
    }

    pub fn expire(&mut self) {
        self.first_at = None;
    }
}

pub fn toggled_shown(shown: bool) -> bool {
    !shown
}

pub fn request_refresh(wake: &Sender<()>) {
    let _ = wake.send(());
}

#[derive(Default)]
pub struct IconClicks {
    pairing: Rc<RefCell<ClickPairing>>,
    single: Rc<Timer>,
}

impl IconClicks {
    pub fn click(
        &mut self,
        now: Instant,
        window: Duration,
        mut on_single: impl FnMut() + 'static,
        on_double: impl FnOnce(),
    ) {
        match self.pairing.borrow_mut().click(now, window) {
            IconClick::Second => {
                self.single.stop();
                on_double();
            }
            IconClick::First => {
                let pairing = Rc::clone(&self.pairing);
                self.single.start(TimerMode::SingleShot, window, move || {
                    pairing.borrow_mut().expire();
                    on_single();
                });
            }
        }
    }
}

fn wire_icon_clicks(tray: &IslandTray, open_settings: Rc<dyn Fn()>) {
    let clicks = Rc::new(RefCell::new(IconClicks::default()));
    let weak = tray.as_weak();
    tray.on_icon_clicked(move || {
        let window = double_click_time();
        let now = Instant::now();
        let toggle_weak = weak.clone();
        let open = Rc::clone(&open_settings);
        clicks.borrow_mut().click(
            now,
            window,
            move || {
                if let Some(tray) = toggle_weak.upgrade() {
                    let shown = toggled_shown(tray.get_island_shown());
                    tray.set_island_shown(shown);
                    tray.invoke_toggle_island(shown);
                }
            },
            move || open(),
        );
    });
}

pub fn wire_tray(
    tray: &IslandTray,
    placed: Rc<Cell<Option<Placed>>>,
    user_hidden: Rc<Cell<bool>>,
    wake: Sender<()>,
    about: Rc<RefCell<Option<AboutWindow>>>,
    open_settings: Rc<dyn Fn()>,
    open_usage: Rc<dyn Fn()>,
) {
    tray.on_toggle_island(move |shown| {
        user_hidden.set(!shown);
        if let Some(on_screen) = placed.get() {
            set_window_shown(on_screen.handle, shown);
        }
    });

    tray.on_refresh_limits(move || {
        request_refresh(&wake);
    });

    let tray_for_autostart = tray.as_weak();
    tray.on_toggle_autostart(move |on| {
        let outcome = std::env::current_exe().and_then(|exe| {
            if on {
                enable_autostart(RUN_KEY, AUTOSTART_NAME, &autostart_value(&exe))
            } else {
                disable_autostart(RUN_KEY, AUTOSTART_NAME)
            }
        });
        if let Err(error) = outcome {
            eprintln!("autostart: {error}");
            if let Some(tray) = tray_for_autostart.upgrade() {
                tray.set_autostart(read_autostart());
            }
        }
    });

    tray.on_open_about(move || {
        show_about(&about);
    });

    wire_icon_clicks(tray, Rc::clone(&open_settings));

    tray.on_open_settings(move || {
        open_settings();
    });

    tray.on_open_usage(move || {
        open_usage();
    });

    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
}

fn show_about(slot: &RefCell<Option<AboutWindow>>) {
    let mut slot = slot.borrow_mut();
    if slot.is_none() {
        NORMAL_WINDOW.store(true, Ordering::Relaxed);
        let created = AboutWindow::new();
        NORMAL_WINDOW.store(false, Ordering::Relaxed);
        match created {
            Ok(window) => {
                window.set_version(env!("CARGO_PKG_VERSION").into());
                let theme = window.global::<Theme>();
                paint_title_bar_once_created(
                    &window,
                    theme.get_ground(),
                    theme.get_label(),
                    theme.get_separator(),
                );
                *slot = Some(window);
            }
            Err(error) => {
                eprintln!("about: {error}");
                return;
            }
        }
    }
    if let Some(window) = slot.as_ref() {
        show_in_front(window.window());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::mpsc;

    const WINDOW: Duration = Duration::from_millis(500);

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn a_lone_click_is_a_first_click() {
        let mut pairing = ClickPairing::default();
        assert_eq!(pairing.click(Instant::now(), WINDOW), IconClick::First);
    }

    #[test]
    fn a_second_click_within_the_double_click_time_pairs() {
        let start = Instant::now();
        let mut pairing = ClickPairing::default();
        pairing.click(start, WINDOW);
        assert_eq!(pairing.click(after(start, 500), WINDOW), IconClick::Second);
    }

    #[test]
    fn a_second_click_after_the_double_click_time_starts_over() {
        let start = Instant::now();
        let mut pairing = ClickPairing::default();
        pairing.click(start, WINDOW);
        assert_eq!(pairing.click(after(start, 501), WINDOW), IconClick::First);
    }

    #[test]
    fn a_third_quick_click_starts_a_new_pair() {
        let start = Instant::now();
        let mut pairing = ClickPairing::default();
        pairing.click(start, WINDOW);
        pairing.click(after(start, 100), WINDOW);
        assert_eq!(pairing.click(after(start, 200), WINDOW), IconClick::First);
    }

    #[test]
    fn an_expired_first_click_does_not_pair() {
        let start = Instant::now();
        let mut pairing = ClickPairing::default();
        pairing.click(start, WINDOW);
        pairing.expire();
        assert_eq!(pairing.click(after(start, 100), WINDOW), IconClick::First);
    }

    fn exe() -> PathBuf {
        PathBuf::from(r"J:\x\magic-island.exe")
    }

    #[test]
    #[cfg(windows)]
    fn autostart_value_quotes_the_exe_path() {
        assert_eq!(autostart_value(&exe()), "\"J:\\x\\magic-island.exe\"");
    }

    #[test]
    fn no_stored_value_means_autostart_is_off() {
        assert!(!autostart_on(None, &exe()));
    }

    #[test]
    #[cfg(windows)]
    fn a_stored_value_equal_to_ours_means_autostart_is_on() {
        assert!(autostart_on(Some("\"J:\\x\\magic-island.exe\""), &exe()));
    }

    #[test]
    #[cfg(windows)]
    fn an_unquoted_stored_path_means_autostart_is_off() {
        assert!(!autostart_on(Some(r"J:\x\magic-island.exe"), &exe()));
    }

    #[test]
    fn a_stored_value_for_another_exe_means_autostart_is_off() {
        assert!(!autostart_on(
            Some("\"D:\\other\\magic-island.exe\""),
            &exe()
        ));
    }

    #[test]
    #[cfg(windows)]
    fn a_stored_path_that_differs_only_in_case_means_autostart_is_on() {
        let other_case = PathBuf::from(r"j:\x\MAGIC-ISLAND.EXE");
        assert!(autostart_on(
            Some("\"J:\\X\\magic-island.exe\""),
            &other_case
        ));
    }

    #[test]
    fn hiding_a_shown_island_shows_a_hidden_one() {
        assert!(!toggled_shown(true));
        assert!(toggled_shown(false));
    }

    #[test]
    fn the_refresh_menu_item_wakes_the_loop_exactly_once() {
        let (wake, woken) = mpsc::channel();
        request_refresh(&wake);
        assert_eq!(woken.try_recv(), Ok(()));
        assert!(woken.try_recv().is_err());
    }

    #[test]
    fn a_lone_click_leaves_the_single_click_timer_running() {
        let mut clicks = IconClicks::default();
        clicks.click(Instant::now(), WINDOW, || {}, || {});
        assert!(clicks.single.running());
        clicks.single.stop();
    }

    #[test]
    fn a_second_quick_click_stops_the_single_click_timer_and_opens_settings() {
        let start = Instant::now();
        let mut clicks = IconClicks::default();
        clicks.click(start, WINDOW, || {}, || {});
        let opened = Rc::new(Cell::new(false));
        let marked = Rc::clone(&opened);
        clicks.click(
            after(start, 100),
            WINDOW,
            || {},
            move || {
                marked.set(true);
            },
        );
        assert!(!clicks.single.running());
        assert!(opened.get());
    }
}
