use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use magic_island_shared::activation::ActivationPolicy;
use slint::platform::WindowEvent;
use slint::{CloseRequestResponse, ComponentHandle, Timer};

pub use crate::AppPage as Page;
use crate::AppWindow;
use crate::Theme;
use crate::about;
use crate::compare_window::ComparePanel;
use crate::settings_window::SettingsPanel;
use crate::usage_window::{UsagePanel, new_usage_window};
use magic_island_protocol::BackfillUrgency;
use magic_island_ui_kit::update_hub::UpdateHub;
use magic_island_ui_kit::window::{paint_title_bar_once_created, show_in_front};

pub static NORMAL_WINDOW: AtomicBool = AtomicBool::new(false);

mod input_log;

pub struct AppWindowParts {
    pub usage: Rc<UsagePanel>,
    pub compare: Rc<ComparePanel>,
    pub settings: Rc<SettingsPanel>,
    pub log_file: Option<PathBuf>,
    pub updates: UpdateHub,
    pub policy: Rc<dyn Fn(ActivationPolicy)>,
}

pub struct AppWindowSlot {
    window: Rc<RefCell<Option<AppWindow>>>,
    usage: Rc<UsagePanel>,
    compare: Rc<ComparePanel>,
    settings: Rc<SettingsPanel>,
    log_file: Option<PathBuf>,
    updates: UpdateHub,
    policy: Rc<dyn Fn(ActivationPolicy)>,
    backfill_urgency: BackfillUrgency,
}

impl AppWindowSlot {
    pub fn new(parts: AppWindowParts) -> AppWindowSlot {
        AppWindowSlot {
            window: Rc::new(RefCell::new(None)),
            usage: parts.usage,
            compare: parts.compare,
            settings: parts.settings,
            log_file: parts.log_file,
            updates: parts.updates,
            policy: parts.policy,
            backfill_urgency: BackfillUrgency::default(),
        }
    }

    pub fn with_backfill_urgency(mut self, urgency: BackfillUrgency) -> AppWindowSlot {
        self.backfill_urgency = urgency;
        self
    }

    pub fn close_window(&self) {
        if let Some(window) = self.window.borrow().as_ref() {
            window.window().dispatch_event(WindowEvent::CloseRequested);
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
        log_line!("app window: opened on {page:?}");
        window.set_page(page);
        note_page(&self.backfill_urgency, Some(page));
        (self.policy)(ActivationPolicy::for_window(true));
        show_in_front(window);
        became_visible(window, page, &self.usage, &self.compare, &self.settings);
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
        self.compare.attach(&window);
        self.settings.attach(&window);
        self.settings.apply_font_to_window(&window);
        let theme = window.global::<Theme>();
        paint_title_bar_once_created(
            &window,
            theme.get_ground(),
            theme.get_label(),
            theme.get_separator(),
        );
        about::attach(&window, self.log_file.clone());
        crate::update::attach_about(&self.updates, &window);
        self.wire_page_chosen(&window);
        self.wire_close(&window);
        input_log::watch(&window);
        Some(window)
    }

    fn wire_page_chosen(&self, window: &AppWindow) {
        let weak = window.as_weak();
        let usage = Rc::clone(&self.usage);
        let compare = Rc::clone(&self.compare);
        let settings = Rc::clone(&self.settings);
        let urgency = self.backfill_urgency.clone();
        window.on_page_chosen(move |page| {
            log_line!("app window: page chosen {page:?}");
            let Some(window) = weak.upgrade() else {
                return;
            };
            note_page(&urgency, Some(page));
            became_visible(&window, page, &usage, &compare, &settings);
        });
    }

    fn wire_close(&self, window: &AppWindow) {
        let slot: Weak<RefCell<Option<AppWindow>>> = Rc::downgrade(&self.window);
        let policy = Rc::clone(&self.policy);
        let urgency = self.backfill_urgency.clone();
        let settings = Rc::clone(&self.settings);
        window.window().on_close_requested(move || {
            note_page(&urgency, None);
            settings.watch_machines(false);
            let slot = slot.clone();
            let policy = Rc::clone(&policy);
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(slot) = slot.upgrade() {
                    slot.borrow_mut().take();
                    policy(ActivationPolicy::for_window(false));
                }
            });
            CloseRequestResponse::HideWindow
        });
    }
}

fn usage_shown(page: Option<Page>) -> bool {
    page == Some(Page::Usage)
}

fn note_page(urgency: &BackfillUrgency, page: Option<Page>) {
    urgency.set(usage_shown(page));
}

fn became_visible(
    window: &AppWindow,
    page: Page,
    usage: &UsagePanel,
    compare: &ComparePanel,
    settings: &SettingsPanel,
) {
    match page {
        Page::Usage => usage.open(window),
        Page::Compare => compare.open(window),
        Page::Settings | Page::Prices | Page::Labs => settings.open(),
        Page::Appearance | Page::About => {}
    }
    settings.watch_machines(page == Page::Labs);
}

#[cfg(test)]
mod tests;
