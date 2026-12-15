use super::*;

#[test]
fn the_today_and_week_totals_are_formatted_as_dollars() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(34.0) }, LimitRings::default());
    snapshot.today_usd = 34.0;
    snapshot.week_usd = 219.53;
    let view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    );
    assert_eq!(view.today, "$34.00");
    assert_eq!(view.week, "$219.53");
}

#[test]
fn the_footer_carries_three_totals_and_a_dash_while_the_month_is_unknown() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(34.0) }, LimitRings::default());
    snapshot.today_usd = 34.0;
    snapshot.week_usd = 219.53;
    let unknown = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    );
    assert_eq!(unknown.today, "$34.00");
    assert_eq!(unknown.week, "$219.53");
    assert_eq!(unknown.month, "—");
    snapshot.month_usd = Some(12345.674);
    let known = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    );
    assert_eq!(known.month, "$12345.67");
}

#[test]
fn three_wide_totals_still_fit_the_footer() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let snapshot = month_snapshot(&[("opus", 12345.67)], &[("Claude", 12345.67)]);
    let mut view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Month,
        true,
    );
    assert_eq!(view.month, "$12345.67");
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &view);
    let widest = "$12,345.67".to_string();
    view.today = widest.clone();
    view.week = widest.clone();
    view.month = widest.clone();
    odometers.show_expanded(&island, &view);
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let three = island.get_footer_width();
    view.month = String::new();
    odometers.show_expanded(&island, &view);
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let without_month = island.get_footer_width();
    assert!(
        three > without_month,
        "the 30 days column takes no room: {three}px with it, {without_month}px without it"
    );
    let room = island.get_footer_room();
    assert!(
        three <= room,
        "three \"$12,345.67\" columns need {three}px, the footer has {room}px"
    );
}
