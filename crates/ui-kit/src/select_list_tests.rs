use crate::SelectListProbe;
use crate::offscreen::last_window;
use slint::Global;
use slint::platform::{WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

const CONTROL_CENTRE: (f32, f32) = (160.0, 36.0);
const POPUP_CENTRE_X: f32 = 120.0;
const FIRST_ROW_CENTRE_Y: f32 = 18.0;
const ROW_STEP: f32 = 28.0;
const VISIBLE_ROWS: usize = 10;
const OPTION_COUNT: usize = 40;
const SELECTED_FAR_DOWN: i32 = 20;

fn probe() -> SelectListProbe {
    crate::test_platform::install();
    SelectListProbe::new().expect("select list probe on the software platform")
}

fn options(count: usize) -> ModelRc<SharedString> {
    let labels: Vec<SharedString> = (0..count)
        .map(|index| SharedString::from(format!("Font {index}")))
        .collect();
    ModelRc::new(VecModel::from(labels))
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

fn row_centre_in_popup(index: usize) -> (f32, f32) {
    (
        POPUP_CENTRE_X,
        FIRST_ROW_CENTRE_Y + ROW_STEP * index as f32,
    )
}

fn recorded_choices(probe: &SelectListProbe) -> Rc<RefCell<Vec<i32>>> {
    let choices = Rc::new(RefCell::new(Vec::new()));
    let recorded = choices.clone();
    probe.on_chosen(move |index| recorded.borrow_mut().push(index));
    choices
}

#[test]
fn the_list_opens_scrolled_so_the_selected_row_is_visible() {
    let probe = probe();
    probe.set_options(options(OPTION_COUNT));
    probe.set_selected(SELECTED_FAR_DOWN);

    tap(probe.window(), CONTROL_CENTRE);
    last_window().expect("the opened popup has its own window");
    slint::platform::update_timers_and_animations();

    let first = crate::SelectListState::get(&probe).get_first_visible_row();
    let selected = SELECTED_FAR_DOWN;
    assert!(
        first <= selected && selected < first + VISIBLE_ROWS as i32,
        "first visible row {first} does not show row {selected}"
    );
}

#[test]
fn pressing_a_row_chooses_its_full_index_and_closes_the_popup() {
    let probe = probe();
    probe.set_options(options(OPTION_COUNT));
    probe.set_selected(0);
    let choices = recorded_choices(&probe);

    tap(probe.window(), CONTROL_CENTRE);
    let popup = last_window().expect("the opened popup has its own window");
    tap(popup.window(), row_centre_in_popup(2));

    assert_eq!(*choices.borrow(), vec![2]);
    assert!(!probe.get_open(), "choosing a row closes the popup");
}