use crate::PopoverProbe;
use crate::offscreen::last_window;
use slint::platform::{WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, SharedString};

const BUTTON_CENTRE: (f32, f32) = (100.0, 36.0);
const OUTSIDE_POINT: (f32, f32) = (300.0, 340.0);

fn probe() -> PopoverProbe {
    crate::test_platform::install();
    PopoverProbe::new().expect("popover probe on the software platform")
}

fn tap(window: &slint::Window, (x, y): (f32, f32)) {
    let position = LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: slint::platform::PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: slint::platform::PointerEventButton::Left,
    });
    slint::platform::update_timers_and_animations();
}

fn press_escape(window: &slint::Window) {
    let text = SharedString::from("\x1b");
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    slint::platform::update_timers_and_animations();
}

#[test]
fn the_button_opens_the_popover_and_escape_closes_it() {
    let probe = probe();
    assert!(!probe.get_open(), "the popover starts closed");

    tap(probe.window(), BUTTON_CENTRE);
    assert!(probe.get_open(), "the button did not open the popover");

    let popup = last_window().expect("the opened popup has its own window");
    press_escape(popup.window());
    assert!(!probe.get_open(), "Esc did not close the popover");
}

#[test]
fn a_click_outside_closes_the_popover() {
    let probe = probe();
    tap(probe.window(), BUTTON_CENTRE);
    assert!(probe.get_open(), "the button did not open the popover");

    tap(probe.window(), OUTSIDE_POINT);
    assert!(
        !probe.get_open(),
        "a click outside did not close the popover"
    );
}
