use crate::LinkTextProbe;
use slint::ComponentHandle;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};
use std::cell::Cell;
use std::rc::Rc;

const WINDOW_WIDTH: u32 = 240;
const WINDOW_HEIGHT: u32 = 120;
const LINK_BOX: (u32, u32, u32, u32) = (20, 20, 200, 40);
const DISABLED_BOX: (u32, u32, u32, u32) = (20, 70, 200, 40);
const LINK_CENTRE: (f32, f32) = (120.0, 40.0);
const DISABLED_CENTRE: (f32, f32) = (120.0, 90.0);
const AWAY: (f32, f32) = (230.0, 115.0);
const CHANNEL_TOLERANCE: u8 = 3;

fn probe() -> LinkTextProbe {
    magic_island_ui_kit::test_platform::install();
    LinkTextProbe::new().expect("link text probe on the software platform")
}

fn move_to(window: &slint::Window, (x, y): (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(x, y),
    });
}

fn press_at(window: &slint::Window, (x, y): (f32, f32)) {
    let position = slint::LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
}

fn release_at(window: &slint::Window, (x, y): (f32, f32)) {
    let position = slint::LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

fn max_blue(area: (u32, u32, u32, u32)) -> u8 {
    let (x0, y0, width, height) = area;
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
    );
    let mut brightest = 0u8;
    for y in y0..y0 + height {
        for x in x0..x0 + width {
            brightest = brightest.max(buffer[(y * WINDOW_WIDTH + x) as usize].b);
        }
    }
    brightest
}

fn assert_blue_channel(actual: u8, expected: u8) {
    assert!(
        actual.abs_diff(expected) <= CHANNEL_TOLERANCE,
        "{actual} vs {expected}"
    );
}

#[test]
fn the_link_fades_from_rest_through_hover_to_press_and_back() {
    let probe = probe();
    assert_blue_channel(max_blue(LINK_BOX), 255);

    move_to(probe.window(), LINK_CENTRE);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_blue_channel(max_blue(LINK_BOX), 204);

    press_at(probe.window(), LINK_CENTRE);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_blue_channel(max_blue(LINK_BOX), 153);

    release_at(probe.window(), LINK_CENTRE);
    move_to(probe.window(), AWAY);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_blue_channel(max_blue(LINK_BOX), 255);
}

#[test]
fn a_press_and_release_on_the_link_fires_clicked_once() {
    let probe = probe();
    let clicks = Rc::new(Cell::new(0));
    let counter = clicks.clone();
    probe.on_clicked(move || counter.set(counter.get() + 1));

    move_to(probe.window(), LINK_CENTRE);
    press_at(probe.window(), LINK_CENTRE);
    release_at(probe.window(), LINK_CENTRE);

    assert_eq!(clicks.get(), 1);
}

#[test]
fn a_disabled_link_neither_fades_nor_takes_clicks_and_keeps_the_arrow() {
    let probe = probe();
    let clicks = Rc::new(Cell::new(0));
    let counter = clicks.clone();
    probe.on_disabled_clicked(move || counter.set(counter.get() + 1));
    let rest = max_blue(DISABLED_BOX);
    assert_blue_channel(rest, 255);
    assert_eq!(
        probe.get_link_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
    );
    assert_eq!(
        probe.get_disabled_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Default)
    );

    move_to(probe.window(), DISABLED_CENTRE);
    press_at(probe.window(), DISABLED_CENTRE);
    release_at(probe.window(), DISABLED_CENTRE);
    magic_island_ui_kit::test_platform::finish_animations();

    assert_blue_channel(max_blue(DISABLED_BOX), rest);
    assert_eq!(clicks.get(), 0);
    assert_eq!(
        probe.get_disabled_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Default)
    );
}
