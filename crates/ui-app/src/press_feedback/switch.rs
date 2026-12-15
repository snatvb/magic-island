use super::*;

const OFF_TRACK: (u32, u32) = (60, 35);
const OFF_HELD: (f32, f32) = (45.5, 35.5);
const ON_TRACK: (u32, u32) = (31, 85);
const ON_HELD: (f32, f32) = (45.5, 85.5);
const OFF_ROW_Y: u32 = 35;
const ON_ROW_Y: u32 = 85;
const TRACK_FROM: u32 = 20;
const TRACK_TO: u32 = 72;

#[test]
fn the_off_switch_track_steps_to_the_separator_on_hover_and_press() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, FILL);

    move_to(probe.window(), OFF_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, SEPARATOR);

    press_at(probe.window(), OFF_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, SEPARATOR);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, FILL);
}

#[test]
fn the_on_switch_track_brightens_on_hover_and_press() {
    let probe = switch_probe();
    probe.set_on_checked(true);
    let rest = pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK);
    assert!(
        same(rest, GREEN),
        "the switch does not rest on green: {rest:?}"
    );
    let lifted = scaled(rest, 1.1);

    move_to(probe.window(), ON_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK, lifted);

    press_at(probe.window(), ON_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK, lifted);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK, GREEN);
}

fn knob_span(data: &[Rgb8Pixel], width: u32, y: u32, from: u32, to: u32) -> (u32, u32) {
    let mut lit = (from..to).filter(|x| {
        let p = &data[(y * width + x) as usize];
        p.r > 200 && p.g > 200 && p.b > 200
    });
    let first = lit.clone().next().expect("no knob pixels in the track");
    let last = lit.next_back().expect("no knob pixels in the track");
    (first, last)
}

fn knob_width(y: u32) -> u32 {
    let data = painted(SWITCH_SIZE);
    let (first, last) = knob_span(&data, SWITCH_SIZE.0, y, TRACK_FROM, TRACK_TO);
    assert!(
        first >= TRACK_FROM && last < TRACK_TO,
        "the knob left the track: {}..{} while the track is {TRACK_FROM}..{TRACK_TO}",
        first,
        last
    );
    last - first + 1
}

#[test]
fn the_off_switch_knob_widens_toward_the_centre_while_held() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    let rest = knob_width(OFF_ROW_Y);
    assert!(
        (i32::try_from(rest).expect("positive") - 27).abs() <= 2,
        "the resting knob is {rest} px wide, expected 27"
    );

    hold_at(probe.window(), OFF_HELD);
    let held = knob_width(OFF_ROW_Y);
    assert!(
        (i32::try_from(held).expect("positive") - 33).abs() <= 2,
        "the held knob is {held} px wide, expected 33"
    );
    assert!(held > rest + 3, "the knob did not widen: {rest} to {held}");
}

#[test]
fn the_on_switch_knob_widens_toward_the_centre_while_held() {
    let probe = switch_probe();
    probe.set_on_checked(true);
    let rest = knob_width(ON_ROW_Y);
    assert!(
        (i32::try_from(rest).expect("positive") - 27).abs() <= 2,
        "the resting knob is {rest} px wide, expected 27"
    );

    hold_at(probe.window(), ON_HELD);
    let held = knob_width(ON_ROW_Y);
    assert!(
        (i32::try_from(held).expect("positive") - 33).abs() <= 2,
        "the held knob is {held} px wide, expected 33"
    );
    assert!(held > rest + 3, "the knob did not widen: {rest} to {held}");
}

fn advance(ms: u64) {
    magic_island_ui_kit::offscreen::set_virtual_time(
        magic_island_ui_kit::offscreen::now() + Duration::from_millis(ms),
    );
    slint::platform::update_timers_and_animations();
}

fn white_span(data: &[Rgb8Pixel], y: u32, from: u32, to: u32) -> Option<(u32, u32)> {
    let mut lit = (from..to).filter(|x| {
        let p = &data[(y * SWITCH_SIZE.0 + x) as usize];
        p.r > 200 && p.g > 200 && p.b > 200
    });
    let first = lit.clone().next();
    let last = lit.next_back();
    match (first, last) {
        (Some(first), Some(last)) => Some((first, last)),
        _ => None,
    }
}

fn assert_knob_frames(
    row_y: u32,
    track_top: u32,
    track_bottom: u32,
    rest_edge: u32,
    pin_right: bool,
    when: &str,
) {
    for _ in 0..12 {
        advance(25);
        let data = painted(SWITCH_SIZE);
        for y in track_top..=track_bottom {
            for x in (TRACK_FROM - 10)..(TRACK_TO + 10) {
                let p = pixel(&data, SWITCH_SIZE, (x, y));
                if p.0 > 200 && p.1 > 200 && p.2 > 200 {
                    assert!(
                        (TRACK_FROM..TRACK_TO).contains(&x),
                        "a white knob pixel sat at ({x}, {y}) while the track is \
                         {TRACK_FROM}..{TRACK_TO}, {when}"
                    );
                }
            }
        }
        let (first, last) = white_span(&data, row_y, TRACK_FROM, TRACK_TO)
            .unwrap_or_else(|| panic!("the knob vanished from the row, {when}"));
        let edge = if pin_right { last } else { first };
        assert!(
            edge.abs_diff(rest_edge) <= 1,
            "the knob edge sat at {edge} while its rest position was {rest_edge}, {when}"
        );
    }
}

#[test]
fn the_on_switch_knob_stays_in_the_track_while_it_animates() {
    let probe = switch_probe();
    probe.set_on_checked(true);
    move_to(probe.window(), ON_HELD);
    let rest = painted(SWITCH_SIZE);
    let (_, rest_right) =
        white_span(&rest, ON_ROW_Y, TRACK_FROM, TRACK_TO).expect("the knob at rest");

    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(ON_HELD.0, ON_HELD.1),
        button: PointerEventButton::Left,
    });
    assert_knob_frames(ON_ROW_Y, 70, 100, rest_right, true, "after the press");

    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(ON_HELD.0, ON_HELD.1),
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerExited);
    assert_knob_frames(ON_ROW_Y, 70, 100, rest_right, true, "after the release");
}

#[test]
fn the_off_switch_knob_stays_in_the_track_while_it_animates() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    move_to(probe.window(), OFF_HELD);
    let rest = painted(SWITCH_SIZE);
    let (rest_left, _) =
        white_span(&rest, OFF_ROW_Y, TRACK_FROM, TRACK_TO).expect("the knob at rest");

    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(OFF_HELD.0, OFF_HELD.1),
        button: PointerEventButton::Left,
    });
    assert_knob_frames(OFF_ROW_Y, 20, 50, rest_left, false, "after the press");

    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(OFF_HELD.0, OFF_HELD.1),
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerExited);
    assert_knob_frames(OFF_ROW_Y, 20, 50, rest_left, false, "after the release");
}

#[test]
fn a_press_and_release_on_the_switch_toggles_it_once() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    let toggles = Rc::new(Cell::new(0));
    let last = Rc::new(Cell::new(false));
    let count = toggles.clone();
    let seen = last.clone();
    probe.on_off_toggled(move |value| {
        count.set(count.get() + 1);
        seen.set(value);
    });

    move_to(probe.window(), OFF_HELD);
    press_at(probe.window(), OFF_HELD);
    release_at(probe.window(), OFF_HELD);

    assert_eq!(toggles.get(), 1, "a press and release did not toggle once");
    assert!(last.get(), "the switch toggled off instead of on");
}
