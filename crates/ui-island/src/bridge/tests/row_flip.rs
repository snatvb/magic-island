use super::*;
use magic_island_island::LimitShare;
use magic_island_pricing::money::format_usd;
use magic_island_settings::{SHARE_WINDOW, ShareWindow};

const NOW: &str = "2026-11-25T06:20:00Z";
const SECOND_ROW_CENTRE_Y: f32 = 83.0;

fn shared_row(id: &str, week: f64, five_hour: f64) -> SessionRow {
    SessionRow {
        limit_share: LimitShare {
            week: Some(week),
            five_hour: Some(five_hour),
        },
        ..SessionRow::new(Provider::Claude, id)
    }
}

fn two_row_snapshot() -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.rows = vec![shared_row("a", 9.24, 41.0), shared_row("b", 3.0, 77.0)];
    snapshot
}

fn switches_with(window: ShareWindow) -> DisplaySwitches {
    let switches = switches(
        ShareRings::Money,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    switches.speed.choices().set(&SHARE_WINDOW, window);
    switches
}

const FIRST_ROW_CENTRE_Y: f32 = 55.0;

fn shown_shares(view: &ExpandedView) -> Vec<String> {
    view.rows
        .iter()
        .map(|row| row.limit_share.to_string())
        .collect()
}

#[test]
fn only_the_hovered_row_shows_the_other_window_and_off_keeps_shares_empty() {
    let snapshot = two_row_snapshot();
    let week = switches_with(ShareWindow::Week);
    assert_eq!(
        shown_shares(&week.expanded(&snapshot, utc(NOW))),
        ["9.2%", "3.0%"]
    );
    assert!(week.note_row_hover("b", true));
    assert_eq!(
        shown_shares(&week.expanded(&snapshot, utc(NOW))),
        ["9.2%", "77%"]
    );
    assert!(week.note_row_hover("a", true));
    assert!(!week.note_row_hover("b", false));
    assert_eq!(
        shown_shares(&week.expanded(&snapshot, utc(NOW))),
        ["41%", "3.0%"]
    );
    assert!(week.note_row_hover("a", false));
    assert_eq!(
        shown_shares(&week.expanded(&snapshot, utc(NOW))),
        ["9.2%", "3.0%"]
    );
    let off = switches_with(ShareWindow::Off);
    assert!(off.note_row_hover("a", true));
    assert_eq!(shown_shares(&off.expanded(&snapshot, utc(NOW))), ["", ""]);
}

fn row_share_band(island: &IslandWindow, index: usize) -> Vec<u8> {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let cost_left =
        (island.get_island_x() + island.get_island_width() - 14.0 - 64.0).round() as usize;
    let top = (island.get_island_y() + 51.0 + index as f32 * 28.0).round() as usize;
    let mut band = Vec::new();
    for y in top..top + 22 {
        for x in cost_left - 48..cost_left {
            let pixel = buffer[y * ISLAND_W as usize + x];
            band.extend([pixel.r, pixel.g, pixel.b]);
        }
    }
    band
}

fn hover_row_at(island: &IslandWindow, y: f32) {
    island.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(200.0, y),
    });
}

fn mid_roll() {
    std::thread::sleep(MID_ROLL);
    slint::platform::update_timers_and_animations();
}

