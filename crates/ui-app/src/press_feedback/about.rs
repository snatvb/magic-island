use super::*;

const BUTTON_CENTRE: (f32, f32) = (220.0, 36.0);
const ROW_SAMPLE: (u32, u32) = (200, 142);
const PLAIN_ROW_SAMPLE: (u32, u32) = (200, 190);

#[test]
fn the_about_button_walks_fill_separator_pressed_and_back() {
    let probe = about_probe();
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), FILL);

    move_to(probe.window(), BUTTON_CENTRE);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), SEPARATOR);

    press_at(probe.window(), BUTTON_CENTRE);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), PRESSED);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), FILL);
}

#[test]
fn a_linked_about_row_steps_over_the_card_and_back() {
    let probe = about_probe();
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, CARD);

    move_to(probe.window(), (200.0, 142.0));
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, HOVER_CARD);

    press_at(probe.window(), (200.0, 142.0));
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, FILL);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, CARD);
}

#[test]
fn an_unlinked_about_row_ignores_hover_and_press() {
    let probe = about_probe();
    let rest = pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE);
    assert!(
        same(rest, CARD),
        "the plain row is not on the card: {rest:?}"
    );

    move_to(probe.window(), (200.0, 190.0));
    assert_eq!(
        pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE),
        rest
    );

    press_at(probe.window(), (200.0, 190.0));
    assert_eq!(
        pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE),
        rest
    );

    release_at(probe.window(), AWAY);
    assert_eq!(
        pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE),
        rest
    );
}

fn install_point(probe: &AboutProbe) -> (u32, u32) {
    (
        probe.get_install_right() as u32 - 4,
        (probe.get_install_y() + probe.get_install_height() / 2.0) as u32,
    )
}

#[test]
fn the_update_button_lightens_on_hover_and_darkens_on_press() {
    let probe = about_probe();
    let at = install_point(&probe);
    let held = (at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    let rest = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    assert!(
        same(rest, BLUE),
        "the button does not rest on blue: {rest:?}"
    );

    move_to(probe.window(), held);
    let hot = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    assert!(
        hot.0 >= rest.0 && hot.1 >= rest.1 && hot.2 >= rest.2,
        "hover darkened the button: {hot:?} over {rest:?}"
    );
    assert!(
        hot != rest,
        "hover left the button at its resting colour: {hot:?}"
    );

    press_at(probe.window(), held);
    let cold = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    let darker = scaled(rest, 1.0 / 1.15);
    assert!(
        same(cold, darker),
        "the pressed button is {cold:?}, expected the blue darkened by 15%: {darker:?}"
    );
}

#[test]
fn a_disabled_update_button_ignores_hover_and_press() {
    let probe = about_probe();
    let at = (
        probe.get_dead_right() as u32 - 4,
        (probe.get_dead_y() + probe.get_dead_height() / 2.0) as u32,
    );
    let held = (at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    let rest = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    assert!(
        same(rest, FILL),
        "the disabled button is not grey: {rest:?}"
    );

    move_to(probe.window(), held);
    assert_eq!(pixel(&painted(PROBE_SIZE), PROBE_SIZE, at), rest);

    press_at(probe.window(), held);
    assert_eq!(pixel(&painted(PROBE_SIZE), PROBE_SIZE, at), rest);

    release_at(probe.window(), AWAY);
    assert_eq!(pixel(&painted(PROBE_SIZE), PROBE_SIZE, at), rest);
}

#[test]
fn a_held_update_button_loses_the_press_colour_when_it_is_disabled() {
    let island = magic_island_ui_island::test_platform::island_in_bundled_font();
    island.set_notch_gap(320.0);
    island.set_loading(false);
    island.set_ring_visible(false);
    island.set_update_shown(true);
    island.set_update_enabled(true);
    island.set_update_label(slint::SharedString::from("Update 0.2.0"));
    island.set_expansion(1.0);
    let size: Size = (900, 300);
    let data = painted(size);
    let x0 = island.get_island_x().max(0.0) as u32;
    let x1 = (island.get_island_x() + island.get_island_width()).min(size.0 as f32 - 1.0) as u32;
    let blue: Vec<(u32, u32)> = (0..36u32)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let p = pixel(&data, size, (*x, *y));
            p.2 > 150 && p.2.saturating_sub(p.0) > 90 && p.2.saturating_sub(p.1) > 50
        })
        .collect();
    assert!(!blue.is_empty(), "the update button does not rest on blue");
    let left = blue.iter().map(|(x, _)| *x).min().expect("blue pixels");
    let right = blue.iter().map(|(x, _)| *x).max().expect("blue pixels");
    let top = blue.iter().map(|(_, y)| *y).min().expect("blue pixels");
    let bottom = blue.iter().map(|(_, y)| *y).max().expect("blue pixels");
    let sample = (right - 3, (top + bottom) / 2);
    let held = (
        (left + right) as f32 / 2.0 + 0.5,
        (top + bottom) as f32 / 2.0 + 0.5,
    );
    assert_pixel(&painted(size), size, sample, BLUE);

    move_to(island.window(), held);
    let hot = pixel(&painted(size), size, sample);
    let rest = BLUE;
    assert!(
        hot.0 >= rest.0 && hot.1 >= rest.1 && hot.2 >= rest.2 && hot != rest,
        "hover left the button at {hot:?}, expected brighter than {rest:?}"
    );

    press_at(island.window(), held);
    let cold = pixel(&painted(size), size, sample);
    let darker = scaled(BLUE, 1.0 / 1.15);
    assert!(
        same(cold, darker),
        "the pressed button is {cold:?}, expected the blue darkened by 15%: {darker:?}"
    );

    island.set_update_enabled(false);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_pixel(&painted(size), size, sample, FILL);
}
