#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

mod cli;
mod placement;

use agent_island_core::money::format_usd;
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::{ComponentHandle, Timer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = cli::parse(std::env::args().skip(1))?;
    select_backend()?;

    let island = IslandWindow::new()?;
    island.set_amount(format_usd(0.0).into());
    placement::place_once_created(&island)?;

    if let Some(delay) = options.exit_after {
        Timer::single_shot(delay, || {
            let _ = slint::quit_event_loop();
        });
    }

    island.run()?;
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
