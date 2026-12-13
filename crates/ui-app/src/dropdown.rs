use crate::DropdownProbe;
use magic_island_ui_kit::test_platform::last_window;
use slint::platform::{PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

const CONTROL_CENTRE: (f32, f32) = (160.0, 36.0);
const OUTSIDE_POINT: (f32, f32) = (300.0, 340.0);
const POPUP_CENTRE_X: f32 = 120.0;
const POPUP_FIRST_ROW_CENTRE_Y: f32 = 18.0;
const ROW_STEP: f32 = 28.0;
const VISIBLE_ROWS: usize = 9;
const OPTION_COUNT: usize = 40;
const SELECTED_FAR_DOWN: i32 = 20;

fn probe() -> DropdownProbe {
    magic_island_ui_kit::test_platform::install();
    DropdownProbe::new().expect("dropdown probe on the software platform")
}

fn options(count: usize) -> ModelRc<SharedString> {
    let labels: Vec<SharedString> = (0..count)
        .map(|index| SharedString::from(format!("Font {index}")))
        .collect();
    ModelRc::new(VecModel::from(labels))
}

fn tap_at(window: &slint::Window, (x, y): (f32, f32)) {
    let position = LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    slint::platform::update_timers_and_animations();
}

fn row_centre_in_popup(index: usize) -> (f32, f32) {
    (
        POPUP_CENTRE_X,
        POPUP_FIRST_ROW_CENTRE_Y + ROW_STEP * index as f32,
    )
}

fn recorded_choices(probe: &DropdownProbe) -> Rc<RefCell<Vec<i32>>> {
    let choices = Rc::new(RefCell::new(Vec::new()));
    let recorded = choices.clone();
    probe.on_chosen(move |index| recorded.borrow_mut().push(index));
    choices
}

#[test]
fn closed_control_shows_the_selected_option() {
    let probe = probe();
    probe.set_options(options(3));

    probe.set_selected(1);
    slint::platform::update_timers_and_animations();
    assert_eq!(probe.get_shown_text(), "Font 1");

    probe.set_selected(2);
    slint::platform::update_timers_and_animations();
    assert_eq!(probe.get_shown_text(), "Font 2");
}

#[test]
fn pressing_and_releasing_the_control_opens_the_popup() {
    let probe = probe();
    probe.set_options(options(OPTION_COUNT));
    assert!(!probe.get_open());

    tap_at(probe.window(), CONTROL_CENTRE);

    assert!(probe.get_open());
}

#[test]
fn pressing_and_releasing_row_two_chooses_it_once_and_closes_the_popup() {
    let probe = probe();
    probe.set_options(options(OPTION_COUNT));
    let choices = recorded_choices(&probe);
    tap_at(probe.window(), CONTROL_CENTRE);

    let popup = last_window().expect("the opened popup has its own window");
    tap_at(popup.window(), row_centre_in_popup(2));

    assert_eq!(*choices.borrow(), vec![2]);
    assert!(!probe.get_open());
}

#[test]
fn pressing_outside_the_popup_closes_it_without_choosing() {
    let probe = probe();
    probe.set_options(options(OPTION_COUNT));
    let choices = recorded_choices(&probe);
    tap_at(probe.window(), CONTROL_CENTRE);
    assert!(probe.get_open());

    tap_at(probe.window(), OUTSIDE_POINT);

    assert!(!probe.get_open());
    assert!(choices.borrow().is_empty());
}

#[test]
fn the_popup_opens_scrolled_so_the_selected_row_is_visible() {
    let probe = probe();
    probe.set_options(options(OPTION_COUNT));
    probe.set_selected(SELECTED_FAR_DOWN);

    tap_at(probe.window(), CONTROL_CENTRE);

    let first = usize::try_from(probe.get_first_visible_row()).expect("first row is not negative");
    let selected = usize::try_from(SELECTED_FAR_DOWN).expect("selected row is not negative");
    assert!(
        first <= selected && selected < first + VISIBLE_ROWS,
        "first visible row {first} does not show row {selected}"
    );
}
