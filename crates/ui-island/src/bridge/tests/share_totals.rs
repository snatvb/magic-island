use super::*;

fn token_shares_window(models: &[(&str, u64)], agents: &[(&str, u64)]) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let mut snapshot = month_snapshot(&[], &[]);
    snapshot.month_models = token_share_list(models);
    snapshot.month_agents = token_share_list(agents);
    let view = expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Tokens,
        SharePeriod::Month,
        true,
    );
    show_expanded(&island, &view);
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    island
}

fn saturated(pixel: &slint::Rgb8Pixel) -> bool {
    let brightest = pixel
        .r
        .max(pixel.g)
        .max(pixel.b)
        .saturating_sub(pixel.r.min(pixel.g).min(pixel.b));
    brightest > 40
}

fn bright(pixel: &slint::Rgb8Pixel) -> bool {
    pixel.r > 0xc0 && pixel.g > 0xc0 && pixel.b > 0xc0
}

fn left_ring_centre(island: &IslandWindow, buffer: &[slint::Rgb8Pixel]) -> (usize, usize) {
    let left = (island.get_island_x() + 2.0) as usize;
    let right = (island.get_island_x() + 60.0) as usize;
    let mut bands: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (index, pixel) in buffer.iter().enumerate() {
        let x = index % 640;
        let y = index / 640;
        if x < left || x > right || !saturated(pixel) {
            continue;
        }
        match bands.last_mut() {
            Some(band) if y <= band.1 + 1 => {
                band.1 = y;
                band.2 = band.2.min(x);
                band.3 = band.3.max(x);
            }
            _ => bands.push((y, y, x, x)),
        }
    }
    let (top, bottom, from, to) = bands
        .into_iter()
        .max_by_key(|(top, bottom, _, _)| *bottom - *top)
        .expect("no coloured share ring on the left of the panel");
    let height = bottom - top + 1;
    let width = to - from + 1;
    assert!(
        (35..=45).contains(&height),
        "the tallest coloured block on the left is {height} rows tall at y {top}..={bottom}: \
         it is not the 40 row share ring"
    );
    assert!(
        (35..=45).contains(&width),
        "the share ring is {width} pixels wide at x {from}..={to}: it is not the 40 pixel ring"
    );
    ((from + to) / 2, (top + bottom) / 2)
}

fn hole_has_ink(buffer: &[slint::Rgb8Pixel], centre: (usize, usize)) -> bool {
    let (centre_x, centre_y) = centre;
    (-4..=4).any(|dy| {
        (-4..=4).any(|dx| {
            let x = (centre_x as isize + dx) as usize;
            let y = (centre_y as isize + dy) as usize;
            bright(&buffer[y * 640 + x])
        })
    })
}

#[test]
fn both_rings_of_the_same_spend_carry_the_same_total() {
    let snapshot = ring_snapshot(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_total, "$955");
    assert_eq!(view.agent_total, "$955");
}

