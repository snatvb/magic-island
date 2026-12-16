use super::speed_switches::live_snapshot_with_row;
use super::*;

const REST_ISLAND_WIDTH: f32 = 207.0;
const REST_SPEED_SLOT: f32 = 58.0;

pub(super) fn island_showing_speed(speed: &str) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    show_settled(&island, &running_view_showing(speed));
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    island
}

const MAX_EMPTY_SPEED_GAP: usize = 19;

fn columns_with(buffer: &[slint::Rgb8Pixel], colour: (u8, u8, u8), tolerance: u8) -> Vec<usize> {
    (0..ISLAND_W as usize)
        .filter(|&x| {
            (0..ISLAND_H as usize).any(|y| {
                let pixel = buffer[y * ISLAND_W as usize + x];
                pixel.r.abs_diff(colour.0) <= tolerance
                    && pixel.g.abs_diff(colour.1) <= tolerance
                    && pixel.b.abs_diff(colour.2) <= tolerance
            })
        })
        .collect()
}

const TEXT_INK_FLOOR: u8 = 0x20;

fn last_ink_column_before(buffer: &[slint::Rgb8Pixel], end: usize) -> usize {
    (0..end)
        .rev()
        .find(|&x| {
            (0..ISLAND_H as usize).any(|y| buffer[y * ISLAND_W as usize + x].r >= TEXT_INK_FLOOR)
        })
        .unwrap_or_default()
}

fn ring_start_in(buffer: &[slint::Rgb8Pixel]) -> usize {
    let track = columns_with(buffer, (0x2c, 0x2c, 0x2e), 0);
    (ISLAND_W as usize / 2..)
        .find(|&start| (start..start + 12).all(|x| track.contains(&x)))
        .expect("a ring track wide enough to measure")
}

