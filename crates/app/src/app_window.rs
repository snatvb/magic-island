use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::atomic::Ordering;
use std::time::Duration;

use slint::{CloseRequestResponse, ComponentHandle, Timer};

use crate::AppWindow;
use crate::NORMAL_WINDOW;
use crate::Theme;
use crate::placement::{paint_title_bar_once_created, show_in_front};
use crate::settings_window::SettingsPanel;
use crate::usage_window::{UsagePanel, new_usage_window};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Usage,
    Settings,
    Prices,
    Appearance,
    About,
}

impl Page {
    pub fn from_index(index: i32) -> Option<Page> {
        match index {
            0 => Some(Page::Usage),
            1 => Some(Page::Settings),
            2 => Some(Page::Prices),
            3 => Some(Page::Appearance),
            4 => Some(Page::About),
            _ => None,
        }
    }
}

pub struct AppWindowSlot {
    window: Rc<RefCell<Option<AppWindow>>>,
    usage: Rc<UsagePanel>,
    settings: Rc<SettingsPanel>,
}

impl AppWindowSlot {
    pub fn new(usage: Rc<UsagePanel>, settings: Rc<SettingsPanel>) -> AppWindowSlot {
        AppWindowSlot {
            window: Rc::new(RefCell::new(None)),
            usage,
            settings,
        }
    }

    pub fn open(&self, page: Page) {
        if self.window.borrow().is_none() {
            let Some(window) = self.create() else {
                return;
            };
            *self.window.borrow_mut() = Some(window);
        }
        let shown = self.window.borrow();
        let Some(window) = shown.as_ref() else {
            return;
        };
        window.set_page(page as i32);
        show_in_front(window.window());
        became_visible(window, page, &self.usage, &self.settings);
    }

    pub fn opener(self: &Rc<Self>, page: Page) -> Rc<dyn Fn()> {
        let slot = Rc::clone(self);
        Rc::new(move || slot.open(page))
    }

    fn create(&self) -> Option<AppWindow> {
        NORMAL_WINDOW.store(true, Ordering::Relaxed);
        let created = new_usage_window();
        NORMAL_WINDOW.store(false, Ordering::Relaxed);
        let window = match created {
            Ok(window) => window,
            Err(error) => {
                log_line!("app window: {error}");
                return None;
            }
        };
        self.usage.attach(&window);
        self.settings.attach(&window);
        self.settings.apply_font_to_window(&window);
        let theme = window.global::<Theme>();
        paint_title_bar_once_created(
            &window,
            theme.get_ground(),
            theme.get_label(),
            theme.get_separator(),
        );
        self.wire_page_chosen(&window);
        self.wire_close(&window);
        Some(window)
    }

    fn wire_page_chosen(&self, window: &AppWindow) {
        let weak = window.as_weak();
        let usage = Rc::clone(&self.usage);
        let settings = Rc::clone(&self.settings);
        window.on_page_chosen(move |index| {
            let (Some(window), Some(page)) = (weak.upgrade(), Page::from_index(index)) else {
                return;
            };
            became_visible(&window, page, &usage, &settings);
        });
    }

    fn wire_close(&self, window: &AppWindow) {
        let slot: Weak<RefCell<Option<AppWindow>>> = Rc::downgrade(&self.window);
        window.window().on_close_requested(move || {
            let slot = slot.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(slot) = slot.upgrade() {
                    slot.borrow_mut().take();
                }
            });
            CloseRequestResponse::HideWindow
        });
    }
}

fn became_visible(window: &AppWindow, page: Page, usage: &UsagePanel, settings: &SettingsPanel) {
    match page {
        Page::Usage => usage.open(window),
        Page::Settings | Page::Prices => settings.open(),
        Page::About => window.set_version(env!("CARGO_PKG_VERSION").into()),
        Page::Appearance => {}
    }
}

#[cfg(test)]
mod tests;