#[test]
fn each_ring_shows_the_sum_of_its_own_entries() {
    let snapshot = ring_snapshot(
        &[("opus", 900.0), ("sonnet", 55.2)],
        &[("Claude", 955.2), ("OpenCode", 44.8)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_total, "$955");
    assert_eq!(view.agent_total, "$1.0k");
}

#[test]
fn the_token_ring_total_is_the_compact_token_sum() {
    let snapshot = token_snapshot(
        &[("opus", 250_000_000), ("sonnet", 49_000_000)],
        &[("Claude", 299_000_000)],
    );
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(view.model_total, "299M");
    assert_eq!(view.agent_total, "299M");
    assert_eq!(view.model_total, token_amount(299_000_000));
}

#[test]
fn the_total_adds_the_models_merged_into_other() {
    let snapshot = ring_snapshot(
        &[
            ("a", 50.0),
            ("b", 20.0),
            ("c", 10.0),
            ("d", 5.0),
            ("e", 3.0),
            ("f", 2.0),
        ],
        &[("Claude", 90.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[3].label, "Other");
    assert_eq!(view.model_total, "$90");
    assert_ne!(
        view.model_total, "$80",
        "the total dropped the entries merged into Other"
    );
}

#[test]
fn turning_the_rings_off_leaves_both_totals_empty() {
    let snapshot = ring_snapshot(&[("opus", 955.2)], &[("Claude", 955.2)]);
    let shown = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(shown.model_total, "$955");
    assert_eq!(shown.agent_total, "$955");
    let view = rings(&snapshot, ShareRings::Off, SharePeriod::Week);
    assert_eq!(view.model_total, "");
    assert_eq!(view.agent_total, "");
    assert!(!view.shares_visible);
}

#[test]
fn a_period_that_counted_nothing_leaves_both_totals_empty() {
    let snapshot = ring_snapshot(&[("opus", 955.2)], &[("Claude", 955.2)]);
    let shown = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(shown.model_total, "$955");
    assert_eq!(shown.agent_total, "$955");
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Today);
    assert_eq!(view.model_total, "");
    assert_eq!(view.agent_total, "");
    assert!(!view.shares_visible);
}

#[test]
fn an_unknown_month_leaves_both_totals_empty() {
    let snapshot = ring_snapshot(&[("opus", 955.2)], &[("Claude", 955.2)]);
    assert!(snapshot.month_usd.is_none());
    let shown = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(shown.model_total, "$955");
    assert_eq!(shown.agent_total, "$955");
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
    assert_eq!(view.model_total, "");
    assert_eq!(view.agent_total, "");
    assert!(!view.shares_visible);
}

#[test]
fn a_total_that_fits_the_hole_keeps_the_probe_size() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    for (size, width, label) in [
        (
            island.get_model_total_size(),
            island.get_model_total_width(),
            "model",
        ),
        (
            island.get_agent_total_size(),
            island.get_agent_total_width(),
            "agent",
        ),
    ] {
        assert!(
            width > 0.0,
            "the {label} total was measured as no width at all"
        );
        assert!(
            (size - 10.0).abs() < 0.01,
            "the {label} total \"$955\" is {width}px wide, it fits the hole yet is drawn at {size}px"
        );
        assert!(
            (width - 22.0).abs() < 0.5,
            "\"$955\" in the {label} hole measures {width}px at 10px and the 600 weight, \
             it is 22px there: the drawn text is not the text the probe measured"
        );
        assert!(
            width <= TOTAL_ROOM + 0.01,
            "the {label} total is {width}px wide, the hole offers only {TOTAL_ROOM}px at 10px"
        );
    }
}

#[test]
fn a_wide_total_shrinks_to_fit_the_hole() {
    for (island, label) in [
        (
            token_shares_window(
                &[("opus", 250_000_000), ("sonnet", 49_000_000)],
                &[("Claude", 299_000_000)],
            ),
            "299M",
        ),
        (
            shares_window(&[("opus", 120_000.0)], &[("Claude", 120_000.0)]),
            "$120k",
        ),
    ] {
        for (size, width, ring) in [
            (
                island.get_model_total_size(),
                island.get_model_total_width(),
                "model",
            ),
            (
                island.get_agent_total_size(),
                island.get_agent_total_width(),
                "agent",
            ),
        ] {
            assert!(
                size < 10.0,
                "{label} in the {ring} ring is drawn at the full 10px although it is {width}px wide"
            );
            assert!(
                size >= 8.0,
                "{label} in the {ring} ring shrank to {size}px, below the 8px floor"
            );
            assert!(
                width <= TOTAL_ROOM + 0.5,
                "{label} in the {ring} ring is still {width}px wide, the hole offers {TOTAL_ROOM}px"
            );
        }
    }
}

#[test]
fn the_total_in_the_hole_never_makes_the_panel_taller() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    assert!(island.get_shares_visible(), "the share line is not drawn");
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    assert!(
        hole_has_ink(&buffer, left_ring_centre(&island, &buffer)),
        "the panel height is compared while no total is drawn in the hole at all"
    );
    let with_totals = island.get_expanded_height();
    island.set_model_total(String::new().into());
    island.set_agent_total(String::new().into());
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    let without_totals = island.get_expanded_height();
    assert!(with_totals > 0.0, "the panel has no height at all");
    assert_eq!(
        with_totals, without_totals,
        "the totals in the holes changed the panel height: {with_totals}px with them, \
         {without_totals}px without them"
    );
}

#[test]
fn the_total_is_painted_in_the_hole_of_the_ring() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let centre = left_ring_centre(&island, &buffer);
    assert!(
        hole_has_ink(&buffer, centre),
        "nothing white is drawn in the hole of the left ring at {centre:?}: the total \"$955\" is missing"
    );
    island.set_model_total(String::new().into());
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let centre = left_ring_centre(&island, &buffer);
    assert!(
        !hole_has_ink(&buffer, centre),
        "an empty total still draws ink in the hole of the left ring at {centre:?}"
    );
}

#[test]
fn an_empty_total_takes_no_room_in_the_hole() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let full = island.get_model_total_width();
    assert!(
        full > TOTAL_ROOM / 2.0,
        "\"$955\" should use most of the {TOTAL_ROOM}px hole, it takes {full}px"
    );
    island.set_model_total(String::new().into());
    island.set_agent_total(String::new().into());
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    let empty = island.get_model_total_width();
    assert!(
        empty * 4.0 < full,
        "an empty total still takes {empty}px of the hole while \"$955\" takes {full}px"
    );
}
