use super::*;

fn amount_view(amount: &str) -> CollapsedView {
    CollapsedView {
        running: false,
        amount: amount.to_string(),
        speed: String::new(),
        count: 0,
        providers: Vec::new(),
        ring_visible: false,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
        ..Default::default()
    }
}

fn amount_cell(island: &IslandWindow, index: usize) -> Vec<u8> {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let left =
        (island.get_amount_x() + index as f32 * island.get_amount_digit_width()).round() as usize;
    let right = (island.get_amount_x() + (index + 1) as f32 * island.get_amount_digit_width())
        .ceil() as usize;
    let top = island.get_amount_y().round() as usize;
    let bottom = top + island.get_amount_digit_height().ceil() as usize;
    let mut region = Vec::new();
    for y in top..bottom {
        for x in left..right {
            let pixel = buffer[y * ISLAND_W as usize + x];
            for byte in [pixel.r, pixel.g, pixel.b] {
                region.push(byte);
            }
        }
    }
    region
}

fn row_cost_band(island: &IslandWindow, index: usize) -> Vec<u8> {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let content_right = (island.get_island_x() + island.get_island_width() - 14.0).round() as usize;
    let top = (island.get_island_y() + 51.0 + index as f32 * 28.0).round() as usize;
    let mut band = Vec::new();
    for y in top..top + 22 {
        for x in content_right - 64..content_right {
            let pixel = buffer[y * ISLAND_W as usize + x];
            for byte in [pixel.r, pixel.g, pixel.b] {
                band.push(byte);
            }
        }
    }
    band
}

#[test]
fn twin_rows_keep_their_own_odometers_when_they_swap_places() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let mut one = running_row("twin");
    one.id = "one".to_string();
    one.cost_usd = 1.0;
    let mut two = running_row("twin");
    two.id = "two".to_string();
    two.cost_usd = 9.0;
    odometers.show_expanded(
        &island,
        &expanded(vec![one.clone(), two.clone()], Vec::new()),
    );
    settle_island();
    let one_before = odometers.row_cost_identity(0).expect("the first row");
    let two_before = odometers.row_cost_identity(1).expect("the second row");
    assert_ne!(one_before, two_before, "the twins share one odometer");
    odometers.show_expanded(&island, &expanded(vec![two, one], Vec::new()));
    settle_island();
    assert_eq!(
        odometers.row_cost_identity(0),
        Some(two_before),
        "the swapped rows changed odometers instead of places"
    );
    assert_eq!(
        odometers.row_cost_identity(1),
        Some(one_before),
        "the swapped rows changed odometers instead of places"
    );
}

#[test]
fn the_collapsed_amount_rolls_its_changed_digit_and_holds_its_width() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &amount_view("9999"));
    settle_island();
    let right_before = amount_cell(&island, 3);
    let left_before = amount_cell(&island, 0);
    let width_before = island.get_island_width();
    assert!(right_before.iter().any(|byte| *byte > 0));
    odometers.show_collapsed(&island, &amount_view("9998"));
    magic_island_ui_kit::test_platform::advance_time(MID_ROLL);
    let rolling = amount_cell(&island, 3);
    let width_mid = island.get_island_width();
    settle_island();
    let landed = amount_cell(&island, 3);
    let width_settled = island.get_island_width();
    let unchanged_after = amount_cell(&island, 0);
    let reference = IslandWindow::new().expect("reference island");
    let reference_odometers = IslandOdometers::default();
    reference_odometers.show_collapsed(&reference, &amount_view("9998"));
    settle_island();
    let target = amount_cell(&reference, 3);
    assert_ne!(right_before, target, "8 and 9 must not render alike");
    assert_ne!(rolling, right_before, "the changed digit never moved");
    assert_ne!(
        rolling, landed,
        "the changed digit jumped straight to the target"
    );
    assert_eq!(landed, target, "the drum did not land on 8");
    assert_eq!(
        unchanged_after, left_before,
        "an unchanged digit moved while its sibling rolled"
    );
    assert!(
        (width_mid - width_before).abs() < 0.01 && (width_settled - width_before).abs() < 0.01,
        "the island width jumped over the roll: {width_before}, {width_mid}, {width_settled}"
    );
}

