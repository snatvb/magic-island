use super::*;
use crate::SettingsState;
use crate::compare_window::{ComparePanel, compare_handle};
use crate::island_link_tests::{IslandParts, SyncOff, panel_with_machines, shares_nothing};
use crate::settings_window::MachinesControl;
use crate::usage_window::usage_handle;
use chrono::Utc;
use magic_island_protocol::{
    Clock, DataEvent, HubStatus, MachineWish, SpeedWindowSwitches, WishRefusal, Wishes,
};
use magic_island_settings::Settings;
use magic_island_settings::SyncSettings;
use magic_island_ui_island::IslandWindow;
use magic_island_ui_island::bridge::{DisplaySwitches, IslandOdometers};
use magic_island_update::Version;
use slint::Model;
use slint::platform::{WindowAdapter, WindowEvent};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

const OPUS_OWN: &str = "[prices.\"claude-opus-5\"]\ninput = 5.0\noutput = 25.0\ncache_read = 0.5\ncache_write_5m = 6.25\ncache_write_1h = 10.0\n";

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        let path = std::env::temp_dir().join(format!(
            "magic-island-app-window-{name}-{}.toml",
            std::process::id()
        ));
        std::fs::write(&path, OPUS_OWN).unwrap();
        Scratch { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

type PolicyLog = Rc<RefCell<Vec<ActivationPolicy>>>;

fn slot_with_settings(path: &std::path::Path) -> Rc<AppWindowSlot> {
    slot_with_policy_log(path).0
}

fn slot_with_policy_log(path: &std::path::Path) -> (Rc<AppWindowSlot>, PolicyLog) {
    slot_with_machines(path, Rc::new(SyncOff))
}

fn slot_with_machines(
    path: &std::path::Path,
    machines: Rc<dyn MachinesControl>,
) -> (Rc<AppWindowSlot>, PolicyLog) {
    magic_island_ui_kit::test_platform::install();
    let policies: PolicyLog = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&policies);
    let (events, _received) = mpsc::channel::<DataEvent>();
    let settings = Rc::new(RefCell::new(
        magic_island_store::load_settings(Some(path)).settings,
    ));
    let settings_panel = panel_with_machines(
        IslandParts {
            island: slint::Weak::default(),
            placed: Rc::new(Cell::new(None)),
            switches: DisplaySwitches::new(SpeedWindowSwitches::default()),
            clock: Box::new(Utc::now) as Clock,
            odometers: Rc::new(IslandOdometers::default()),
        },
        Rc::clone(&settings),
        Some(path.to_path_buf()),
        events,
        Arc::new(Mutex::new(None)),
        machines,
    );
    let compare = ComparePanel::new(
        compare_handle(),
        Rc::clone(&settings),
        Some(path.to_path_buf()),
    );
    let slot = Rc::new(AppWindowSlot::new(AppWindowParts {
        usage: usage_handle_panel(),
        compare,
        settings: settings_panel,
        log_file: None,
        updates: UpdateHub::new(),
        policy: Rc::new(move |policy| recorded.borrow_mut().push(policy)),
    }));
    (slot, policies)
}

fn usage_handle_panel() -> Rc<UsagePanel> {
    UsagePanel::new(usage_handle())
}

fn shown_page(slot: &AppWindowSlot) -> Option<Page> {
    slot.window.borrow().as_ref().map(AppWindow::get_page)
}

fn last_shown_window(
    slot: &AppWindowSlot,
) -> Option<Rc<slint::platform::software_renderer::MinimalSoftwareWindow>> {
    slot.window.borrow().as_ref()?;
    magic_island_ui_kit::test_platform::last_window()
}

#[test]
fn opening_settings_after_usage_reuses_the_one_window() {
    let scratch = Scratch::new("reuse");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::Usage);
    let first = last_shown_window(&slot).expect("the usage page opened a window");
    slot.open(Page::Settings);
    let second = last_shown_window(&slot).expect("the settings page keeps the window");
    assert!(Rc::ptr_eq(&first, &second), "a second window was created");
    assert_eq!(shown_page(&slot), Some(Page::Settings));
}

#[test]
fn the_sidebar_settings_click_flushes_a_pending_edit() {
    let scratch = Scratch::new("sidebar-flush");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::Settings);
    let shown = slot.window.borrow();
    let window = shown.as_ref().expect("the settings page opened a window");
    window
        .global::<SettingsState>()
        .invoke_field_edited(0, 0, "6".into());
    window.invoke_page_chosen(Page::Settings);
    let saved = Settings::from_toml(&std::fs::read_to_string(&scratch.path).unwrap()).unwrap();
    assert_eq!(
        saved.prices["claude-opus-5"].as_custom().unwrap().input,
        6.0,
        "the sidebar click did not flush the pending edit"
    );
}