#[test]
fn show_collapsed_puts_the_speed_text_on_the_island() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut live = snapshot(
        running(vec![Provider::Claude], 1.0, 1),
        LimitRings::default(),
    );
    live.live_tokens_per_second = Some(98.4);
    show_collapsed(
        &island,
        &collapsed_view(
            &live,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    assert_eq!(island.get_speed().to_string(), "98 t/s");
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot(Collapsed::Idle { usd: Some(1.0) }, LimitRings::default()),
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    assert_eq!(island.get_speed().to_string(), "");
}

#[test]
fn the_island_hides_the_speed_text_when_the_switch_is_off() {
    let snapshot = live_snapshot_with_row(240.0);
    let on = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        true,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(on.speed, "240 t/s");
    let off = collapsed_view(
        &snapshot,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(off.speed, "", "an off switch must cost no words");
    assert_eq!(off.running, on.running);
    assert_eq!(off.amount, on.amount);
}

#[test]
fn an_off_speed_switch_leaves_the_running_island_as_narrow_as_an_island_without_speed() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let snapshot = live_snapshot_with_row(240.0);
    show_settled(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let with_speed = island.get_island_width();
    show_settled(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let off_width = island.get_island_width();
    assert!(
        with_speed > off_width,
        "the speed text costs no room even when it is shown: {with_speed} vs {off_width}"
    );
    let mut no_live = snapshot.clone();
    no_live.live_tokens_per_second = None;
    show_settled(
        &island,
        &collapsed_view(
            &no_live,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    assert!(
        (island.get_island_width() - off_width).abs() < 0.01,
        "an off switch leaves {}px of padding: an island that never measured speed is \
         {}px wide",
        island.get_island_width() - off_width,
        island.get_island_width()
    );
}

#[test]
fn the_collapsed_island_is_the_same_width_whatever_the_speed_shows() {
    let shown: Vec<(String, f32, f32)> = [
        "7 t/s", "42 t/s", "999 t/s", "9.9k t/s", "1.0k t/s", "10k t/s",
    ]
    .into_iter()
    .map(|speed| {
        let island = island_showing_speed(speed);
        (
            speed.to_string(),
            island.get_island_width(),
            island.get_speed_slot_width(),
        )
    })
    .collect();
    let first = &shown[0];
    assert!(first.2 > 0.0, "a shown speed takes room");
    for (speed, width, slot) in &shown {
        assert!(
            (width - first.1).abs() < 0.01,
            "\"{speed}\" changed the island's width: {width} vs {}",
            first.1
        );
        assert!(
            (slot - first.2).abs() < 0.01,
            "\"{speed}\" changed the speed slot: {slot} vs {}",
            first.2
        );
    }
}

#[test]
fn a_three_digit_speed_sits_one_plain_gap_after_the_count() {
    let island = island_showing_speed("999 t/s");
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let width = ISLAND_W as usize;
    let from = island.get_amount_x().ceil() as usize;
    let to = island.get_ring_x().floor() as usize;
    let column_has = |x: usize, test: &dyn Fn(u8, u8, u8) -> bool| {
        (0..ISLAND_H as usize).any(|y| {
            let pixel = &buffer[y * width + x];
            test(pixel.r, pixel.g, pixel.b)
        })
    };
    let grey = |r: u8, g: u8, b: u8| r.max(g).max(b) > 90 && r.max(g).max(b) - r.min(g).min(b) < 24;
    let speed = |r: u8, _: u8, b: u8| {
        (b > 150 && b.saturating_sub(r) > 60) || (r > 150 && r.saturating_sub(b) > 100)
    };
    let speed_start = (from..to)
        .find(|x| column_has(*x, &speed))
        .expect("the speed is drawn between the amount and the ring");
    let count_end = (from..speed_start)
        .rev()
        .find(|x| column_has(*x, &grey))
        .expect("the count is drawn before the speed");
    let gap = speed_start - count_end - 1;
    assert!(
        gap <= 11,
        "\"×2\" and \"⚡ 999 t/s\" stand {gap}px apart: the speed slot reserves room no shown speed uses"
    );
}

#[test]
fn the_amount_and_the_ring_stand_still_while_only_the_speed_changes() {
    let narrow = island_showing_speed("7 t/s");
    let amount_x = narrow.get_amount_x();
    let ring_x = narrow.get_ring_x();
    let wide = island_showing_speed("9.9k t/s");
    assert!(
        amount_x > 0.0 && ring_x > amount_x,
        "the island must draw the amount before the ring: {amount_x} vs {ring_x}"
    );
    assert!(
        (amount_x - wide.get_amount_x()).abs() < 0.01,
        "the amount slid while only the speed changed: {amount_x} vs {}",
        wide.get_amount_x()
    );
    assert!(
        (ring_x - wide.get_ring_x()).abs() < 0.01,
        "the ring slid while only the speed changed: {ring_x} vs {}",
        wide.get_ring_x()
    );
}

#[test]
fn the_island_at_rest_keeps_the_reviewed_width_and_speed_slot() {
    let island = island_showing_speed("240 t/s");
    let width = island.get_island_width();
    let slot = island.get_speed_slot_width();
    assert!(
        (slot - REST_SPEED_SLOT).abs() < 0.01,
        "the speed slot left its reviewed {REST_SPEED_SLOT} px: {slot}"
    );
    assert!(
        (width - REST_ISLAND_WIDTH).abs() < 0.01,
        "the island's resting width moved off the reviewed {REST_ISLAND_WIDTH} px: {width}"
    );
}

#[test]
fn an_empty_speed_block_leaves_no_gap_before_the_ring() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_running_presence(1.0);
    let snapshot = snapshot(
        running(vec![Provider::Claude], 2.0, 3),
        LimitRings::default(),
    );
    for show_speed in [true, false] {
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Both,
                OuterRing::FiveHour,
                show_speed,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        let buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let ring_start = ring_start_in(&buffer);
        let text_end = last_ink_column_before(&buffer, ring_start);
        let gap = ring_start - text_end;
        assert!(
            gap <= MAX_EMPTY_SPEED_GAP,
            "an empty speed block left a {gap}px gap before the ring with show_speed {show_speed}"
        );
    }
}