#[test]
fn the_collapsed_amount_sits_level_with_the_ring() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &running_view_showing(""));
    island.set_running_presence(1.0);
    island.set_speed_presence(0.0);
    settle_island();
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let left = island.get_amount_x().floor() as usize;
    let right = (island.get_amount_x() + island.get_amount_digit_width() * 6.0).ceil() as usize;
    let white = |x: usize, y: usize| {
        let pixel = &buffer[y * ISLAND_W as usize + x];
        pixel.r > 200 && pixel.g > 200 && pixel.b > 200
    };
    let rows: Vec<usize> = (0..ISLAND_H as usize)
        .filter(|&y| (left..right).any(|x| white(x, y)))
        .collect();
    let first = *rows.first().expect("the amount paints nothing");
    let last = *rows.last().expect("the amount paints nothing");
    let centre = (first + last) as f32 / 2.0;
    let ring_centre = island.get_island_y() + island.get_collapsed_height() / 2.0;
    assert!(
        (centre - ring_centre).abs() <= 1.0,
        "the amount ink runs y {first}..{last} (centre {centre}) while the ring is centred \
         at y={ring_centre}"
    );
}

#[test]
fn a_row_keeps_its_odometer_across_snapshots_and_a_new_row_shows_without_rolling() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let first = expanded(vec![running_row("keep")], Vec::new());
    odometers.show_expanded(&island, &first);
    settle_island();
    let identity_before = odometers
        .row_cost_identity(0)
        .expect("the first snapshot shows a row");
    let band_before = row_cost_band(&island, 0);
    assert!(band_before.iter().any(|byte| *byte > 0));
    let mut again = first.clone();
    again.rows[0].cost = "$1.23".into();
    again.rows.push(row_view(
        &running_row("extra"),
        false,
        utc("2026-11-25T06:20:00Z"),
        RowOptions::default(),
    ));
    odometers.show_expanded(&island, &again);
    magic_island_ui_kit::test_platform::advance_time(MID_ROLL);
    let band_rolling = row_cost_band(&island, 0);
    let extra_rolling = row_cost_band(&island, 1);
    settle_island();
    let band_landed = row_cost_band(&island, 0);
    let extra_landed = row_cost_band(&island, 1);
    assert_eq!(
        odometers.row_cost_identity(0),
        Some(identity_before),
        "the row got a new odometer between snapshots"
    );
    assert_ne!(band_rolling, band_before, "the row's cost never moved");
    assert_ne!(
        band_rolling, band_landed,
        "the row's cost jumped to the target"
    );
    assert_eq!(
        extra_rolling, extra_landed,
        "a brand-new row rolled its numbers"
    );
    let reference = IslandWindow::new().expect("reference island");
    reference.set_expansion(1.0);
    let reference_odometers = IslandOdometers::default();
    reference_odometers.show_expanded(&reference, &again);
    settle_island();
    assert_eq!(
        row_cost_band(&reference, 0),
        band_landed,
        "the row's cost did not land on its new value"
    );
}

#[test]
fn a_shorter_expanded_snapshot_drops_the_rows_it_no_longer_has() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    odometers.show_expanded(
        &island,
        &expanded(
            vec![
                running_row("alpha"),
                running_row("beta"),
                running_row("gamma"),
            ],
            Vec::new(),
        ),
    );
    settle_island();
    assert_eq!(island.get_rows().row_count(), 3);
    odometers.show_expanded(&island, &expanded(vec![running_row("alpha")], Vec::new()));
    settle_island();
    assert_eq!(
        island.get_rows().row_count(),
        1,
        "rows left over from the longer snapshot stayed in the model"
    );
}
