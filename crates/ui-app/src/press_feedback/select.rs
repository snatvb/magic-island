use super::*;

const FIELD_SAMPLE: (u32, u32) = (255, 44);
const FIELD_HELD: (f32, f32) = (255.0, 44.0);
const FIELD_TAP: (f32, f32) = (160.0, 36.0);
const POPUP_SIZE: Size = (240, 128);
const ROW_SAMPLE_POINT: (u32, u32) = (214, 54);
const ROW_HELD: (f32, f32) = (214.0, 54.0);

fn options(count: usize) -> slint::ModelRc<slint::SharedString> {
    let labels: Vec<slint::SharedString> = (0..count)
        .map(|index| slint::SharedString::from(format!("Font {index}")))
        .collect();
    slint::ModelRc::new(slint::VecModel::from(labels))
}

fn select_probe() -> SelectProbe {
    magic_island_ui_kit::test_platform::install();
    let probe = SelectProbe::new().expect("the select probe on the software platform");
    probe.set_options(options(3));
    probe.set_selected(0);
    probe
}

#[test]
fn the_closed_select_field_walks_fill_separator_pressed_and_back() {
    let probe = select_probe();
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, FILL);

    move_to(probe.window(), FIELD_HELD);
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, SEPARATOR);

    press_at(probe.window(), FIELD_HELD);
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, PRESSED);

    release_at(probe.window(), (300.0, 340.0));
    assert!(!probe.get_open(), "releasing outside opened the popup");
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, FILL);
}

#[test]
fn a_select_row_fills_on_hover_and_darkens_on_press() {
    let probe = select_probe();
    tap(probe.window(), FIELD_TAP);
    assert!(probe.get_open(), "the popup did not open");
    let popup = last_window().expect("the popup is its own window");

    move_to(popup.window(), ROW_HELD);
    assert_pixel(
        &painted_window(&popup, POPUP_SIZE),
        POPUP_SIZE,
        ROW_SAMPLE_POINT,
        FILL,
    );

    press_at(popup.window(), ROW_HELD);
    assert_pixel(
        &painted_window(&popup, POPUP_SIZE),
        POPUP_SIZE,
        ROW_SAMPLE_POINT,
        SEPARATOR,
    );
}
