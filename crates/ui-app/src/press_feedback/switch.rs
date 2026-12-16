use super::*;

const OFF_HELD: (f32, f32) = (45.5, 35.5);
const ON_HELD: (f32, f32) = (45.5, 85.5);
const OFF_ROW_Y: u32 = 35;
const ON_ROW_Y: u32 = 85;
const TRACK_FROM: u32 = 20;
const TRACK_TO: u32 = 72;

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

struct Widen {
    name: &'static str,
    widget: Widget,
    row_y: u32,
    held: (f32, f32),
}

#[test]
fn the_switch_knob_widens_toward_the_centre_while_held() {
    let rows = [
        Widen {
            name: "off switch",
            widget: Widget::OffSwitch,
            row_y: OFF_ROW_Y,
            held: OFF_HELD,
        },
        Widen {
            name: "on switch",
            widget: Widget::OnSwitch,
            row_y: ON_ROW_Y,
            held: ON_HELD,
        },
    ];
    for row in rows {
        let probe = row.widget.open();
        let rest = knob_width(row.row_y);
        assert!(
            (i32::try_from(rest).expect("positive") - 27).abs() <= 2,
            "{}: the resting knob is {rest} px wide, expected 27",
            row.name
        );
        hold_at(probe.window(), row.held);
        let held = knob_width(row.row_y);
        assert!(
            (i32::try_from(held).expect("positive") - 33).abs() <= 2,
            "{}: the held knob is {held} px wide, expected 33",
            row.name
        );
        assert!(
            held > rest + 3,
            "{}: the knob did not widen: {rest} to {held}",
            row.name
        );
    }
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

struct Stays {
    name: &'static str,
    widget: Widget,
    held: (f32, f32),
    row_y: u32,
    track_top: u32,
    track_bottom: u32,
    pin_right: bool,
}

fn assert_knob_frames(row: &Stays, rest_edge: u32, when: &str) {
    for _ in 0..12 {
        advance(25);
        let data = painted(SWITCH_SIZE);
        for y in row.track_top..=row.track_bottom {
            for x in (TRACK_FROM - 10)..(TRACK_TO + 10) {
                let p = pixel(&data, SWITCH_SIZE, (x, y));
                if p.0 > 200 && p.1 > 200 && p.2 > 200 {
                    assert!(
                        (TRACK_FROM..TRACK_TO).contains(&x),
                        "{}: a white knob pixel sat at ({x}, {y}) while the track is \
                         {TRACK_FROM}..{TRACK_TO}, {when}",
                        row.name
                    );
                }
            }
        }
        let (first, last) = white_span(&data, row.row_y, TRACK_FROM, TRACK_TO)
            .unwrap_or_else(|| panic!("{}: the knob vanished from the row, {when}", row.name));
        let edge = if row.pin_right { last } else { first };
        assert!(
            edge.abs_diff(rest_edge) <= 1,
            "{}: the knob edge sat at {edge} while its rest position was {rest_edge}, {when}",
            row.name
        );
    }
}

fn stays_in_track(row: &Stays) {
    let probe = row.widget.open();
    move_to(probe.window(), row.held);
    let rest = painted(SWITCH_SIZE);
    let (rest_left, rest_right) =
        white_span(&rest, row.row_y, TRACK_FROM, TRACK_TO).expect("the knob at rest");
    let rest_edge = if row.pin_right { rest_right } else { rest_left };
    let position = slint::LogicalPosition::new(row.held.0, row.held.1);

    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    assert_knob_frames(row, rest_edge, "after the press");

    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerExited);
    assert_knob_frames(row, rest_edge, "after the release");
}

#[test]
fn the_switch_knob_stays_in_the_track_while_it_animates() {
    let rows = [
        Stays {
            name: "off switch",
            widget: Widget::OffSwitch,
            held: OFF_HELD,
            row_y: OFF_ROW_Y,
            track_top: 20,
            track_bottom: 50,
            pin_right: false,
        },
        Stays {
            name: "on switch",
            widget: Widget::OnSwitch,
            held: ON_HELD,
            row_y: ON_ROW_Y,
            track_top: 70,
            track_bottom: 100,
            pin_right: true,
        },
    ];
    for row in &rows {
        stays_in_track(row);
    }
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
