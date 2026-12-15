use super::*;

#[test]
fn dropped_snaps_an_island_near_top_center() {
    let (landed, saved) = dropped(
        rect(887, 8, 1033, 44),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::TopCenter))
    );
}

#[test]
fn dropped_snaps_at_exactly_the_threshold() {
    let (landed, saved) = dropped(
        rect(40, 8, 186, 44),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(8, 8, HorizontalAnchor::Left, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(8, 8, HorizontalAnchor::Left, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::TopLeft))
    );
}

#[test]
fn dropped_keeps_an_island_one_pixel_beyond_the_threshold() {
    let (landed, saved) = dropped(
        rect(41, 8, 187, 44),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(41, 8, HorizontalAnchor::Left, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(41, 8, HorizontalAnchor::Left, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 41, y: 8 })
    );
}

#[test]
fn dropped_places_an_island_dropped_in_the_open() {
    let (landed, saved) = dropped(
        rect(100, 300, 246, 336),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(100, 300, HorizontalAnchor::Left, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(100, 300, HorizontalAnchor::Left, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 100, y: 300 })
    );
}

#[test]
fn dropped_measures_a_free_point_from_the_island_edges() {
    let (landed, saved) = dropped(
        rect(1207, 600, 1353, 636),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(1353, 636, HorizontalAnchor::Right, VerticalAnchor::Bottom),
    );
    assert_eq!(
        landed,
        spot(1353, 636, HorizontalAnchor::Right, VerticalAnchor::Bottom)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 1353, y: 636 })
    );
}

#[test]
fn dropped_stores_a_free_point_relative_to_the_monitor_work_area() {
    let (landed, saved) = dropped(
        rect(2020, 600, 2166, 636),
        &second(),
        MARGIN,
        THRESHOLD,
        spot(2020, 600, HorizontalAnchor::Left, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(2020, 600, HorizontalAnchor::Left, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY2"), Placement::Free { x: 100, y: 600 })
    );
}

#[test]
fn dropped_snaps_an_island_near_the_far_bottom_right() {
    let (landed, saved) = dropped(
        rect(4326, 1356, 4472, 1392),
        &second(),
        MARGIN,
        THRESHOLD,
        spot(4472, 1392, HorizontalAnchor::Right, VerticalAnchor::Bottom),
    );
    assert_eq!(
        landed,
        spot(4472, 1392, HorizontalAnchor::Right, VerticalAnchor::Bottom)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY2"), snapped(Anchor::BottomRight))
    );
}

#[test]
fn every_dropped_position_resolves_back_to_its_spot() {
    let monitors = [first(), second()];
    let drops = [
        (rect(887, 8, 1033, 44), first()),
        (rect(40, 8, 186, 44), first()),
        (rect(41, 8, 187, 44), first()),
        (rect(100, 300, 246, 336), first()),
        (rect(1207, 600, 1353, 636), first()),
        (rect(2020, 600, 2166, 636), second()),
        (rect(4326, 1356, 4472, 1392), second()),
    ];
    for (island, monitor) in drops {
        let moved = free_spot(island, monitor.work_area);
        let (landed, saved) = dropped(island, &monitor, MARGIN, THRESHOLD, moved);
        let placed = resolve(&saved, &monitors, MARGIN, false).expect("two monitors");
        assert_eq!(placed.spot, landed, "island {island:?} on {}", monitor.name);
        assert_eq!(placed.work_area, monitor.work_area);
    }
}

#[test]
fn dropped_keeps_the_moved_spot_when_the_free_alignment_matches() {
    let (landed, saved) = dropped(
        rect(827, 300, 1008, 336),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(917, 300, HorizontalAnchor::Center, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(917, 300, HorizontalAnchor::Center, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 917, y: 300 })
    );
}

#[test]
fn dropped_prefers_the_moved_spot_over_the_rounded_free_spot() {
    let (landed, saved) = dropped(
        rect(826, 300, 1008, 336),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(918, 300, HorizontalAnchor::Center, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(918, 300, HorizontalAnchor::Center, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 918, y: 300 })
    );
}

#[test]
fn dropped_uses_the_free_spot_when_the_moved_alignment_differs() {
    let (landed, saved) = dropped(
        rect(100, 300, 246, 336),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(173, 318, HorizontalAnchor::Center, VerticalAnchor::Top),
    );
    assert_eq!(
        landed,
        spot(100, 300, HorizontalAnchor::Left, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), Placement::Free { x: 100, y: 300 })
    );
}

#[test]
fn dropped_snaps_even_when_the_moved_spot_is_far_away() {
    let (landed, saved) = dropped(
        rect(887, 8, 1033, 44),
        &first(),
        MARGIN,
        THRESHOLD,
        spot(500, 900, HorizontalAnchor::Right, VerticalAnchor::Bottom),
    );
    assert_eq!(
        landed,
        spot(960, 8, HorizontalAnchor::Center, VerticalAnchor::Top)
    );
    assert_eq!(
        saved,
        position(Some("\\\\.\\DISPLAY1"), snapped(Anchor::TopCenter))
    );
}
