use super::*;

const FIELD_TAP: (f32, f32) = (160.0, 36.0);
const POPUP_SIZE: Size = (240, 128);
const ROW_SAMPLE_POINT: (u32, u32) = (214, 54);
const ROW_HELD: (f32, f32) = (214.0, 54.0);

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
