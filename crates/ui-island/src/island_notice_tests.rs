use crate::IslandWindow;
use crate::bridge::{CollapsedView, IslandOdometers};
use crate::test_platform::island_in_bundled_font;
use magic_island_ui_kit::test_platform::render_last_window;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 200;
const NOTCH_GAP: f32 = 320.0;
const TOLERANCE_PX: f32 = 0.5;
const SHORT_TITLE: &str = "Claude · 7d";
const SHORT_DETAIL: &str = "23% left · resets in 2d 4h";
const LONG_DETAIL: &str = "detail ";
const LONG_DETAIL_REPEATS: usize = 25;
const TITLE_INSET_PX: f32 = 14.0 + 16.0 + 8.0;

fn collapsed_pill() -> CollapsedView {
    CollapsedView {
        running: true,
        amount: "8888".to_string(),
        speed: String::new(),
        count: 2,
        providers: Vec::new(),
        ring_visible: true,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
        ..Default::default()
    }
}

fn island(notch_gap: f32) -> IslandWindow {
    let island = island_in_bundled_font();
    island.set_notch_gap(notch_gap);
    IslandOdometers::default().show_collapsed(&island, &collapsed_pill());
    render_last_window(WIDTH, HEIGHT);
    island
}

fn show_notice(island: &IslandWindow, presence: f32, title: &str, detail: &str) {
    island.set_notice_provider("claude".into());
    island.set_notice_title(title.into());
    island.set_notice_detail(detail.into());
    island.set_notice_presence(presence);
    render_last_window(WIDTH, HEIGHT);
}

fn assert_px(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= TOLERANCE_PX,
        "{what}: {actual} px, expected {expected} px"
    );
}

#[test]
fn without_a_notice_the_island_keeps_the_pill_at_every_expansion() {
    for notch_gap in [0.0, NOTCH_GAP] {
        let island = island(notch_gap);
        let pill_width = island.get_island_width();
        let pill_height = island.get_island_height();
        for expansion in [0.0, 0.5, 1.0] {
            island.set_expansion(expansion);
            render_last_window(WIDTH, HEIGHT);
            let case = format!("notch gap {notch_gap}, expansion {expansion}");
            let expected_width =
                pill_width + (island.get_expanded_width() - pill_width) * expansion;
            let expected_height =
                pill_height + (island.get_expanded_height() - pill_height) * expansion;
            assert_px(island.get_island_width(), expected_width, &case);
            assert_px(island.get_island_height(), expected_height, &case);
            assert!(!island.get_notice_visible(), "{case}: notice is visible");
            assert_px(island.get_notice_row_opacity(), 0.0, &case);
            assert_px(island.get_notice_collapsed_opacity(), 1.0, &case);
        }
    }
}

#[test]
fn a_notice_widens_the_pill_to_its_row_but_never_below_the_pill() {
    for (title, detail, wider) in [(SHORT_TITLE, SHORT_DETAIL, true), ("", "", false)] {
        let island = island(0.0);
        let pill_width = island.get_island_width();
        show_notice(&island, 1.0, title, detail);
        let notice_width = island.get_notice_width();
        let case = format!("title {title:?}");
        if wider {
            assert!(
                notice_width > pill_width,
                "{case}: notice {notice_width} px is not wider than the pill {pill_width} px"
            );
        } else {
            assert_px(notice_width, pill_width, &case);
        }
        assert_px(island.get_island_width(), notice_width, &case);
        assert_px(
            island.get_island_height(),
            island.get_collapsed_height(),
            &case,
        );
    }
}

#[test]
fn a_long_detail_takes_the_expanded_width_and_is_elided_after_the_title() {
    let island = island(0.0);
    let long_detail = LONG_DETAIL.repeat(LONG_DETAIL_REPEATS);
    show_notice(&island, 1.0, SHORT_TITLE, &long_detail);
    assert_px(
        island.get_notice_width(),
        island.get_expanded_width(),
        "notice width",
    );
    assert_px(
        island.get_island_width(),
        island.get_expanded_width(),
        "island width",
    );
    assert_px(
        island.get_notice_title_x() - island.get_island_x(),
        TITLE_INSET_PX,
        "title x",
    );
    assert!(
        island.get_notice_detail_width() < island.get_notice_detail_preferred_width(),
        "detail {} px is not elided below its preferred {} px",
        island.get_notice_detail_width(),
        island.get_notice_detail_preferred_width()
    );
}

#[test]
fn a_notch_moves_the_notice_to_a_second_line_under_the_pill_row() {
    let island = island(NOTCH_GAP);
    let pill_width = island.get_island_width();
    show_notice(&island, 1.0, SHORT_TITLE, SHORT_DETAIL);
    assert_px(
        island.get_island_height(),
        2.0 * island.get_collapsed_height(),
        "island height",
    );
    assert_px(
        island.get_notice_y(),
        island.get_collapsed_height(),
        "notice y",
    );
    assert!(
        island.get_notice_width() >= pill_width,
        "notice {} px is narrower than the pill {pill_width} px",
        island.get_notice_width()
    );
}

#[test]
fn half_presence_puts_the_width_halfway_and_centres_the_notice() {
    let island = island(0.0);
    let pill_width = island.get_island_width();
    show_notice(&island, 0.5, SHORT_TITLE, SHORT_DETAIL);
    let notice_width = island.get_notice_width();
    assert_px(
        island.get_island_width(),
        pill_width + (notice_width - pill_width) * 0.5,
        "island width",
    );
    let centred_title_x =
        island.get_island_x() + (island.get_island_width() - notice_width) / 2.0 + TITLE_INSET_PX;
    assert_px(island.get_notice_title_x(), centred_title_x, "title x");
}

#[test]
fn overshoot_grows_the_pill_past_the_notice_width_and_fades_the_pill_out() {
    let island = island(0.0);
    let pill_width = island.get_island_width();
    show_notice(&island, 1.08, SHORT_TITLE, SHORT_DETAIL);
    let notice_width = island.get_notice_width();
    assert_px(
        island.get_island_width(),
        pill_width + (notice_width - pill_width) * 1.08,
        "island width",
    );
    assert_px(island.get_notice_row_opacity(), 1.0, "notice opacity");
    assert_px(island.get_notice_collapsed_opacity(), 0.0, "pill opacity");
}

#[test]
fn a_full_notice_at_full_expansion_fills_the_expanded_island() {
    for notch_gap in [0.0, NOTCH_GAP] {
        let island = island(notch_gap);
        island.set_expansion(1.0);
        show_notice(&island, 1.0, SHORT_TITLE, SHORT_DETAIL);
        let case = format!("notch gap {notch_gap}");
        assert_px(
            island.get_island_width(),
            island.get_expanded_width(),
            &case,
        );
        assert_px(
            island.get_island_height(),
            island.get_expanded_height(),
            &case,
        );
        assert_px(island.get_notice_collapsed_opacity(), 0.0, &case);
    }
}
