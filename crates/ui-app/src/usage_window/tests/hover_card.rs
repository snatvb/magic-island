use super::*;
#[test]
fn the_axis_labels_and_tooltip_follow_the_local_start_of_a_point() {
    let local_midnight = chrono::NaiveDate::from_ymd_opt(2026, 12, 4)
        .expect("a day")
        .and_hms_opt(0, 0, 0)
        .expect("midnight");
    let mut report = report();
    report.points = vec![UsagePoint {
        start: utc("2026-12-03T21:00:00Z"),
        start_local: local_midnight,
        providers: Some(vec![used(Provider::Claude, 1.0, 1_000)]),
    }];
    let window = shown(report.clone());
    assert_eq!(state(&window).get_x_left().to_string(), "Dec 4");
    assert_eq!(state(&window).get_x_right().to_string(), "Dec 4");
    let tip = chart_tip(&report, 0, false).expect("a card for the point");
    assert_eq!(
        tip.title, "Dec 4",
        "the card must name the local day, not the UTC one"
    );
    assert_eq!(tip.rows[0].amount, "$1.00");
}

#[test]
fn the_hover_index_picks_the_nearest_point() {
    assert_eq!(hover_index(0.0, 3), 0);
    assert_eq!(hover_index(-0.2, 3), 0);
    assert_eq!(hover_index(0.5, 3), 1);
    assert_eq!(hover_index(1.0, 3), 2);
    assert_eq!(hover_index(1.8, 3), 2);
    assert_eq!(hover_index(0.4, 1), 0);
    assert_eq!(hover_index(0.4, 0), -1);
}

fn card_rows(tip: &ChartTip) -> Vec<(String, String, String)> {
    tip.rows
        .iter()
        .map(|row| {
            (
                row.provider.to_string(),
                row.name.to_string(),
                row.amount.to_string(),
            )
        })
        .collect()
}

fn row(provider: &str, name: &str, amount: &str) -> (String, String, String) {
    (provider.to_string(), name.to_string(), amount.to_string())
}

#[test]
fn the_card_lists_each_agent_of_the_point_and_their_total() {
    let money = chart_tip(&report(), 2, false).expect("a card for Nov 29");
    assert_eq!(money.title, "Nov 29");
    assert_eq!(
        card_rows(&money),
        [
            row("claude", "Claude", "$5,200.00"),
            row("opencode", "OpenCode", "$0.31")
        ]
    );
    assert_eq!(money.total, "$5,200.31");
    let tokens = chart_tip(&report(), 2, true).expect("a card for Nov 29");
    assert_eq!(
        card_rows(&tokens),
        [
            row("claude", "Claude", "300M"),
            row("opencode", "OpenCode", "12.3k")
        ]
    );
    assert_eq!(tokens.total, "300M");
    let claude_only = chart_tip(&report(), 0, false).expect("a card for Nov 27");
    assert_eq!(
        card_rows(&claude_only),
        [
            row("claude", "Claude", "$410.20"),
            row("opencode", "OpenCode", "$0.00")
        ],
        "an agent that spent nothing on a known day reads as zero, in the legend's order"
    );
    assert!(chart_tip(&report(), -1, false).is_none());
    assert!(chart_tip(&report(), 3, false).is_none());
}

#[test]
fn an_unknown_point_shows_a_dash_for_every_agent_and_the_total() {
    let tip = chart_tip(&report(), 1, false).expect("a card for Nov 28");
    assert_eq!(tip.title, "Nov 28");
    assert_eq!(
        card_rows(&tip),
        [
            row("claude", "Claude", "—"),
            row("opencode", "OpenCode", "—")
        ]
    );
    assert_eq!(tip.total, "—");
}

#[test]
fn hovering_without_a_press_shows_the_card() {
    let report = report();
    let (window, _panel) = attached(&report, 0);
    magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, SCREEN_HEIGHT);
    pointer_to(&window, over_point(&window, 2, report.points.len()));
    assert!(state(&window).get_hovered(), "a plain hover shows no card");
    assert_eq!(state(&window).get_tip_title(), "Nov 29");
    assert_eq!(state(&window).get_tip_rows().row_count(), 2);
    assert_eq!(state(&window).get_tip_total(), "$5,200.31");
}

