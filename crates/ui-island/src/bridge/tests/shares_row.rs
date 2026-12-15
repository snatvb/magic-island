use super::*;

fn shares_row_centre(island: &IslandWindow) -> slint::LogicalPosition {
    slint::LogicalPosition::new(
        island.get_shares_row_x() + island.get_shares_row_width() / 2.0,
        island.get_shares_row_y() + island.get_shares_row_height() / 2.0,
    )
}

#[test]
fn the_shares_row_reports_hover_once_in_and_once_out() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    assert!(island.get_shares_row_height() > 0.0, "the row has no box");
    assert!(
        island.get_shares_row_y() < island.get_refresh_link_y(),
        "the shares row must sit above the refresh line, not at {}",
        island.get_shares_row_y()
    );
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    island.on_shares_hover(move |hovered| {
        sink.borrow_mut().push(hovered);
    });
    let window = island.window();
    let centre = shares_row_centre(&island);
    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    assert_eq!(
        *events.borrow(),
        vec![true],
        "entering the row must report once"
    );
    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    assert_eq!(
        *events.borrow(),
        vec![true],
        "moving inside must not report again"
    );
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(*events.borrow(), vec![true, false]);
    let refresh = slint::LogicalPosition::new(
        island.get_refresh_link_x() + island.get_refresh_link_width() / 2.0,
        island.get_refresh_link_y() + island.get_refresh_link_height() / 2.0,
    );
    window.dispatch_event(WindowEvent::PointerMoved { position: refresh });
    assert_eq!(
        *events.borrow(),
        vec![true, false],
        "the pointer outside the row must not report again"
    );
}

#[test]
fn a_press_on_the_shares_row_presses_and_releases_the_drag() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let presses = Rc::new(Cell::new(0));
    let releases = Rc::new(Cell::new(0));
    let moves = Rc::new(Cell::new(0));
    let press_counter = presses.clone();
    let release_counter = releases.clone();
    let move_counter = moves.clone();
    island.on_drag_pressed(move || {
        press_counter.set(press_counter.get() + 1);
    });
    island.on_drag_released(move || {
        release_counter.set(release_counter.get() + 1);
    });
    island.on_drag_moved(move || {
        move_counter.set(move_counter.get() + 1);
    });
    let position = shares_row_centre(&island);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    let dragged = slint::LogicalPosition::new(position.x + 6.0, position.y);
    window.dispatch_event(WindowEvent::PointerMoved { position: dragged });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: dragged,
        button,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(presses.get(), 1, "the press never reached the drag");
    assert_eq!(releases.get(), 1, "the release never reached the drag");
    assert!(
        moves.get() >= 1,
        "moving over the row never reached the drag"
    );
}

#[test]
fn the_island_never_wants_the_cursor_for_the_shares_row() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved {
        position: shares_row_centre(&island),
    });
    assert!(!island.get_wants_pointer());
    window.dispatch_event(WindowEvent::PointerExited);
}
