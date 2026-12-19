use super::*;
#[test]
fn the_last_breakdown_row_is_reachable_by_scrolling() {
    let mut report = report();
    report.breakdown = (0..30)
        .map(|day| {
            let start = utc("2026-11-29T00:00:00Z") - chrono::Duration::days(day);
            TimeShare {
                start_local: start.naive_utc(),
                start,
                usd: day as f64,
                processed_tokens: 1_000,
                split: TypeSplit::default(),
            }
        })
        .collect();
    let window = fresh_window();
    state(&window).set_breakdown_choice(1);
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    let before = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    state(&window).set_scroll_y(400.0);
    let after = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    assert_ne!(before, after, "scrolling does not move the content");
    assert!(
        state(&window).get_scroll_y() > 0.0,
        "the viewport does not scroll"
    );
}

#[test]
fn a_redelivered_report_keeps_the_scroll_and_a_requested_one_goes_to_the_top() {
    let mut report = report();
    report.period = UsagePeriod::Days30;
    report.breakdown = (0..30)
        .map(|day| {
            let start = utc("2026-11-29T00:00:00Z") - chrono::Duration::days(day);
            TimeShare {
                start_local: start.naive_utc(),
                start,
                usd: day as f64,
                processed_tokens: 1_000,
                split: TypeSplit::default(),
            }
        })
        .collect();
    let window = open_window();
    state(&window).set_breakdown_choice(1);
    state(&window).set_period(period_index(report.period));
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle.clone());
    panel.refresh();
    deliver(&handle, report.clone());
    magic_island_ui_kit::test_platform::render_last_window((712 + SIDEBAR) as u32, 620);
    state(&window).set_scroll_y(160.0);
    magic_island_ui_kit::test_platform::render_last_window((712 + SIDEBAR) as u32, 620);
    let scrolled = state(&window).get_scroll_y();
    assert!(scrolled > 0.0, "the fixture must scroll");

    deliver(&handle, report);
    assert_eq!(state(&window).get_scroll_y(), scrolled);

    panel.refresh();
    assert_eq!(state(&window).get_scroll_y(), 0.0);
}
