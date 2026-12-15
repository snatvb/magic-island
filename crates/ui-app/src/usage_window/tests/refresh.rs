use super::*;
#[test]
fn the_redelivered_month_and_a_later_refresh_both_reach_the_window() {
    let window = open_window();
    state(&window).set_period(period_index(UsagePeriod::Days30));
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle.clone());
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    panel.refresh();
    assert_eq!(seen.try_recv(), Ok(DataEvent::Refresh));
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::UsageRequested(UsagePeriod::Days30))
    );
    let mut recounting = report();
    recounting.period = UsagePeriod::Days30;
    recounting.ledger.recounting = true;
    deliver(&handle, recounting);
    assert_eq!(
        state(&window).get_status_text().to_string(),
        "Recounting older days…"
    );
    let landed = UsageReport {
        period: UsagePeriod::Days30,
        complete: true,
        ..report()
    };
    deliver(&handle, landed.clone());
    assert_eq!(state(&window).get_note().to_string(), "");
    assert!(!state(&window).get_total().to_string().starts_with('≥'));
    panel.refresh();
    assert!(state(&window).get_loading());
    deliver(&handle, landed);
    assert!(!state(&window).get_loading());
    assert_eq!(state(&window).get_note().to_string(), "");
}

#[test]
fn a_stale_reply_for_an_old_period_is_ignored() {
    let window = fresh_window();
    state(&window).set_period(0);
    state(&window).set_requested_period(0);
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    deliver(&handle, report());
    assert!(
        state(&window).get_loading(),
        "a stale reply must not end the spinner"
    );
    assert_eq!(state(&window).get_agents().row_count(), 0);
    assert!(handle.lock().unwrap().report.is_none());
}

#[test]
fn a_fresh_reply_ends_the_spinner_and_fills_the_chart() {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let width = 712usize + SIDEBAR;
    let lit_in = |buffer: &[slint::Rgb8Pixel], x0: usize, x1: usize, y0: usize, y1: usize| {
        (y0..y1).any(|y| {
            (x0..x1).any(|x| {
                let pixel = &buffer[y * width + x];
                pixel.r.max(pixel.g).max(pixel.b) > 60
            })
        })
    };
    let before = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    assert!(state(&window).get_loading());
    assert_eq!(state(&window).get_layers().row_count(), 0);
    assert!(
        lit_in(&before, SIDEBAR + 640, SIDEBAR + 700, 70, 110),
        "the spinner area stays dark while loading"
    );
    state(&window).set_requested_period(period_index(UsagePeriod::Days7));
    deliver(&handle, report());
    assert!(!state(&window).get_loading());
    assert_eq!(state(&window).get_layers().row_count(), 2);
    let after = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    assert!(
        !lit_in(&after, SIDEBAR + 640, SIDEBAR + 700, 70, 110),
        "the spinner still shows after the report arrived"
    );
    assert!(
        lit_in(&after, SIDEBAR + 120, SIDEBAR + 620, 240, 400),
        "the chart area stays empty after the report"
    );
}

#[test]
fn refresh_wakes_the_limits_once_and_requests_data_and_the_open_period() {
    let window = open_window();
    state(&window).set_period(0);
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle);
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    let (wake, woken) = mpsc::channel();
    panel.attach_wake(wake);
    panel.refresh();
    assert_eq!(woken.try_recv(), Ok(()), "the limits thread was not woken");
    assert!(
        woken.try_recv().is_err(),
        "the limits thread was woken twice"
    );
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::Refresh),
        "the data thread was not told to reload"
    );
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::UsageRequested(UsagePeriod::Hours24)),
        "the open window's period was not re-requested"
    );
    assert!(
        seen.try_recv().is_err(),
        "the data thread got more than the two events"
    );
}

#[test]
fn refresh_with_the_window_closed_reloads_data_but_requests_no_usage() {
    let panel = UsagePanel::new(usage_handle());
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    let (wake, woken) = mpsc::channel();
    panel.attach_wake(wake);
    panel.refresh();
    assert_eq!(woken.try_recv(), Ok(()), "the limits thread was not woken");
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::Refresh),
        "a closed window must still reload the data"
    );
    assert!(
        seen.try_recv().is_err(),
        "a closed window must not request usage"
    );
}

#[test]
fn refresh_after_the_window_was_closed_requests_no_usage() {
    magic_island_ui_kit::test_platform::install();
    let panel = UsagePanel::new(usage_handle());
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    let window = new_usage_window().expect("usage window on the software platform");
    panel.attach(&window);
    panel.open(&window);
    window.hide().expect("the window hides");
    while seen.try_recv().is_ok() {}
    panel.refresh();
    assert_eq!(seen.try_recv(), Ok(DataEvent::Refresh));
    assert!(
        seen.try_recv().is_err(),
        "a closed window must not request usage"
    );
}

#[test]
fn refresh_without_a_running_limits_thread_only_skips_the_wake() {
    let window = open_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle);
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    panel.refresh();
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::Refresh),
        "the data thread was not told to reload"
    );
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::UsageRequested(UsagePeriod::Days30)),
        "the open window's period was not re-requested"
    );
    assert!(
        seen.try_recv().is_err(),
        "the data thread got more than the two events"
    );
}

#[test]
fn the_refresh_button_is_drawn_right_of_the_period_switch() {
    let window = fresh_window();
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    assert!(
        window.get_refresh_x() >= window.get_period_switch_right(),
        "the refresh button starts at {} while the period switch ends at {}",
        window.get_refresh_x(),
        window.get_period_switch_right()
    );
    assert!(
        (window.get_refresh_height() - 32.0).abs() < 0.01,
        "the button is {} px tall while the switch is 32 px",
        window.get_refresh_height()
    );
    assert_eq!(
        window.get_refresh_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
    );
    let x0 = window.get_refresh_x().round() as usize;
    let x1 = window.get_refresh_right().round() as usize;
    let y0 = window.get_refresh_y().round() as usize;
    let y1 = (window.get_refresh_y() + window.get_refresh_height()).round() as usize;
    let glyph_ink = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let glyph = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|(x, y)| glyph_ink(*x, *y))
        .count();
    assert!(
        glyph >= 20,
        "the button box holds only {glyph} lit pixels, so the ↻ is not drawn"
    );
}

#[test]
fn a_pointer_click_on_the_usage_refresh_button_refreshes() {
    let window = fresh_window();
    state(&window).set_loading(false);
    magic_island_ui_kit::test_platform::render_last_window((712 + SIDEBAR) as u32, 620);
    let refreshed = Rc::new(Cell::new(0));
    let counter = Rc::clone(&refreshed);
    state(&window).on_refresh(move || counter.set(counter.get() + 1));
    let position = slint::LogicalPosition::new(
        window.get_refresh_x() + window.get_refresh_width() / 2.0,
        window.get_refresh_y() + window.get_refresh_height() / 2.0,
    );
    let button = slint::platform::PointerEventButton::Left;
    let screen = window.window();
    screen.dispatch_event(WindowEvent::PointerMoved { position });
    screen.dispatch_event(WindowEvent::PointerPressed { position, button });
    screen.dispatch_event(WindowEvent::PointerReleased { position, button });
    screen.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(
        refreshed.get(),
        1,
        "a click on the refresh button at ({}, {}) did not reach it",
        position.x,
        position.y
    );
}
