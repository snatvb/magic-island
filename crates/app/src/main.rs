#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate magic_island_log;

mod sync_bridge;

use magic_island_ui_app::app_window::NORMAL_WINDOW;
use magic_island_ui_app::{app_window, compare_window, main_menu, settings_window, usage_window};
use magic_island_ui_island::control::IslandLink;
use magic_island_ui_island::*;
use magic_island_ui_kit::{palette, platform, update_hub};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app_window::{AppWindowParts, AppWindowSlot, Page};
use chrono::Local;
use hover_driver::HoverDriver;
use magic_island_engine::DataSource;
use magic_island_island::IslandSnapshot;
use magic_island_motion::Side;
use magic_island_protocol::DataEvent;
use slint::winit_030::winit::window::WindowAttributes;
use slint::{ComponentHandle, Timer, TimerMode};
use sync_bridge::{BridgeControl, Show, SyncBridge};

const TURN_TICK_EVERY: Duration = Duration::from_secs(1);
const DEMO_STEP_EVERY: Duration = Duration::from_secs(2);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    magic_island_log::install_panic_hook();
    let options = magic_island_store::cli::parse(std::env::args().skip(1))?;
    start_log(&options);
    log_line!("magic-island {} started", env!("CARGO_PKG_VERSION"));
    if options.dump_snapshot {
        return dump_snapshot(&options);
    }
    if let Some(dir) = &options.render_marketing {
        return magic_island_marketing::render(dir);
    }
    select_backend()?;
    let _instance = match platform::instance::claim_instance(&magic_island_store::instance_name(
        magic_island_store::settings_file(&options).as_deref(),
    )) {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => {
            log_line!("magic-island is already running with this settings file");
            return Ok(());
        }
        Err(error) => {
            log_line!("single instance check failed: {error}");
            None
        }
    };

    magic_island_store::carry_over_old_data(&options);
    if options.settings.is_none() {
        tray::carry_over_old_autostart();
    }
    let loaded = magic_island_store::settings_from_options(&options);
    if let Some(warning) = &loaded.warning {
        log_line!("{warning}");
    }
    let source = magic_island_engine::sources::source_from_options(&options, &loaded.settings)?;
    let speed_switches = source.speed_switches();
    let island = IslandWindow::new()?;
    font::apply_saved(&island, loaded.settings.font.as_deref());
    ring_palette::apply(&island, &palette::for_settings(&loaded.settings));
    agent_look::apply(&island, loaded.settings.grok_name);
    let odometers = Rc::new(bridge::IslandOdometers::default());
    let placed = Rc::new(Cell::new(None));
    placement::place_once_created(&island, loaded.settings.clone(), placed.clone())?;

    let save_to =
        magic_island_store::save_target(magic_island_store::settings_file(&options), &loaded);
    let settings = Rc::new(RefCell::new(loaded.settings.clone()));
    drag_hint::wire(&island, settings.clone(), save_to.clone());
    drag::wire_drag(&island, placed.clone(), settings.clone(), save_to.clone());
    let user_hidden = Rc::new(Cell::new(false));
    let _display_timer = display_watch::watch_display(
        &island,
        placed.clone(),
        settings.clone(),
        user_hidden.clone(),
    );

    let grow_island = island.as_weak();
    let grow_placed = placed.clone();
    island.on_expanded_size_changed(move || {
        if let Some(island) = grow_island.upgrade() {
            placement::grow_frame(&island, &grow_placed);
        }
    });

    let initial = if options.expanded {
        Side::Expanded
    } else {
        Side::Collapsed
    };
    let driver = Rc::new(HoverDriver::start(&island, initial, placed.clone()));
    let _presence_driver = presence_driver::PresenceDriver::start(&island);
    let notices = limit_notices::LimitNotices::start(limit_notices::NoticeHost::live(
        &island,
        driver.clone(),
        user_hidden.clone(),
        placed.clone(),
    ));
    if options.demo_notice {
        notices.start_demo();
    }

    let latest: Arc<Mutex<Option<IslandSnapshot>>> = Arc::new(Mutex::new(None));
    let switches = bridge::DisplaySwitches::new(speed_switches.clone());
    *switches.hidden_limits.borrow_mut() = loaded.settings.panel_limits.clone();

    let demo_width = options.demo_width;
    let weak = island.as_weak();
    let latest_for_data = latest.clone();
    let pending_apply = Arc::new(AtomicBool::new(false));
    let pending_for_data = pending_apply.clone();
    let usage_handle = usage_window::usage_handle();
    let usage_panel = usage_window::UsagePanel::new(usage_handle.clone());
    let usage_for_data = usage_handle.clone();
    let usage_for_machines = usage_handle.clone();
    let compare_handle = compare_window::compare_handle();
    let compare_panel = compare_window::ComparePanel::new(
        compare_handle.clone(),
        settings.clone(),
        magic_island_store::settings_file(&options),
    );
    let compare_for_data = compare_handle.clone();
    let backfill_urgency = source.backfill_urgency();
    let show: Show = Arc::new(move |snapshot| {
        if let Ok(mut guard) = latest_for_data.lock() {
            *guard = Some(snapshot);
        }
        if pending_for_data.swap(true, Ordering::AcqRel) {
            return;
        }
        let weak = weak.clone();
        let posted = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade() {
                window.invoke_snapshot_arrived();
            }
        });
        if posted.is_err() {
            pending_for_data.store(false, Ordering::Release);
        }
    });
    let sync_bridge = SyncBridge::new(
        latest.clone(),
        speed_switches.clone(),
        magic_island_engine::sources::clock_from_options(&options),
        show,
    );
    let source = source.with_peer_output(sync_bridge.peer_output());
    let bridge_for_data = sync_bridge.clone();
    let data_events = magic_island_engine::spawn_data_thread(
        source,
        magic_island_engine::Outputs {
            on_maintenance: |_source: &mut DataSource<Local>| {},
            on_snapshot: move |snapshot: IslandSnapshot| bridge_for_data.own_changed(snapshot),
            on_usage: move |report| {
                let usage_for_data = usage_for_data.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    usage_window::deliver(&usage_for_data, report);
                });
            },
            on_compare: move |report| {
                let compare_for_data = compare_for_data.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    compare_window::deliver(&compare_for_data, report);
                });
            },
        },
    )?;
    sync_bridge.connect_engine(data_events.clone());
    if let Some(file) = magic_island_store::shared_book_file(&options) {
        sync_bridge.keep_shared_settings_in(file);
    }
    sync_bridge.connect_usage(move |machine, parts| {
        let usage_for_machines = usage_for_machines.clone();
        let machine = machine.to_string();
        let _ = slint::invoke_from_event_loop(move || {
            usage_window::deliver_of_machine(&usage_for_machines, &machine, parts);
        });
    });
    usage_panel.attach_machines(
        Rc::new(BridgeControl(sync_bridge.clone())),
        settings.clone(),
    );
    sync_bridge.apply(&loaded.settings.sync);

    let island_link = IslandLink {
        island: island.as_weak(),
        placed: placed.clone(),
        switches: switches.clone(),
        odometers: odometers.clone(),
        clock: magic_island_engine::sources::clock_from_options(&options),
        latest: latest.clone(),
    };
    let settings_panel =
        settings_window::SettingsPanel::new(settings_window::SettingsPanelParams {
            island: Rc::new(island_link),
            settings: settings.clone(),
            settings_file: magic_island_store::settings_file(&options),
            data_events: data_events.clone(),
            latest: latest.clone(),
            speed: switches.speed.clone(),
            machines: Rc::new(BridgeControl(sync_bridge.clone())),
            table: settings_window::PriceTable::embedded(),
        });

    let apply_island = island.as_weak();
    let apply_settings = Rc::clone(&settings_panel);
    let apply_odometers = odometers.clone();
    let apply_latest = latest.clone();
    let apply_switches = switches.clone();
    let apply_clock = magic_island_engine::sources::clock_from_options(&options);
    let apply_pending = pending_apply.clone();
    let apply_usage = usage_handle.clone();
    let apply_alerts = settings.clone();
    island.on_snapshot_arrived(move || {
        if !apply_pending.swap(false, Ordering::AcqRel) {
            return;
        }
        let Some(snapshot) = apply_latest.lock().ok().and_then(|guard| guard.clone()) else {
            return;
        };
        let Some(island) = apply_island.upgrade() else {
            return;
        };
        let (collapsed, expanded) = apply_switches.views(&snapshot, apply_clock());
        if !demo_width {
            apply_odometers.show_collapsed(&island, &collapsed);
        }
        apply_odometers.show_expanded(&island, &expanded);
        usage_window::push_limits_of_all(&apply_usage, &snapshot, apply_clock());
        apply_settings.limits_arrived(&snapshot.limit_groups);
        let alerts = &apply_alerts.borrow().limit_alerts;
        notices.snapshot_arrived(&snapshot.limit_groups, alerts, apply_clock());
    });

    let demo_timer = Timer::default();
    if demo_width {
        let demo_island = island.as_weak();
        let demo_odometers = odometers.clone();
        let demo_step = Cell::new(0u32);
        demo_timer.start(TimerMode::Repeated, DEMO_STEP_EVERY, move || {
            if let Some(island) = demo_island.upgrade() {
                demo_odometers.show_collapsed(&island, &bridge::demo_view(demo_step.get()));
                demo_step.set(demo_step.get() + 1);
            }
        });
    }

    let clock = magic_island_engine::sources::clock_from_options(&options);
    let tick_island = island.as_weak();
    let tick_latest = latest.clone();
    let tick_driver = driver.clone();
    let tick_switches = switches.clone();
    let tick_odometers = odometers.clone();
    let tick_settings = Rc::clone(&settings_panel);
    let turn_timer = Timer::default();
    turn_timer.start(TimerMode::Repeated, TURN_TICK_EVERY, move || {
        tick_settings.keep_shared();
        sync_bridge.tick(tick_driver.side() == Side::Expanded);
        let Ok(guard) = tick_latest.lock() else {
            return;
        };
        let Some(snapshot) = guard.as_ref() else {
            return;
        };
        let Some(island) = tick_island.upgrade() else {
            return;
        };
        if bridge::needs_turn_tick(tick_driver.side(), snapshot) {
            tick_odometers.show_expanded(&island, &tick_switches.expanded(snapshot, clock()));
        }
    });

    let (wake_sender, wake_receiver) = mpsc::channel();
    let real_limits_running = !options.no_limits && options.fake_limits.is_none();
    if !options.no_limits {
        let sources = magic_island_engine::sources::limit_sources(&options, &loaded.settings);
        match &options.fake_limits {
            Some(path) => match magic_island_limit_fetch::read_first_fake_limits(path, &sources) {
                Ok((provider, windows)) => {
                    let _ = data_events.send(DataEvent::Limits {
                        provider,
                        windows,
                        problem: None,
                    });
                }
                Err(error) => log_line!("limits: {error}"),
            },
            None => {
                let refreshing_island = island.as_weak();
                let _limits_thread = magic_island_limit_fetch::spawn_limits_thread(
                    magic_island_limit_fetch::LimitsThread {
                        sources,
                        schedule: magic_island_limit_fetch::LimitsSchedule {
                            every: magic_island_limit_fetch::REFRESH_EVERY,
                            timings: magic_island_limit_fetch::FetchTimings::default(),
                        },
                        sink: data_events.clone(),
                        wake: wake_receiver,
                        shown: Box::new(move |provider| speed_switches.limits_shown(provider)),
                        fetching: Box::new(move |state: magic_island_limit_fetch::FetchState| {
                            let island = refreshing_island.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(island) = island.upgrade() {
                                    island.set_ring_refreshing(state.spins_ring());
                                }
                            });
                        }),
                    },
                )?;
            }
        }
    }

    let updates = update_hub::UpdateHub::new();
    let _update_timer = update_hub::start_ticks(&updates, settings.clone());
    let island_tray = if options.no_tray {
        None
    } else {
        Some(IslandTray::new()?)
    };
    if let Some(island_tray) = &island_tray {
        island_tray.set_can_refresh(real_limits_running);
        island_tray.set_autostart(tray::read_autostart());
        update::attach_tray(&updates, island_tray);
    }
    usage_panel.attach_sender(data_events.clone());
    compare_panel.attach_sender(data_events.clone());
    if real_limits_running {
        usage_panel.attach_wake(wake_sender.clone());
        settings_panel.attach_wake(wake_sender.clone());
    }
    let refresh_panel = Rc::clone(&usage_panel);
    island.on_refresh(move || {
        refresh_panel.refresh();
    });
    update::attach_island(&updates, &island);
    let app_windows = Rc::new(
        AppWindowSlot::new(AppWindowParts {
            usage: Rc::clone(&usage_panel),
            compare: Rc::clone(&compare_panel),
            settings: Rc::clone(&settings_panel),
            log_file: log_path(&options),
            updates,
            policy: Rc::new(platform::set_activation_policy),
        })
        .with_backfill_urgency(backfill_urgency),
    );
    let open_settings = app_windows.opener(Page::Settings);
    let open_usage = app_windows.opener(Page::Usage);
    let open_about = app_windows.opener(Page::About);
    let _main_menu = main_menu::install_for_windows(
        Rc::clone(&app_windows),
        Rc::clone(&open_about),
        Rc::clone(&open_settings),
    );
    let open_for_details = Rc::clone(&open_usage) as Rc<dyn Fn()>;
    island.on_open_details(move || {
        open_for_details();
    });
    let flip = Rc::new(bridge::HoverFlip {
        island: island.as_weak(),
        latest: latest.clone(),
        switches: switches.clone(),
        odometers: odometers.clone(),
        clock: magic_island_engine::sources::clock_from_options(&options),
    });
    let row_flip = Rc::clone(&flip);
    let row_fold = Rc::clone(&flip);
    island.on_shares_hover(move |hovered| flip.hovered(hovered));
    island.on_row_hover(move |id, hovered| row_flip.row_hovered(&id, hovered));
    island.on_row_fold(move |id| row_fold.row_folded(&id));
    if let Some(island_tray) = &island_tray {
        tray::wire_tray(
            island_tray,
            placed.clone(),
            user_hidden,
            wake_sender,
            open_about,
            open_settings,
            open_usage,
        );
    }

    if let Some(delay) = options.exit_after {
        Timer::single_shot(delay, || {
            let _ = slint::quit_event_loop();
        });
    }

    island.show()?;
    let ran = slint::run_event_loop_until_quit();
    settings_panel.flush_pending();
    settings_panel.keep_shared();
    ran?;
    drop(island_tray);
    drop(data_events);
    Ok(())
}

