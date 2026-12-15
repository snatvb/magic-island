use crate::{AboutProbe, AppPage, AppWindow, SegmentedProbe, SelectProbe, SwitchProbe};
use magic_island_ui_kit::test_platform::last_window;
use slint::ComponentHandle;
use slint::Rgb8Pixel;
use slint::platform::PointerEventButton;
use slint::platform::WindowAdapter;
use slint::platform::WindowEvent;
use slint::platform::software_renderer::MinimalSoftwareWindow;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

mod about;
mod refresh;
mod segmented;
mod select;
mod switch;
mod tabs;

type Rgb = (u8, u8, u8);
type Size = (u32, u32);

const TOLERANCE: u8 = 2;
const GROUND: Rgb = (0, 0, 0);
const CARD: Rgb = (28, 28, 30);
const FILL: Rgb = (44, 44, 46);
const SEPARATOR: Rgb = (56, 56, 58);
const PRESSED: Rgb = (72, 72, 74);
const HOVER_FILL: Rgb = (22, 22, 23);
const HOVER_SEPARATOR: Rgb = (50, 50, 52);
const HOVER_CARD: Rgb = (36, 36, 38);
const BLUE: Rgb = (10, 132, 255);
const GREEN: Rgb = (48, 209, 88);

const PROBE_SIZE: Size = (420, 260);
const SEG_SIZE: Size = (320, 140);
const SWITCH_SIZE: Size = (380, 220);
const APP_SIZE: Size = (880, 660);

const AWAY: (f32, f32) = (410.0, 250.0);

fn settle() {
    magic_island_ui_kit::test_platform::finish_animations();
}

fn move_to(window: &slint::Window, at: (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(at.0, at.1),
    });
    settle();
}

fn press_at(window: &slint::Window, at: (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    settle();
}

fn hold_at(window: &slint::Window, at: (f32, f32)) {
    move_to(window, at);
    press_at(window, at);
}

fn release_at(window: &slint::Window, at: (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    settle();
}

fn tap(window: &slint::Window, at: (f32, f32)) {
    move_to(window, at);
    window.dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    settle();
}

fn painted(size: Size) -> Vec<Rgb8Pixel> {
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(size.0, size.1)
}

fn painted_window(window: &Rc<MinimalSoftwareWindow>, size: Size) -> Vec<Rgb8Pixel> {
    let mut buffer = vec![Rgb8Pixel::default(); (size.0 * size.1) as usize];
    magic_island_ui_kit::test_platform::redraw_into(window, &mut buffer, size.0, size.1);
    buffer
}

fn pixel(data: &[Rgb8Pixel], size: Size, at: (u32, u32)) -> Rgb {
    let p = &data[(at.1 * size.0 + at.0) as usize];
    (p.r, p.g, p.b)
}

fn same(actual: Rgb, expected: Rgb) -> bool {
    actual.0.abs_diff(expected.0) <= TOLERANCE
        && actual.1.abs_diff(expected.1) <= TOLERANCE
        && actual.2.abs_diff(expected.2) <= TOLERANCE
}

fn assert_pixel(data: &[Rgb8Pixel], size: Size, at: (u32, u32), expected: Rgb) {
    let actual = pixel(data, size, at);
    assert!(
        same(actual, expected),
        "the pixel at {at:?} is {actual:?}, expected {expected:?}"
    );
}

fn scaled(colour: Rgb, factor: f32) -> Rgb {
    (
        (colour.0 as f32 * factor).round() as u8,
        (colour.1 as f32 * factor).round() as u8,
        (colour.2 as f32 * factor).round() as u8,
    )
}

fn segmented_probe() -> SegmentedProbe {
    magic_island_ui_kit::test_platform::install();
    SegmentedProbe::new().expect("the segmented probe on the software platform")
}

fn about_probe() -> AboutProbe {
    magic_island_ui_kit::test_platform::install();
    AboutProbe::new().expect("the about probe on the software platform")
}

fn switch_probe() -> SwitchProbe {
    magic_island_ui_kit::test_platform::install();
    SwitchProbe::new().expect("the switch probe on the software platform")
}

fn app_window() -> AppWindow {
    magic_island_ui_kit::test_platform::install();
    AppWindow::new().expect("the app window on the software platform")
}
