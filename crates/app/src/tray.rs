use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

use agent_island_win::{
    RUN_KEY, autostart_command, disable_autostart, enable_autostart, set_window_shown,
};
use slint::ComponentHandle;

use crate::NORMAL_WINDOW;
use crate::placement::{Placed, paint_title_bar_once_created};
use crate::{AboutWindow, IslandTray, Theme};

pub const AUTOSTART_NAME: &str = "agent-island";

pub fn autostart_value(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

pub fn autostart_on(stored: Option<&str>, exe: &Path) -> bool {
    stored == Some(autostart_value(exe).as_str())
}

pub fn read_autostart() -> bool {
    let stored = autostart_command(RUN_KEY, AUTOSTART_NAME).ok().flatten();
    std::env::current_exe().is_ok_and(|exe| autostart_on(stored.as_deref(), &exe))
}

pub fn wire_tray(
    tray: &IslandTray,
    placed: Rc<Cell<Option<Placed>>>,
    user_hidden: Rc<Cell<bool>>,
    wake: Sender<()>,
    about: Rc<RefCell<Option<AboutWindow>>>,
    open_settings: Rc<dyn Fn()>,
) {
    tray.on_toggle_island(move |shown| {
        user_hidden.set(!shown);
        if let Some(on_screen) = placed.get() {
            set_window_shown(on_screen.handle, shown);
        }
    });

    tray.on_refresh_limits(move || {
        let _ = wake.send(());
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

    tray.on_open_settings(move || {
        open_settings();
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
                paint_title_bar_once_created(&window, theme.get_ground(), theme.get_label());
                *slot = Some(window);
            }
            Err(error) => {
                eprintln!("about: {error}");
                return;
            }
        }
    }
    if let Some(window) = slot.as_ref() {
        let _ = window.show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn exe() -> PathBuf {
        PathBuf::from(r"J:\x\agent-island.exe")
    }

    #[test]
    fn autostart_value_quotes_the_exe_path() {
        assert_eq!(autostart_value(&exe()), "\"J:\\x\\agent-island.exe\"");
    }

    #[test]
    fn no_stored_value_means_autostart_is_off() {
        assert!(!autostart_on(None, &exe()));
    }

    #[test]
    fn a_stored_value_equal_to_ours_means_autostart_is_on() {
        assert!(autostart_on(Some("\"J:\\x\\agent-island.exe\""), &exe()));
    }

    #[test]
    fn an_unquoted_stored_path_means_autostart_is_off() {
        assert!(!autostart_on(Some(r"J:\x\agent-island.exe"), &exe()));
    }

    #[test]
    fn a_stored_value_for_another_exe_means_autostart_is_off() {
        assert!(!autostart_on(
            Some("\"D:\\other\\agent-island.exe\""),
            &exe()
        ));
    }
}
