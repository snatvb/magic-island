use super::*;
use magic_island_core::island::LimitShare;
use magic_island_core::settings::ShareWindow;

const NOW: &str = "2026-11-25T06:20:00Z";
const SECOND_ROW_CENTRE_Y: f32 = 83.0;
const BETWEEN_ROWS_Y: usize = 69;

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
    switches.speed.set_share_window(window);
    switches
}

fn texts(view: &ExpandedView, row: usize) -> (String, String) {
    (
        view.rows[row].limit_share.to_string(),
        view.rows[row].other_share.to_string(),
    )
}

#[test]
fn a_row_carries_the_setting_window_share_and_the_other_window_share() {
    let snapshot = two_row_snapshot();
    let week = switches_with(ShareWindow::Week).expanded(&snapshot, utc(NOW));
    assert_eq!(texts(&week, 0), ("9.2%".to_string(), "41%".to_string()));
    let five_hour = switches_with(ShareWindow::FiveHour).expanded(&snapshot, utc(NOW));
    assert_eq!(
        texts(&five_hour, 0),
        ("41%".to_string(), "9.2%".to_string())
    );
    let off = switches_with(ShareWindow::Off).expanded(&snapshot, utc(NOW));
    assert_eq!(texts(&off, 0), (String::new(), String::new()));
}

#[test]
fn hovering_the_second_row_flips_only_its_share() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let view = switches_with(ShareWindow::Week).expanded(&two_row_snapshot(), utc(NOW));
    odometers.show_expanded(&island, &view);
    settle_island();
    let before = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    island.window().dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(200.0, SECOND_ROW_CENTRE_Y),
    });
    settle_island();
    let after = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let panel_top = island.get_collapsed_height() as usize;
    let changed_lines: Vec<usize> = before
        .iter()
        .zip(&after)
        .enumerate()
        .filter(|(_, (was, now))| was != now)
        .map(|(index, _)| index / ISLAND_W as usize)
        .filter(|line| *line > panel_top)
        .collect();
    assert!(!changed_lines.is_empty(), "the hovered row did not flip");
    assert!(
        changed_lines.iter().all(|line| *line > BETWEEN_ROWS_Y),
        "the first row changed too: lines {:?}..{:?}",
        changed_lines.first(),
        changed_lines.last()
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
