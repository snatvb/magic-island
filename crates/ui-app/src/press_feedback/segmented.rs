use super::*;

const SEG_FIRST: (u32, u32) = (34, 36);
const SEG_SECOND: (u32, u32) = (126, 36);
const SEG_SECOND_HELD: (f32, f32) = (126.0, 36.0);
const DIM_SECOND: (u32, u32) = (126, 104);
const DIM_SECOND_HELD: (f32, f32) = (126.0, 104.0);

#[test]
fn an_unselected_segment_lightens_on_hover_and_darkens_on_press() {
    let probe = segmented_probe();
    probe.set_selected(0);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, FILL);

    move_to(probe.window(), SEG_SECOND_HELD);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, HOVER_SEPARATOR);

    press_at(probe.window(), SEG_SECOND_HELD);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, SEPARATOR);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, FILL);
}

#[test]
fn a_selected_segment_ignores_hover_and_darkens_on_press() {
    let probe = segmented_probe();
    probe.set_selected(0);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, CARD);

    move_to(probe.window(), (34.0, 36.0));
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, CARD);

    press_at(probe.window(), (34.0, 36.0));
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, SEPARATOR);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, CARD);
}

#[test]
fn a_dimmed_segment_ignores_hover_and_press() {
    let probe = segmented_probe();
    probe.set_selected(0);
    probe.set_dimmed(true);
    let rest = painted(SEG_SIZE);
    let rest = pixel(&rest, SEG_SIZE, DIM_SECOND);
    assert!(
        rest.0 > 8 && rest.0 < 30,
        "the dimmed control is not drawn: {rest:?}"
    );

    move_to(probe.window(), DIM_SECOND_HELD);
    assert_eq!(pixel(&painted(SEG_SIZE), SEG_SIZE, DIM_SECOND), rest);

    press_at(probe.window(), DIM_SECOND_HELD);
    assert_eq!(pixel(&painted(SEG_SIZE), SEG_SIZE, DIM_SECOND), rest);

    release_at(probe.window(), AWAY);
    assert_eq!(pixel(&painted(SEG_SIZE), SEG_SIZE, DIM_SECOND), rest);
}