#[test]
fn the_card_stays_inside_the_chart_at_both_edges() {
    let report = month_report();
    let last = report.points.len() - 1;
    for width in [560u32, 712, 1060].map(|page| page + SIDEBAR as u32) {
        let (window, _panel) = attached(&report, 1);
        magic_island_ui_kit::test_platform::render_last_window(width, 700);
        let chart_width = window.get_chart_width();
        for index in [0, last] {
            pointer_to(&window, over_point(&window, index, report.points.len()));
            assert!(
                state(&window).get_hovered(),
                "no card at point {index}, width {width}"
            );
            let left = window.get_card_x();
            let right = left + window.get_card_width();
            let top = window.get_card_y();
            let bottom = top + window.get_card_height();
            let at = format!(
                "point {index}, window {width}: card {left}..{right} x {top}..{bottom} in {chart_width} x {CHART_HEIGHT}"
            );
            assert!(left >= 0.0 && right <= chart_width, "{at}");
            assert!(top >= 0.0 && bottom <= CHART_HEIGHT, "{at}");
            if index == 0 {
                assert!(
                    left >= 8.0,
                    "the card covers the line at the left edge: {at}"
                );
            } else {
                assert!(
                    right <= chart_width - 8.0,
                    "the card covers the line at the right edge: {at}"
                );
            }
        }
    }
}

#[test]
fn the_card_never_covers_the_hover_line_and_stays_in_the_content() {
    let report = month_report();
    let count = report.points.len();
    for width in [560u32, 712, 1060].map(|page| page + SIDEBAR as u32) {
        let (window, _panel) = attached(&report, 1);
        magic_island_ui_kit::test_platform::render_last_window(width, 700);
        for index in 0..count {
            pointer_to(&window, over_point(&window, index, count));
            assert!(
                state(&window).get_hovered(),
                "no card at point {index}, width {width}"
            );
            let line = window.get_line_x();
            let left = window.get_card_x();
            let right = left + window.get_card_width();
            let at = format!("point {index}, window {width}: line {line}, card {left}..{right}");
            assert!(
                right <= line || left >= line + 1.0,
                "the card covers the line: {at}"
            );
            assert!(
                window.get_chart_x() + left >= window.get_content_x(),
                "the card leaves the content on the left: {at}"
            );
            assert!(right <= window.get_chart_width(), "{at}");
        }
    }
}

#[test]
fn a_card_taller_than_the_chart_stays_in_the_visible_part_of_the_page() {
    let report = month_report();
    for (name, height, scroll, rows) in [
        ("taller than the chart", 620, 0.0, 9),
        ("taller than the chart in the lowest window", 420, 0.0, 9),
        ("taller than the page", 420, 0.0, 40),
        ("the chart is partly scrolled away", 420, 100.0, 2),
    ] {
        let (window, _panel) = attached(&report, 0);
        state(&window).set_scroll_y(scroll);
        magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, height);
        state(&window).invoke_hovered_at(0.5);
        state(&window).set_tip_rows(model(vec![crate::ChartTipRow::default(); rows]));
        magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, height);
        assert!(state(&window).get_hovered(), "{name}: no card");
        let top = window.get_chart_y() + window.get_card_y();
        let bottom = top + window.get_card_height();
        let (view_top, view_bottom) = (window.get_view_top(), window.get_view_bottom());
        assert!(
            top >= view_top && bottom <= view_bottom,
            "{name}: card {top}..{bottom} in view {view_top}..{view_bottom}"
        );
    }
}

#[test]
fn scrolling_the_page_hides_the_card() {
    let (window, _panel) = attached(&month_report(), 0);
    magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, 420);
    state(&window).invoke_hovered_at(0.5);
    assert!(state(&window).get_hovered());
    state(&window).set_scroll_y(40.0);
    magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, 420);
    assert!(!state(&window).get_hovered());
}
