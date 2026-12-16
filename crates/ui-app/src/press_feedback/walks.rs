use super::*;

const REFRESH_SIZE: Size = (872, 620);
const FIELD_SIZE: Size = (320, 360);
const LIFTED_GREEN: Rgb = (53, 230, 97);
const TAB_RELEASE: (f32, f32) = (700.0, 600.0);

#[derive(Clone, Copy)]
enum Spot {
    Fixed {
        sample: (u32, u32),
        held: (f32, f32),
    },
    RefreshGlyph,
}

impl Spot {
    fn resolve(self, probe: &Held) -> ((u32, u32), (f32, f32)) {
        match self {
            Spot::Fixed { sample, held } => (sample, held),
            Spot::RefreshGlyph => {
                let Held::App(window) = probe else {
                    panic!("the refresh glyph lives in the app window");
                };
                let sample = (
                    window.get_refresh_x() as u32 + 24,
                    window.get_refresh_y() as u32 + 24,
                );
                (sample, (sample.0 as f32 + 0.5, sample.1 as f32 + 0.5))
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Walk {
    name: &'static str,
    widget: Widget,
    size: Size,
    spot: Spot,
    release: (f32, f32),
    rest: Rgb,
    hover: Rgb,
    pressed: Rgb,
}

const WALKS: [Walk; 10] = [
    Walk {
        name: "about button",
        widget: Widget::About,
        size: PROBE_SIZE,
        spot: Spot::Fixed {
            sample: (220, 36),
            held: (220.0, 36.0),
        },
        release: AWAY,
        rest: FILL,
        hover: SEPARATOR,
        pressed: PRESSED,
    },
    Walk {
        name: "linked about row",
        widget: Widget::About,
        size: PROBE_SIZE,
        spot: Spot::Fixed {
            sample: (200, 142),
            held: (200.0, 142.0),
        },
        release: AWAY,
        rest: CARD,
        hover: HOVER_CARD,
        pressed: FILL,
    },
    Walk {
        name: "refresh button",
        widget: Widget::Refresh,
        size: REFRESH_SIZE,
        spot: Spot::RefreshGlyph,
        release: TAB_RELEASE,
        rest: FILL,
        hover: SEPARATOR,
        pressed: PRESSED,
    },
    Walk {
        name: "closed select field",
        widget: Widget::SelectField,
        size: FIELD_SIZE,
        spot: Spot::Fixed {
            sample: (255, 44),
            held: (255.0, 44.0),
        },
        release: (300.0, 340.0),
        rest: FILL,
        hover: SEPARATOR,
        pressed: PRESSED,
    },
    Walk {
        name: "unselected sidebar tab",
        widget: Widget::SidebarTab,
        size: APP_SIZE,
        spot: Spot::Fixed {
            sample: (138, 64),
            held: (138.0, 64.0),
        },
        release: TAB_RELEASE,
        rest: GROUND,
        hover: HOVER_FILL,
        pressed: FILL,
    },
    Walk {
        name: "selected sidebar tab",
        widget: Widget::SidebarTab,
        size: APP_SIZE,
        spot: Spot::Fixed {
            sample: (138, 28),
            held: (138.0, 28.0),
        },
        release: TAB_RELEASE,
        rest: CARD,
        hover: CARD,
        pressed: FILL,
    },
    Walk {
        name: "unselected segment",
        widget: Widget::Segment { dimmed: false },
        size: SEG_SIZE,
        spot: Spot::Fixed {
            sample: (126, 36),
            held: (126.0, 36.0),
        },
        release: AWAY,
        rest: FILL,
        hover: HOVER_SEPARATOR,
        pressed: SEPARATOR,
    },
    Walk {
        name: "selected segment",
        widget: Widget::Segment { dimmed: false },
        size: SEG_SIZE,
        spot: Spot::Fixed {
            sample: (34, 36),
            held: (34.0, 36.0),
        },
        release: AWAY,
        rest: CARD,
        hover: CARD,
        pressed: SEPARATOR,
    },
    Walk {
        name: "off switch track",
        widget: Widget::OffSwitch,
        size: SWITCH_SIZE,
        spot: Spot::Fixed {
            sample: (60, 35),
            held: (45.5, 35.5),
        },
        release: AWAY,
        rest: FILL,
        hover: SEPARATOR,
        pressed: SEPARATOR,
    },
    Walk {
        name: "on switch track",
        widget: Widget::OnSwitch,
        size: SWITCH_SIZE,
        spot: Spot::Fixed {
            sample: (31, 85),
            held: (45.5, 85.5),
        },
        release: AWAY,
        rest: GREEN,
        hover: LIFTED_GREEN,
        pressed: LIFTED_GREEN,
    },
];

#[derive(Clone, Copy)]
struct Frozen {
    name: &'static str,
    widget: Widget,
    size: Size,
    spot: Spot,
    rest: Rgb,
}

const FROZEN: [Frozen; 2] = [
    Frozen {
        name: "plain about row",
        widget: Widget::About,
        size: PROBE_SIZE,
        spot: Spot::Fixed {
            sample: (200, 190),
            held: (200.0, 190.0),
        },
        rest: CARD,
    },
    Frozen {
        name: "dimmed segment",
        widget: Widget::Segment { dimmed: true },
        size: SEG_SIZE,
        spot: Spot::Fixed {
            sample: (126, 104),
            held: (126.0, 104.0),
        },
        rest: (17, 17, 18),
    },
];

fn expect_colour(label: &str, actual: Rgb, expected: Rgb) {
    assert!(
        same(actual, expected),
        "{label}: the pixel is {actual:?}, expected {expected:?}"
    );
}

fn walk(row: &Walk) {
    let held = row.widget.open();
    let window = held.window();
    let first = painted(row.size);
    let (at, point) = row.spot.resolve(&held);
    expect_colour(
        &format!("{}: rest", row.name),
        pixel(&first, row.size, at),
        row.rest,
    );

    move_to(window, point);
    let hover = painted(row.size);
    expect_colour(
        &format!("{}: hover", row.name),
        pixel(&hover, row.size, at),
        row.hover,
    );

    press_at(window, point);
    let pressed = painted(row.size);
    expect_colour(
        &format!("{}: pressed", row.name),
        pixel(&pressed, row.size, at),
        row.pressed,
    );

    release_at(window, row.release);
    let released = painted(row.size);
    expect_colour(
        &format!("{}: released", row.name),
        pixel(&released, row.size, at),
        row.rest,
    );
    assert!(
        !held.popup_open(),
        "{}: releasing outside opened a popup",
        row.name
    );
}

fn frozen(row: &Frozen) {
    let held = row.widget.open();
    let window = held.window();
    let first = painted(row.size);
    let (at, point) = row.spot.resolve(&held);
    let rest = pixel(&first, row.size, at);
    expect_colour(&format!("{}: rest", row.name), rest, row.rest);

    move_to(window, point);
    assert_eq!(
        pixel(&painted(row.size), row.size, at),
        rest,
        "{}: hover",
        row.name
    );
    press_at(window, point);
    assert_eq!(
        pixel(&painted(row.size), row.size, at),
        rest,
        "{}: pressed",
        row.name
    );
    release_at(window, AWAY);
    assert_eq!(
        pixel(&painted(row.size), row.size, at),
        rest,
        "{}: released",
        row.name
    );
}

#[test]
fn every_press_walk_steps_rest_hover_pressed_and_back() {
    for row in &WALKS {
        walk(row);
    }
}

#[test]
fn a_plain_or_dimmed_widget_ignores_hover_and_press() {
    for row in &FROZEN {
        frozen(row);
    }
}