#[test]
fn the_sidebar_prices_click_flushes_a_pending_edit() {
    let scratch = Scratch::new("sidebar-prices-flush");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::Settings);
    let shown = slot.window.borrow();
    let window = shown.as_ref().expect("the settings page opened a window");
    window
        .global::<SettingsState>()
        .invoke_field_edited(0, 0, "6".into());
    window.invoke_page_chosen(Page::Prices);
    let saved = Settings::from_toml(&std::fs::read_to_string(&scratch.path).unwrap()).unwrap();
    assert_eq!(
        saved.prices["claude-opus-5"].as_custom().unwrap().input,
        6.0,
        "the prices click did not flush the pending edit"
    );
}

#[test]
fn closing_empties_the_slot_on_the_next_event_loop_turn() {
    let scratch = Scratch::new("close-empty");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::Usage);
    let window = last_shown_window(&slot).expect("the usage page opened a window");
    window.window().dispatch_event(WindowEvent::CloseRequested);
    slint::platform::update_timers_and_animations();
    assert!(
        slot.window.borrow().is_none(),
        "the closed window is still in the slot"
    );
}

#[test]
fn opening_the_window_makes_the_app_regular() {
    let scratch = Scratch::new("policy-open");
    let (slot, policies) = slot_with_policy_log(&scratch.path);
    slot.open(Page::Usage);
    assert_eq!(*policies.borrow(), vec![ActivationPolicy::Regular]);
}

#[test]
fn closing_the_window_returns_the_app_to_accessory() {
    let scratch = Scratch::new("policy-close");
    let (slot, policies) = slot_with_policy_log(&scratch.path);
    slot.open(Page::Usage);
    let window = last_shown_window(&slot).expect("the usage page opened a window");
    window.window().dispatch_event(WindowEvent::CloseRequested);
    slint::platform::update_timers_and_animations();
    assert_eq!(
        *policies.borrow(),
        vec![ActivationPolicy::Regular, ActivationPolicy::Accessory]
    );
}

#[test]
fn the_close_command_closes_the_window_like_its_button() {
    let scratch = Scratch::new("close-command");
    let (slot, policies) = slot_with_policy_log(&scratch.path);
    slot.open(Page::Usage);
    slot.close_window();
    slint::platform::update_timers_and_animations();
    assert!(
        slot.window.borrow().is_none(),
        "the close command left the window in the slot"
    );
    assert_eq!(
        *policies.borrow(),
        vec![ActivationPolicy::Regular, ActivationPolicy::Accessory]
    );
}

#[test]
fn opening_after_close_creates_a_new_window() {
    let scratch = Scratch::new("close-reopen");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::Usage);
    let first = last_shown_window(&slot).expect("the usage page opened a window");
    first.window().dispatch_event(WindowEvent::CloseRequested);
    slint::platform::update_timers_and_animations();
    slot.open(Page::Settings);
    let second = last_shown_window(&slot).expect("a new window opened");
    assert!(!Rc::ptr_eq(&first, &second), "the closed window was reused");
}

#[test]
fn the_about_page_shows_the_version_line() {
    let scratch = Scratch::new("about");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::About);
    let line = slot
        .window
        .borrow()
        .as_ref()
        .map(|window| window.get_version_line().to_string());
    assert_eq!(
        line,
        Some(crate::about::version_line(
            env!("CARGO_PKG_VERSION"),
            option_env!("MAGIC_ISLAND_COMMIT"),
        ))
    );
}

#[test]
fn the_details_link_opens_the_usage_page() {
    let scratch = Scratch::new("details");
    let slot = slot_with_settings(&scratch.path);
    let island = IslandWindow::new().expect("island on the software platform");
    let open = slot.opener(Page::Usage);
    island.on_open_details(move || {
        open();
    });
    island.invoke_open_details();
    assert_eq!(shown_page(&slot), Some(Page::Usage));
}

#[test]
fn the_save_status_shows_on_settings_prices_appearance_and_labs_only() {
    let scratch = Scratch::new("status");
    let slot = slot_with_settings(&scratch.path);
    let cases = [
        (Page::Usage, false),
        (Page::Settings, true),
        (Page::Prices, true),
        (Page::Appearance, true),
        (Page::Labs, true),
        (Page::About, false),
    ];
    for (page, shown) in cases {
        slot.open(page);
        let window_slot = slot.window.borrow();
        let window = window_slot.as_ref().expect("the page opened a window");
        let state = window.global::<SettingsState>();
        state.set_status("".into());
        state.set_status_ok(true);
        let without = magic_island_ui_kit::test_platform::render_last_window_to_buffer(880, 660);
        state.set_status("Not saved: settings.toml is read-only".into());
        state.set_status_ok(false);
        let with = magic_island_ui_kit::test_platform::render_last_window_to_buffer(880, 660);
        assert_eq!(without != with, shown, "the status line on {page:?}");
    }
}

