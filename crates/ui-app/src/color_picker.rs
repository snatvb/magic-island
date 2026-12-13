use crate::ColorPickerProbe;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{Color, ComponentHandle, LogicalPosition, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

const PICKER_ORIGIN: f32 = 10.0;
const SQUARE_WIDTH: f32 = 240.0;
const SQUARE_HEIGHT: f32 = 110.0;
const HUE_STRIP_TOP: f32 = 122.0;
const HUE_STRIP_HEIGHT: f32 = 14.0;
const SWATCH_TOP: f32 = 186.0;
const SWATCH_SIZE: f32 = 18.0;
const SWATCH_STEP: f32 = 24.0;
const UNIT_TOLERANCE: f32 = 0.01;
const HUE_TOLERANCE: f32 = 1.0;
const PICK_TOLERANCE: f32 = 0.05;
const CHANNEL_TOLERANCE: u8 = 1;

fn probe() -> ColorPickerProbe {
    magic_island_ui_kit::test_platform::install();
    ColorPickerProbe::new().expect("color picker probe on the software platform")
}

fn run_change_handlers() {
    slint::platform::update_timers_and_animations();
}

fn assert_near(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} vs {expected}"
    );
}

fn assert_channels_near(actual: Color, expected: Color) {
    let pairs = [
        (actual.red(), expected.red()),
        (actual.green(), expected.green()),
        (actual.blue(), expected.blue()),
    ];
    for (actual, expected) in pairs {
        assert!(
            actual.abs_diff(expected) <= CHANNEL_TOLERANCE,
            "{actual:?} vs {expected:?}"
        );
    }
}

fn press_at(probe: &ColorPickerProbe, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    probe
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

fn swatch_centre(index: usize) -> (f32, f32) {
    (
        PICKER_ORIGIN + SWATCH_STEP * index as f32 + SWATCH_SIZE / 2.0,
        PICKER_ORIGIN + SWATCH_TOP + SWATCH_SIZE / 2.0,
    )
}

#[test]
fn setting_color_from_rust_updates_hue_saturation_and_value() {
    let probe = probe();
    probe.set_hue(200.0);
    probe.set_saturation(0.3);
    probe.set_value(0.4);

    probe.set_picked_color(Color::from_rgb_u8(255, 0, 0));
    run_change_handlers();

    assert_near(probe.get_hue(), 0.0, HUE_TOLERANCE);
    assert_near(probe.get_saturation(), 1.0, UNIT_TOLERANCE);
    assert_near(probe.get_value(), 1.0, UNIT_TOLERANCE);
}

#[test]
fn a_picker_created_with_a_color_starts_at_that_color() {
    let probe = probe();
    run_change_handlers();

    assert_near(probe.get_seeded_hue(), 50.6, HUE_TOLERANCE);
    assert_near(probe.get_seeded_saturation(), 0.961, UNIT_TOLERANCE);
    assert_near(probe.get_seeded_value(), 1.0, UNIT_TOLERANCE);
}

#[test]
fn setting_hue_saturation_and_value_from_rust_updates_color() {
    let probe = probe();

    probe.set_hue(120.0);
    probe.set_saturation(1.0);
    probe.set_value(1.0);
    run_change_handlers();

    assert_channels_near(probe.get_picked_color(), Color::from_rgb_u8(0, 255, 0));
}

#[test]
fn pressing_the_centre_of_the_saturation_value_square_sets_half_and_half() {
    let probe = probe();
    probe.set_saturation(0.9);
    probe.set_value(0.9);

    press_at(
        &probe,
        PICKER_ORIGIN + SQUARE_WIDTH / 2.0,
        PICKER_ORIGIN + SQUARE_HEIGHT / 2.0,
    );

    assert_near(probe.get_saturation(), 0.5, PICK_TOLERANCE);
    assert_near(probe.get_value(), 0.5, PICK_TOLERANCE);
}

#[test]
fn pressing_the_left_end_of_the_hue_strip_sets_hue_to_zero() {
    let probe = probe();
    probe.set_hue(200.0);

    press_at(
        &probe,
        PICKER_ORIGIN,
        PICKER_ORIGIN + HUE_STRIP_TOP + HUE_STRIP_HEIGHT / 2.0,
    );

    assert_near(probe.get_hue(), 0.0, HUE_TOLERANCE);
}

#[test]
fn clicking_a_swatch_sets_the_color_and_fires_edited_once() {
    let probe = probe();
    let blue = Color::from_rgb_u8(0, 0, 255);
    let swatches = VecModel::from(vec![
        Color::from_rgb_u8(255, 0, 0),
        blue,
        Color::from_rgb_u8(255, 214, 10),
    ]);
    probe.set_swatches(ModelRc::new(swatches));
    let edits = Rc::new(RefCell::new(Vec::new()));
    let recorded = edits.clone();
    probe.on_edited(move |color| recorded.borrow_mut().push(color));

    let (x, y) = swatch_centre(1);
    press_at(&probe, x, y);
    run_change_handlers();

    assert_eq!(probe.get_picked_color(), blue);
    assert_eq!(*edits.borrow(), vec![blue]);
}

fn centre_swatch_pixel() -> u8 {
    let (x, y) = swatch_centre(0);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(260, 240);
    let index = (y as usize) * 260 + (x as usize);
    buffer[index].b
}

#[test]
fn a_preset_swatch_fades_on_hover_and_press() {
    let probe = probe();
    probe.set_swatches(ModelRc::new(VecModel::from(vec![Color::from_rgb_u8(
        0, 0, 255,
    )])));
    let (x, y) = swatch_centre(0);
    assert_eq!(centre_swatch_pixel(), 255);

    probe.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
    magic_island_ui_kit::test_platform::finish_animations();
    let hovered = centre_swatch_pixel();
    assert!(
        hovered.abs_diff(204) <= 6,
        "hovered blue channel {hovered} is not 0.8 of the rest value"
    );

    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
    magic_island_ui_kit::test_platform::finish_animations();
    let pressed = centre_swatch_pixel();
    assert!(
        pressed.abs_diff(153) <= 6,
        "pressed blue channel {pressed} is not 0.6 of the rest value"
    );

    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position: LogicalPosition::new(x, y),
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerExited);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_eq!(centre_swatch_pixel(), 255);
}