#[test]
fn a_hovered_row_rolls_its_share_and_moving_on_rolls_it_back() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = Rc::new(IslandOdometers::default());
    let snapshot = two_row_snapshot();
    let switches = switches_with(ShareWindow::Week);
    odometers.show_expanded(&island, &switches.expanded(&snapshot, utc(NOW)));
    let flip = HoverFlip {
        island: island.as_weak(),
        latest: std::sync::Arc::new(std::sync::Mutex::new(Some(snapshot))),
        switches: switches.clone(),
        odometers: odometers.clone(),
        clock: Box::new(|| utc(NOW)),
    };
    island.on_row_hover(move |id, hovered| flip.row_hovered(&id, hovered));
    settle_island();
    let first_before = row_share_band(&island, 0);
    let second_before = row_share_band(&island, 1);
    hover_row_at(&island, SECOND_ROW_CENTRE_Y);
    mid_roll();
    let second_rolling = row_share_band(&island, 1);
    settle_island();
    let second_landed = row_share_band(&island, 1);
    assert_eq!(island.get_rows().row_data(1).unwrap().limit_share, "77%");
    assert_ne!(
        second_rolling, second_before,
        "the hovered row's share never moved"
    );
    assert_ne!(
        second_rolling, second_landed,
        "the hovered row's share jumped to the target"
    );
    assert_eq!(
        row_share_band(&island, 0),
        first_before,
        "the other row changed"
    );
    hover_row_at(&island, FIRST_ROW_CENTRE_Y);
    mid_roll();
    let first_rolling = row_share_band(&island, 0);
    settle_island();
    assert_eq!(island.get_rows().row_data(0).unwrap().limit_share, "41%");
    assert_eq!(island.get_rows().row_data(1).unwrap().limit_share, "3.0%");
    assert_ne!(
        first_rolling,
        row_share_band(&island, 0),
        "the first row's share jumped"
    );
    assert_ne!(
        row_share_band(&island, 0),
        first_before,
        "the first row never flipped"
    );
    assert_eq!(
        row_share_band(&island, 1),
        second_before,
        "the second row did not roll back"
    );
}

#[test]
fn a_press_on_a_row_still_drags_the_island() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let view = switches_with(ShareWindow::Week).expanded(&two_row_snapshot(), utc(NOW));
    odometers.show_expanded(&island, &view);
    settle_island();
    let presses = Rc::new(Cell::new(0));
    let releases = Rc::new(Cell::new(0));
    let press_counter = presses.clone();
    let release_counter = releases.clone();
    island.on_drag_pressed(move || press_counter.set(press_counter.get() + 1));
    island.on_drag_released(move || release_counter.set(release_counter.get() + 1));
    let position = slint::LogicalPosition::new(200.0, SECOND_ROW_CENTRE_Y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(
        presses.get(),
        1,
        "the press on the row never reached the drag"
    );
    assert_eq!(
        releases.get(),
        1,
        "the release on the row never reached the drag"
    );
}

fn costly_row(id: &str, week: f64, five_hour: f64, cost_usd: f64, tokens: u64) -> SessionRow {
    SessionRow {
        cost_usd,
        tokens,
        limit_share: LimitShare {
            week: Some(week),
            five_hour: Some(five_hour),
        },
        ..SessionRow::new(Provider::Claude, id)
    }
}

fn snapshot_with_rows(rows: Vec<SessionRow>) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.rows = rows;
    snapshot
}

fn shown_costs(view: &ExpandedView) -> Vec<String> {
    view.rows.iter().map(|row| row.cost.to_string()).collect()
}

fn two_costly_rows() -> IslandSnapshot {
    snapshot_with_rows(vec![
        costly_row("a", 9.24, 41.0, 2.5, 1_234_567),
        costly_row("b", 3.0, 77.0, 1.5, 4_500),
    ])
}

#[test]
fn an_off_share_hover_swaps_the_cost_and_leaves_both_shares_empty() {
    let snapshot = two_costly_rows();
    let off = switches_with(ShareWindow::Off);
    assert_eq!(
        shown_costs(&off.expanded(&snapshot, utc(NOW))),
        [format_usd(2.5), format_usd(1.5)]
    );
    assert!(off.note_row_hover("a", true));
    let shown = off.expanded(&snapshot, utc(NOW));
    assert_eq!(shown_costs(&shown), ["1.2M", format_usd(1.5).as_str()]);
    assert_eq!(shown_shares(&shown), ["", ""]);
    assert!(!off.note_row_hover("a", true));
    assert!(!off.note_row_hover("b", false));
    assert!(off.note_row_hover("a", false));
    assert_eq!(
        shown_costs(&off.expanded(&snapshot, utc(NOW))),
        [format_usd(2.5), format_usd(1.5)]
    );
}

#[test]
fn a_hovered_row_shows_tokens_while_its_share_flips() {
    let snapshot = two_costly_rows();
    let week = switches_with(ShareWindow::Week);
    assert!(week.note_row_hover("b", true));
    let shown = week.expanded(&snapshot, utc(NOW));
    assert_eq!(shown_shares(&shown), ["9.2%", "77%"]);
    assert_eq!(shown_costs(&shown), [format_usd(2.5).as_str(), "4.5k"]);
}