fn sidebar_label(window: &AppWindow, index: usize) -> String {
    window
        .get_sidebar()
        .row_data(index)
        .expect("the sidebar has this entry")
        .label
        .to_string()
}

#[test]
fn each_sidebar_entry_opens_the_page_its_label_names() {
    let scratch = Scratch::new("sidebar-labels");
    let slot = slot_with_settings(&scratch.path);
    slot.open(Page::Usage);
    let shown = slot.window.borrow();
    let window = shown.as_ref().expect("the usage page opened a window");
    let entries = [
        ("Usage", Page::Usage),
        ("Compare", Page::Compare),
        ("Settings", Page::Settings),
        ("Prices", Page::Prices),
        ("Appearance", Page::Appearance),
        ("Labs", Page::Labs),
        ("About", Page::About),
    ];
    for (index, (label, page)) in entries.into_iter().enumerate() {
        assert_eq!(sidebar_label(window, index), label, "sidebar entry {index}");
        window.invoke_choose_page(index as i32);
        assert_eq!(window.get_page(), page, "sidebar entry {index} ({label})");
    }
}

#[test]
fn the_usage_page_raises_backfill_urgency_until_another_page_or_close() {
    let scratch = Scratch::new("urgency");
    let slot = slot_with_settings(&scratch.path);
    let urgency = slot.backfill_urgency.clone();
    let choose = |index: i32| {
        let shown = slot.window.borrow();
        shown
            .as_ref()
            .expect("the usage window is open")
            .invoke_choose_page(index);
    };
    slot.open(Page::Usage);
    assert!(urgency.urgent(), "the usage page did not raise urgency");
    choose(1);
    assert!(!urgency.urgent(), "the settings page kept urgency");
    choose(0);
    assert!(
        urgency.urgent(),
        "the usage page again did not raise urgency"
    );
    slot.close_window();
    slint::platform::update_timers_and_animations();
    assert!(!urgency.urgent(), "closing kept urgency");
}

#[derive(Default)]
struct CountedStatus(Cell<usize>);

shares_nothing!(CountedStatus);

impl MachinesControl for CountedStatus {
    fn apply(&self, _sync: &SyncSettings) {}

    fn recount(&self) {}

    fn status(&self) -> Option<HubStatus> {
        self.0.set(self.0.get() + 1);
        None
    }

    fn want(&self, _host: &str, _wish: MachineWish) -> Result<(), WishRefusal> {
        Err(WishRefusal::NotReachable)
    }

    fn take_wishes(&self) -> Wishes {
        Wishes::default()
    }

    fn newest_version(&self) -> Version {
        Version {
            major: 0,
            minor: 14,
            patch: 0,
        }
    }
}

#[test]
fn machines_are_watched_only_while_the_labs_page_is_on_the_screen() {
    let scratch = Scratch::new("machines-watched");
    let machines = Rc::new(CountedStatus::default());
    let (slot, _) = slot_with_machines(&scratch.path, machines.clone());
    let asked_in_three_seconds = || {
        machines.0.set(0);
        for _ in 0..3 {
            magic_island_ui_kit::test_platform::advance_time(Duration::from_secs(1));
        }
        machines.0.get()
    };
    let sidebar_click = |index| {
        let shown = slot.window.borrow();
        shown.as_ref().unwrap().invoke_choose_page(index);
    };
    for (index, page) in [
        Page::Usage,
        Page::Compare,
        Page::Settings,
        Page::Prices,
        Page::Appearance,
        Page::About,
    ]
    .into_iter()
    .enumerate()
    {
        machines.0.set(0);
        slot.open(page);
        assert_eq!(machines.0.get(), 0, "{page:?}");
        assert_eq!(asked_in_three_seconds(), 0, "{page:?}");
        if index % 2 == 0 {
            slot.open(Page::Labs);
        } else {
            sidebar_click(5);
        }
        assert_eq!(machines.0.get(), 1, "labs after {page:?}");
        assert_eq!(asked_in_three_seconds(), 3, "labs after {page:?}");
    }
    sidebar_click(0);
    assert_eq!(asked_in_three_seconds(), 0, "a sidebar click left labs");
    slot.open(Page::Labs);
    let closed_but_alive = slot.window.borrow().as_ref().map(AppWindow::clone_strong);
    slot.close_window();
    assert!(closed_but_alive.is_some());
    assert_eq!(asked_in_three_seconds(), 0, "the window is closed");
}
