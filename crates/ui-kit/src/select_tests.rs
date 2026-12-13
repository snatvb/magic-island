use crate::SelectProbe;
use crate::offscreen::last_window;
use slint::platform::{WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

const CONTROL_CENTRE: (f32, f32) = (160.0, 36.0);
const FIRST_ROW_CENTRE: (f32, f32) = (120.0, 54.0);
const ROW_STEP: f32 = 28.0;

fn probe() -> SelectProbe {
    crate::test_platform::install();
    let probe = SelectProbe::new().expect("select probe on the software platform");
    probe.set_options(ModelRc::new(VecModel::from(
        ["apple", "banana", "cherry", "avocado"]
            .map(SharedString::from)
            .to_vec(),
    )));
    probe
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

fn open_popup(
    probe: &SelectProbe,
) -> Rc<slint::platform::software_renderer::MinimalSoftwareWindow> {
    tap(probe.window(), CONTROL_CENTRE);
    last_window().expect("the opened popup has its own window")
}

fn type_text(window: &slint::Window, text: &str) {
    for character in text.chars() {
        let text = SharedString::from(character);
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }
    slint::platform::update_timers_and_animations();
}

fn press_escape(window: &slint::Window) {
    let text = SharedString::from("\x1b");
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
    slint::platform::update_timers_and_animations();
}

fn recorded_choices(probe: &SelectProbe) -> Rc<RefCell<Vec<i32>>> {
    let choices = Rc::new(RefCell::new(Vec::new()));
    let recorded = choices.clone();
    probe.on_chosen(move |index| recorded.borrow_mut().push(index));
    choices
}

#[test]
fn the_closed_control_shows_the_selected_option() {
    let probe = probe();
    probe.set_selected(1);
    slint::platform::update_timers_and_animations();
    assert_eq!(probe.get_shown_text(), "banana");

    probe.set_selected(2);
    slint::platform::update_timers_and_animations();
    assert_eq!(probe.get_shown_text(), "cherry");
}

#[test]
fn a_click_outside_closes_the_popup_without_choosing() {
    let probe = probe();
    let choices = recorded_choices(&probe);
    open_popup(&probe);
    assert!(probe.get_open(), "the control did not open the popup");

    tap(probe.window(), (300.0, 340.0));
    assert!(!probe.get_open(), "a click outside did not close the popup");
    assert!(choices.borrow().is_empty(), "a click outside chose a row");
}

#[test]
fn the_searchable_select_filters_and_maps_choices_back() {
    let probe = probe();
    let choices = recorded_choices(&probe);

    let popup = open_popup(&probe);
    type_text(popup.window(), "ch");
    press_escape(popup.window());
    assert!(!probe.get_open(), "Esc closes the popup");

    let popup = open_popup(&probe);
    type_text(popup.window(), "ch");
    tap(popup.window(), FIRST_ROW_CENTRE);
    assert_eq!(
        &*choices.borrow(),
        &[2],
        "cherry is the only match and reports its index in the full options"
    );

    let popup = open_popup(&probe);
    type_text(popup.window(), "a");
    tap(
        popup.window(),
        (FIRST_ROW_CENTRE.0, FIRST_ROW_CENTRE.1 + 2.0 * ROW_STEP),
    );
    assert_eq!(
        &*choices.borrow(),
        &[2, 3],
        "avocado is the third match of 'a' and reports its full index"
    );

    let popup = open_popup(&probe);
    tap(popup.window(), FIRST_ROW_CENTRE);
    assert_eq!(
        &*choices.borrow(),
        &[2, 3, 0],
        "reopening clears the search, so apple is the first row again"
    );
}

#[test]
fn a_search_that_matches_nothing_keeps_the_popup_open_with_one_line() {
    let probe = probe();
    let choices = recorded_choices(&probe);

    let popup = open_popup(&probe);
    type_text(popup.window(), "haiфыв");
    assert!(
        probe.get_open(),
        "the popup stays open when the search matches nothing"
    );
    tap(popup.window(), FIRST_ROW_CENTRE);
    assert!(
        probe.get_open(),
        "the No-results line keeps the popup open one row below the search field"
    );
    assert!(
        choices.borrow().is_empty(),
        "the No-results line is not a row"
    );
}

#[test]
fn a_scrolled_list_keeps_each_rows_right_edge_clickable() {
    let probe = probe();
    let choices = recorded_choices(&probe);
    probe.set_options(ModelRc::new(VecModel::from(
        (0..20)
            .map(|i| SharedString::from(format!("row-{i}")))
            .collect::<Vec<_>>(),
    )));
    let popup = open_popup(&probe);
    tap(popup.window(), (224.0, 54.0));
    assert_eq!(
        &*choices.borrow(),
        &[0],
        "with enough rows to scroll, a tap near the right edge of the first row hits the row, not the scrollbar"
    );
}
