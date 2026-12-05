use magic_island_core::settings::{IslandSize, Settings};
use slint::ComponentHandle;
use slint::platform::WindowEvent;
use slint::winit_030::WinitWindowAccessor;

use crate::IslandWindow;
use crate::platform::{
    DEFAULT_ISLAND_SIZE, ISLAND_SIZES, monitor_bounds_at, monitors, primary_work_area,
};
use crate::position::resolve;

const SCALE_EPSILON: f64 = 1e-6;

pub fn resolved(saved: Option<IslandSize>) -> IslandSize {
    match saved {
        Some(size) if ISLAND_SIZES.contains(&size) => size,
        _ => DEFAULT_ISLAND_SIZE,
    }
}

pub fn effective_scale(
    size: IslandSize,
    winit_scale: f64,
    menu_bar_px: Option<f64>,
    collapsed_height: f64,
) -> f64 {
    match (size.fixed_factor(), menu_bar_px) {
        (Some(factor), _) => winit_scale * factor,
        (None, Some(menu_bar_px)) => menu_bar_px / collapsed_height,
        (None, None) => winit_scale,
    }
}

pub fn apply(island: &IslandWindow, settings: &Settings) -> Option<f64> {
    let winit_scale = island
        .window()
        .with_winit_window(|window| window.scale_factor())?;
    let scale = effective_scale(
        resolved(settings.island_size),
        winit_scale,
        menu_bar_px(settings),
        f64::from(island.get_collapsed_height()),
    );
    rescale(island.window(), scale);
    Some(scale)
}

fn rescale(window: &slint::Window, scale: f64) {
    if (f64::from(window.scale_factor()) - scale).abs() <= SCALE_EPSILON {
        return;
    }
    let scale_factor = scale as f32;
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
    window.dispatch_event(WindowEvent::Resized {
        size: window.size().to_logical(scale_factor),
    });
}

fn menu_bar_px(settings: &Settings) -> Option<f64> {
    let work_area = resolve(&settings.position, &monitors(), 0)
        .map_or_else(primary_work_area, |resolved| resolved.work_area);
    let center_x = (work_area.left + work_area.right).div_euclid(2);
    let center_y = (work_area.top + work_area.bottom).div_euclid(2);
    let bounds = monitor_bounds_at(center_x, center_y)?;
    Some(f64::from(work_area.top - bounds.top))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_into_the_window_buffer(window: &slint::Window) {
        let size = window.size();
        let mut buffer = vec![slint::Rgb8Pixel::default(); (size.width * size.height) as usize];
        let adapter = crate::test_platform::last_window().expect("a shown island");
        slint::platform::WindowAdapter::request_redraw(&*adapter);
        adapter.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, size.width as usize);
        });
    }

    #[test]
    fn a_rescaled_island_always_fits_the_buffer_of_its_current_window_size() {
        crate::test_platform::install();
        let cases = [
            (2.0, 2.0 * 4.0 / 3.0),
            (2.0, 1.0),
            (2.0, 2.0),
            (2.0, 2.0 + SCALE_EPSILON / 2.0),
            (1.0, 1.5),
        ];
        for (from, to) in cases {
            let island = IslandWindow::new().expect("island on the software platform");
            island.show().expect("shown island");
            rescale(island.window(), from);
            island.window().set_size(slint::PhysicalSize::new(640, 702));
            rescale(island.window(), to);
            draw_into_the_window_buffer(island.window());
            assert_eq!(
                island.window().size(),
                slint::PhysicalSize::new(640, 702),
                "{from} -> {to}"
            );
        }
    }

    #[test]
    fn the_island_scale_is_the_window_scale_times_the_size_factor_or_fits_the_menu_bar() {
        let cases = [
            (IslandSize::P50, 2.0, Some(24.0), 24.0, 1.0),
            (IslandSize::P75, 1.0, None, 40.0, 0.75),
            (IslandSize::P100, 2.0, None, 40.0, 2.0),
            (IslandSize::P150, 1.0, Some(24.0), 40.0, 1.5),
            (IslandSize::MenuBar, 2.0, Some(48.0), 24.0, 2.0),
            (IslandSize::MenuBar, 1.0, Some(24.0), 24.0, 1.0),
            (IslandSize::MenuBar, 2.0, Some(50.0), 40.0, 1.25),
            (IslandSize::MenuBar, 2.0, None, 40.0, 2.0),
        ];
        for (size, winit_scale, menu_bar_px, collapsed_height, expected) in cases {
            assert_eq!(
                effective_scale(size, winit_scale, menu_bar_px, collapsed_height),
                expected,
                "{size:?} at {winit_scale}"
            );
        }
    }
}
