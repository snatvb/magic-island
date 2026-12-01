#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod bridge;
mod cli;
mod config;
mod data;
mod dump;
mod limits;
mod placement;

use chrono::Local;
use data::{DataEvent, DataSource};
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::{ComponentHandle, Timer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = cli::parse(std::env::args().skip(1))?;
    if options.dump_snapshot {
        return dump_snapshot(&options);
    }
    select_backend()?;

    let source = config::source_from_options(&options)?;
    let island = IslandWindow::new()?;
    island.set_expanded(options.expanded);
    placement::place_once_created(&island)?;
    let resized = island.as_weak();
    island.on_content_size_changed(move || {
        if let Some(window) = resized.upgrade() {
            placement::fit_to_content(&window);
        }
    });

    let clock_options = options.clone();
    let weak = island.as_weak();
    let data_events = data::spawn_data_thread(source, move |snapshot| {
        let collapsed = bridge::collapsed_view(&snapshot);
        let clock = config::clock_from_options(&clock_options);
        let expanded = bridge::expanded_view(&snapshot, clock());
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade() {
                bridge::show_collapsed(&window, &collapsed);
                bridge::show_expanded(&window, &expanded);
            }
        });
    })?;

    if !options.no_limits {
        match &options.fake_limits {
            Some(path) => match limits::read_fake_limits(path) {
                Ok(windows) => {
                    let _ = data_events.send(DataEvent::Limits(windows));
                }
                Err(error) => eprintln!("limits: {error}"),
            },
            None => {
                let _limits_thread = limits::spawn_limits_thread(
                    find_claude_from_environment,
                    limits::REFRESH_EVERY,
                    limits::FetchTimings::default(),
                    data_events.clone(),
                )?;
            }
        }
    }

    if let Some(delay) = options.exit_after {
        Timer::single_shot(delay, || {
            let _ = slint::quit_event_loop();
        });
    }

    island.run()?;
    drop(data_events);
    Ok(())
}

fn dump_snapshot(options: &cli::Options) -> Result<(), Box<dyn std::error::Error>> {
    let mut source = config::source_from_options(options)?;
    let report = source.cold_scan();
    eprintln!("{}", data::cold_scan_message(source.root(), &report));
    apply_dump_limits(options, &mut source);
    print!("{}", dump::render_snapshot(&source.snapshot()));
    Ok(())
}

fn apply_dump_limits(options: &cli::Options, source: &mut DataSource<Local>) {
    if options.no_limits {
        return;
    }
    if let Some(path) = &options.fake_limits {
        match limits::read_fake_limits(path) {
            Ok(windows) => source.set_limits(windows),
            Err(error) => eprintln!("limits: {error}"),
        }
        return;
    }
    match find_claude_from_environment() {
        Some(command) => match limits::fetch_usage(&command, limits::FetchTimings::default()) {
            Ok(windows) => source.set_limits(windows),
            Err(error) => eprintln!("limits: {error}"),
        },
        None => eprintln!("limits: {}", limits::FetchError::NotFound),
    }
}

fn find_claude_from_environment() -> Option<limits::UsageCommand> {
    let program = limits::find_claude(
        std::env::var_os("PATH"),
        std::env::var_os("USERPROFILE"),
        |path| path.is_file(),
    )?;
    Some(limits::UsageCommand::claude(program, std::env::temp_dir()))
}

fn select_backend() -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(|attributes| {
            attributes
                .with_skip_taskbar(true)
                .with_transparent(true)
                .with_active(false)
        })
        .select()
}
