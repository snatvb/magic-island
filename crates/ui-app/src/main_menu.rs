use std::cell::RefCell;
use std::rc::Rc;

use magic_island_shared::menu::MenuCommand;

use crate::app_window::AppWindowSlot;
use magic_island_ui_kit::actions;
use magic_island_ui_kit::platform::{self, MainMenu};

pub trait MenuTargets {
    fn show_about(&self);
    fn show_settings(&self);
    fn close_window(&self);
    fn quit(&self);
}

thread_local! {
    static TARGETS: RefCell<Option<Rc<dyn MenuTargets>>> = const { RefCell::new(None) };
}

pub fn install_for_windows(
    windows: Rc<AppWindowSlot>,
    about: Rc<dyn Fn()>,
    settings: Rc<dyn Fn()>,
) -> Option<MainMenu> {
    install(Rc::new(WindowMenuTargets {
        windows,
        about,
        settings,
    }))
}

fn install(targets: Rc<dyn MenuTargets>) -> Option<MainMenu> {
    TARGETS.with_borrow_mut(|slot| *slot = Some(targets));
    platform::install_main_menu(Box::new(|command| {
        let _ = slint::invoke_from_event_loop(move || deliver(command));
    }))
}

fn deliver(command: MenuCommand) {
    let Some(targets) = TARGETS.with_borrow(Option::clone) else {
        return;
    };
    dispatch(command, targets.as_ref());
}

pub fn dispatch(command: MenuCommand, targets: &dyn MenuTargets) {
    match command {
        MenuCommand::About => targets.show_about(),
        MenuCommand::Settings => targets.show_settings(),
        MenuCommand::CloseWindow => targets.close_window(),
        MenuCommand::Quit => targets.quit(),
    }
}

struct WindowMenuTargets {
    windows: Rc<AppWindowSlot>,
    about: Rc<dyn Fn()>,
    settings: Rc<dyn Fn()>,
}

impl MenuTargets for WindowMenuTargets {
    fn show_about(&self) {
        (self.about)();
    }

    fn show_settings(&self) {
        (self.settings)();
    }

    fn close_window(&self) {
        self.windows.close_window();
    }

    fn quit(&self) {
        actions::quit_app();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        calls: RefCell<Vec<&'static str>>,
    }

    impl MenuTargets for Recorder {
        fn show_about(&self) {
            self.calls.borrow_mut().push("about");
        }

        fn show_settings(&self) {
            self.calls.borrow_mut().push("settings");
        }

        fn close_window(&self) {
            self.calls.borrow_mut().push("close");
        }

        fn quit(&self) {
            self.calls.borrow_mut().push("quit");
        }
    }

    #[test]
    fn each_menu_command_reaches_its_target_once() {
        let cases = [
            (MenuCommand::About, "about"),
            (MenuCommand::Settings, "settings"),
            (MenuCommand::CloseWindow, "close"),
            (MenuCommand::Quit, "quit"),
        ];
        for (command, expected) in cases {
            let recorder = Recorder::default();
            dispatch(command, &recorder);
            assert_eq!(*recorder.calls.borrow(), vec![expected], "{command:?}");
        }
    }
}
