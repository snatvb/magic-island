#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod bridge;
mod cli;
mod config;
mod data;
mod dump;
mod placement;

use agent_island_core::money::format_usd;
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
    island.set_amount(format_usd(0.0).into());
    placement::place_once_created(&island)?;

    let weak = island.as_weak();
    let _data_events = data::spawn_data_thread(source, move |snapshot| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = weak.upgrade() {
                let amount = format_usd(bridge::collapsed_amount(&snapshot.collapsed));
                window.set_amount(amount.into());
            }
        });
    })?;

    if let Some(delay) = options.exit_after {
        Timer::single_shot(delay, || {
            let _ = slint::quit_event_loop();
        });
    }

    island.run()?;
    Ok(())
}

fn dump_snapshot(options: &cli::Options) -> Result<(), Box<dyn std::error::Error>> {
    let mut source = config::source_from_options(options)?;
    source.set_limits(Vec::new());
    let report = source.cold_scan();
    eprintln!("{}", data::cold_scan_message(source.root(), &report));
    print!("{}", dump::render_snapshot(&source.snapshot()));
    Ok(())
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