fn log_path(options: &magic_island_store::cli::Options) -> Option<PathBuf> {
    options
        .log_file
        .clone()
        .or_else(|| magic_island_store::log_file(|name| std::env::var_os(name)))
}

fn start_log(options: &magic_island_store::cli::Options) {
    if let Some(path) = log_path(options) {
        magic_island_log::start(&path);
    }
}

fn dump_snapshot(
    options: &magic_island_store::cli::Options,
) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = magic_island_store::settings_from_options(options);
    if let Some(warning) = &loaded.warning {
        log_line!("{warning}");
    }
    let mut source = magic_island_engine::sources::source_from_options(options, &loaded.settings)?;
    let report = source.cold_scan();
    log_line!("{}", magic_island_engine::cold_scan_message(&report));
    source.run_ledger_backfill_sync();
    source.capture_ledger_days();
    let limit_sources = magic_island_engine::sources::limit_sources(options, &loaded.settings);
    apply_dump_limits(options, &limit_sources, &mut source);
    print!(
        "{}",
        dump::render_snapshot(
            &source.snapshot(),
            loaded.settings.limit_ring,
            loaded.settings.outer_ring,
            loaded.settings.island_speed_window,
        )
    );
    Ok(())
}

fn apply_dump_limits(
    options: &magic_island_store::cli::Options,
    sources: &[magic_island_limit_fetch::LimitsSource],
    source: &mut DataSource<Local>,
) {
    if options.no_limits {
        return;
    }
    if let Some(path) = &options.fake_limits {
        match magic_island_limit_fetch::read_first_fake_limits(path, sources) {
            Ok((provider, windows)) => source.set_limits(provider, windows, None),
            Err(error) => log_line!("limits: {error}"),
        }
        return;
    }
    for limit_source in sources {
        let reading = magic_island_limit_fetch::read_once(
            limit_source,
            magic_island_limit_fetch::FetchTimings::default(),
        );
        source.set_limits(limit_source.provider, reading.windows, reading.problem);
    }
}

fn select_backend() -> Result<(), slint::PlatformError> {
    platform::with_event_loop(slint::BackendSelector::new())
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|attributes| {
            island_attributes(attributes, NORMAL_WINDOW.load(Ordering::Relaxed))
        })
        .select()
}

fn island_attributes(attributes: WindowAttributes, normal: bool) -> WindowAttributes {
    if normal {
        return attributes;
    }
    platform::overlay_attributes(attributes)
        .with_transparent(true)
        .with_active(false)
}
