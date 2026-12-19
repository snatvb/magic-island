use super::*;
use crate::RowTipTiming;
use std::time::Duration;

const ZERO_ROW: usize = 1;
const MODEL_ROWS: usize = 12;
const VISIBLE_ROWS: usize = 8;
const TALL: u32 = 1600;

fn mixed_split() -> TypeSplit {
    TypeSplit {
        cost: CostByType {
            input: 3.0,
            cache_read: 1.0,
            cache_write: 0.0,
            output: 4.0,
            agent_reported: 2.0,
        },
        tokens: TokenTotals {
            input: 600_000,
            cache_read: 300_000,
            cache_write: 0,
            output: 100_000,
        },
    }
}

fn model_share(index: usize) -> ModelShare {
    ModelShare {
        label: format!("model-{index}"),
        provider: Provider::Claude,
        usd: 10.0,
        processed_tokens: 1_000_000,
        share_percent: 8.0,
        split: if index == ZERO_ROW {
            TypeSplit::default()
        } else {
            mixed_split()
        },
    }
}

fn tip_report() -> UsageReport {
    let base = report();
    let breakdown = base
        .breakdown
        .iter()
        .map(|day| TimeShare {
            split: mixed_split(),
            ..*day
        })
        .collect();
    UsageReport {
        models: (0..MODEL_ROWS).map(model_share).collect(),
        breakdown,
        ..base
    }
}

fn labels(tip: &RowTip) -> Vec<(String, String, String)> {
    tip.types
        .iter()
        .map(|kind| {
            (
                kind.label.to_string(),
                kind.amount.to_string(),
                kind.share.to_string(),
            )
        })
        .collect()
}

fn line(label: &str, amount: &str, share: &str) -> (String, String, String) {
    (label.to_string(), amount.to_string(), share.to_string())
}

#[test]
fn the_cost_tip_lists_the_priced_types_of_the_row_and_hides_zeros() {
    let window = fresh_window();
    let colours = palette(&window);
    let tip = row_tip(&tip_report(), 0, true, false, &colours).expect("a tip for a priced row");
    assert_eq!(tip.label, "model-0");
    assert_eq!(tip.amount, "$10.00");
    assert_eq!(
        labels(&tip),
        vec![
            line("Input", "$3.00", "30.0 %"),
            line("Cache read", "$1.00", "10.0 %"),
            line("Output", "$4.00", "40.0 %"),
            line("Priced by agent", "$2.00", "20.0 %"),
        ]
    );
    let theme = window.global::<Theme>();
    let colours_shown: Vec<slint::Color> = tip.types.iter().map(|kind| kind.colour).collect();
    assert_eq!(
        colours_shown,
        vec![
            theme.get_speed(),
            theme.get_green(),
            theme.get_orange(),
            theme.get_secondary()
        ]
    );
    let strip: Vec<(f32, f32)> = tip
        .types
        .iter()
        .map(|kind| (kind.start, kind.fraction))
        .collect();
    let expected = [(0.0, 0.3), (0.3, 0.1), (0.4, 0.4), (0.8, 0.2)];
    for ((start, fraction), (want_start, want_fraction)) in strip.iter().zip(expected) {
        assert!((start - want_start).abs() < 1e-6, "{strip:?}");
        assert!((fraction - want_fraction).abs() < 1e-6, "{strip:?}");
    }
}

#[test]
fn the_tokens_tip_lists_four_token_types_without_the_agent_price() {
    let window = fresh_window();
    let tip = row_tip(&tip_report(), 0, true, true, &palette(&window)).expect("a tip");
    assert_eq!(tip.amount, "1M");
    assert_eq!(
        labels(&tip),
        vec![
            line("Input", "600k", "60.0 %"),
            line("Cache read", "300k", "30.0 %"),
            line("Output", "100k", "10.0 %"),
        ]
    );
}

#[test]
fn a_day_row_is_titled_by_its_date() {
    let window = fresh_window();
    let tip = row_tip(&tip_report(), 0, false, false, &palette(&window)).expect("a tip");
    assert_eq!(tip.label, "Nov 29");
    assert_eq!(tip.amount, "$5,200.31");
}

#[test]
fn a_row_without_any_split_or_out_of_the_table_has_no_tip() {
    let window = fresh_window();
    let colours = palette(&window);
    let report = tip_report();
    for tokens in [false, true] {
        assert_eq!(
            row_tip(&report, ZERO_ROW as i32, true, tokens, &colours),
            None
        );
        assert_eq!(
            row_tip(&report, MODEL_ROWS as i32, true, tokens, &colours),
            None
        );
        assert_eq!(row_tip(&report, -1, true, tokens, &colours), None);
    }
}

struct Timing {
    delay: u64,
    grace: u64,
    fade_in: u64,
    fade_out: u64,
    rise: f32,
}

fn timing(window: &AppWindow) -> Timing {
    let global = window.global::<RowTipTiming>();
    let millis = |value: i64| u64::try_from(value).expect("a positive duration");
    Timing {
        delay: millis(global.get_delay()),
        grace: millis(global.get_grace()),
        fade_in: millis(global.get_fade_in()),
        fade_out: millis(global.get_fade_out()),
        rise: global.get_rise(),
    }
}

fn advance(ms: u64) {
    magic_island_ui_kit::offscreen::set_virtual_time(
        magic_island_ui_kit::offscreen::now() + Duration::from_millis(ms),
    );
    slint::platform::update_timers_and_animations();
}

struct Table {
    window: AppWindow,
    panel: Rc<UsagePanel>,
    timing: Timing,
    height: u32,
}

impl Table {
    fn open(tab: i32) -> Table {
        let (window, panel) = attached(&tip_report(), tab);
        magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, TALL);
        let below_view = TALL as f32 - window.get_view_bottom();
        let last_bottom = window.get_rows_top()
            + (VISIBLE_ROWS - 1) as f32 * window.get_row_pitch()
            + window.get_row_height();
        let height = (last_bottom + 30.0 + below_view).ceil() as u32;
        magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, height);
        advance(0);
        let timing = timing(&window);
        Table {
            window,
            panel,
            timing,
            height,
        }
    }

    fn short(height: u32, limits: &[LimitGroup]) -> Table {
        let (window, panel) = attached(&tip_report(), 0);
        push_limits(&panel.handle, limits, clock());
        let timing = timing(&window);
        let table = Table {
            window,
            panel,
            timing,
            height,
        };
        table.wait(0);
        let position = (
            table.window.get_content_x() + 60.0,
            table.window.get_view_bottom() - 20.0,
        );
        table
            .window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(position.0, position.1),
                delta_x: 0.0,
                delta_y: table.window.get_view_top() - table.window.get_rows_top(),
            });
        table.wait(0);
        table
    }

    fn fully_visible_rows(&self) -> Vec<usize> {
        (0..MODEL_ROWS)
            .filter(|&index| index != ZERO_ROW)
            .filter(|&index| {
                self.row_top(index) >= self.window.get_view_top()
                    && self.row_bottom(index) <= self.window.get_view_bottom()
            })
            .collect()
    }

    fn room_above(&self, index: usize) -> f32 {
        self.row_top(index) - 4.0 - self.window.get_view_top()
    }

    fn room_below(&self, index: usize) -> f32 {
        self.window.get_view_bottom() - self.row_bottom(index) - 4.0
    }

    fn let_go(&self) {
        pointer_to(&self.window, (5.0, 5.0));
        self.wait(0);
        self.wait(self.timing.grace);
        self.wait(self.timing.fade_out);
        self.wait(self.timing.fade_out);
        self.assert_hidden("after letting go");
    }

    fn card_span(&self) -> (f32, f32) {
        let top = self.window.get_row_tip_y();
        (top, top + self.window.get_row_tip_height())
    }

    fn wait(&self, ms: u64) {
        advance(ms);
        magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, self.height);
    }

    fn row_top(&self, index: usize) -> f32 {
        self.window.get_rows_top() + index as f32 * self.window.get_row_pitch()
    }

    fn row_bottom(&self, index: usize) -> f32 {
        self.row_top(index) + self.window.get_row_height()
    }

    fn row_point(&self, index: usize) -> (f32, f32) {
        (
            self.window.get_content_x() + 60.0,
            self.row_top(index) + self.window.get_row_height() / 2.0,
        )
    }

    fn hover(&self, index: usize) {
        pointer_to(&self.window, self.row_point(index));
        self.wait(0);
    }

    fn leave_rows(&self) {
        pointer_to(
            &self.window,
            (
                self.window.get_content_x() + 60.0,
                self.window.get_rows_top() - 7.0,
            ),
        );
        self.wait(0);
    }

    fn show(&self, index: usize) {
        self.hover(index);
        self.wait(self.timing.delay);
        self.wait(self.timing.fade_in);
        assert!(self.shown(), "no card over row {index}");
    }

    fn shown(&self) -> bool {
        self.window.get_row_tip_shown()
    }

    fn row(&self) -> i32 {
        self.window.get_row_tip_row()
    }

    fn opacity(&self) -> f32 {
        self.window.get_row_tip_opacity()
    }

    fn assert_hidden(&self, when: &str) {
        assert!(!self.shown(), "{when}: the card is still shown");
        assert_eq!(self.opacity(), 0.0, "{when}: the card is still drawn");
    }
}

#[test]
fn the_card_appears_only_once_the_delay_has_passed() {
    let table = Table::open(0);
    table.hover(0);
    table.wait(table.timing.delay - 1);
    table.assert_hidden("a millisecond before the delay");
    table.wait(1);
    assert!(table.shown(), "no card at the delay");
    assert_eq!(table.row(), 0);
    let label = state(&table.window).get_row_tip_label();
    assert_eq!(label, "model-0");
}

#[test]
fn the_card_fades_in_and_rises_into_place() {
    let table = Table::open(0);
    table.hover(0);
    table.wait(table.timing.delay);
    let start_y = table.window.get_row_tip_y();
    let start_opacity = table.opacity();
    table.wait(table.timing.fade_in / 2);
    let middle_opacity = table.opacity();
    table.wait(table.timing.fade_in);
    let rest_y = table.window.get_row_tip_y();
    assert!(start_opacity < 0.05, "starts opaque: {start_opacity}");
    assert!(
        middle_opacity > 0.05 && middle_opacity < 1.0,
        "no fade: {middle_opacity}"
    );
    assert_eq!(table.opacity(), 1.0);
    assert!(
        (start_y - rest_y - table.timing.rise).abs() < 0.01,
        "starts at {start_y}, rests at {rest_y}"
    );
}

#[test]
fn crossing_rows_faster_than_the_delay_shows_nothing_until_the_pointer_rests() {
    let table = Table::open(0);
    let step = table.timing.delay - 50;
    table.hover(0);
    table.wait(step);
    table.hover(2);
    table.wait(step);
    table.hover(3);
    table.wait(step);
    table.assert_hidden("while crossing rows");
    table.wait(50);
    assert!(table.shown(), "no card once the pointer rested");
    assert_eq!(table.row(), 3);
}

#[test]
fn a_visible_card_switches_rows_at_once() {
    let table = Table::open(0);
    table.show(0);
    let first_y = table.window.get_row_tip_y();
    table.hover(2);
    assert!(table.shown());
    assert_eq!(table.row(), 2, "the card did not switch without waiting");
    assert_eq!(table.opacity(), 1.0, "the card faded between rows");
    let moved_y = table.window.get_row_tip_y();
    assert_eq!(moved_y - first_y, 2.0 * table.window.get_row_pitch());
    assert_eq!(state(&table.window).get_row_tip_label(), "model-2");
}

#[test]
fn the_card_waits_out_the_grace_then_fades_away() {
    let table = Table::open(0);
    table.show(0);
    table.leave_rows();
    table.wait(table.timing.grace - 1);
    assert!(table.shown(), "gone inside the grace");
    assert_eq!(table.opacity(), 1.0);
    table.wait(1);
    assert!(!table.shown(), "still settled after the grace");
    table.wait(table.timing.fade_out / 2);
    let fading = table.opacity();
    assert!(fading > 0.0 && fading < 1.0, "no fade out: {fading}");
    table.wait(table.timing.fade_out);
    table.assert_hidden("after the grace and the fade");
}

#[test]
fn coming_back_inside_the_grace_keeps_the_card() {
    let table = Table::open(0);
    table.show(0);
    table.leave_rows();
    table.wait(table.timing.grace - 10);
    table.hover(0);
    table.wait(table.timing.grace + table.timing.fade_out);
    assert!(
        table.shown(),
        "the card left although the pointer came back"
    );
    assert_eq!(table.opacity(), 1.0);
    assert_eq!(table.row(), 0);
}

#[test]
fn the_card_never_blocks_the_rows_under_it() {
    let table = Table::open(0);
    table.show(0);
    let under_card = (table.window.get_row_tip_x() + 20.0, table.row_point(2).1);
    assert!(
        under_card.1 > table.window.get_row_tip_y(),
        "row 2 is not under the card"
    );
    pointer_to(&table.window, under_card);
    table.wait(0);
    assert_eq!(table.row(), 2, "the card kept the pointer from row 2");
}

#[test]
fn the_hovered_row_is_highlighted_while_its_card_is_shown() {
    let table = Table::open(0);
    let x = (table.window.get_content_x() + 40.0) as usize;
    let y = (table.row_top(0) - 2.0) as usize;
    let pixel = || {
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(SCREEN_WIDTH, table.height)
            [y * SCREEN_WIDTH as usize + x]
    };
    let plain = pixel();
    table.hover(0);
    assert_eq!(pixel(), plain, "highlighted before the card");
    table.wait(table.timing.delay);
    assert_ne!(pixel(), plain, "no highlight under the card");
}

#[test]
fn the_card_sits_under_its_row_at_the_right_edge_of_the_table() {
    let table = Table::open(0);
    table.show(0);
    let right = table.window.get_row_tip_x() + table.window.get_row_tip_width();
    assert!(
        (right - table.window.get_content_right()).abs() < 0.01,
        "card ends at {right}, rows at {}",
        table.window.get_content_right()
    );
    assert_eq!(table.window.get_row_tip_y(), table.row_bottom(0) + 4.0);
}

#[test]
fn the_card_flips_above_the_last_row_near_the_bottom_of_the_view() {
    let table = Table::open(0);
    let last = VISIBLE_ROWS - 1;
    assert!(table.row_bottom(last) <= table.window.get_view_bottom());
    table.show(last);
    let top = table.window.get_row_tip_y();
    let bottom = top + table.window.get_row_tip_height();
    assert_eq!(bottom, table.row_top(last) - 4.0);
    assert!(top >= table.window.get_view_top());
}

#[test]
fn a_row_without_a_split_shows_no_card() {
    let table = Table::open(0);
    table.hover(ZERO_ROW);
    table.wait(table.timing.delay);
    table.wait(table.timing.fade_in);
    table.assert_hidden("over a row without a split");
}

#[test]
fn the_tokens_tab_fills_the_card_with_token_types() {
    let table = Table::open(1);
    table.show(0);
    let types = state(&table.window).get_row_tip_types();
    let shown: Vec<String> = types.iter().map(|kind| kind.label.to_string()).collect();
    assert_eq!(shown, ["Input", "Cache read", "Output"]);
    assert_eq!(state(&table.window).get_row_tip_amount(), "1M");
}

fn hides_at_once(trigger: impl Fn(&Table), what: &str) {
    let table = Table::open(0);
    table.show(0);
    trigger(&table);
    table.wait(0);
    table.assert_hidden(what);
    let pending = Table::open(0);
    pending.hover(0);
    pending.wait(pending.timing.delay / 2);
    trigger(&pending);
    pending.wait(pending.timing.delay);
    pending.assert_hidden(&format!("{what} while waiting"));
}

#[test]
fn scrolling_hides_the_card_at_once() {
    hides_at_once(
        |table| {
            let position = table.row_point(0);
            table
                .window
                .window()
                .dispatch_event(WindowEvent::PointerScrolled {
                    position: slint::LogicalPosition::new(position.0, position.1),
                    delta_x: 0.0,
                    delta_y: -40.0,
                });
            assert!(
                table.window.get_scrolled_by() > 0.0,
                "the wheel did not scroll"
            );
        },
        "a scroll",
    );
}

#[test]
fn switching_the_breakdown_hides_the_card_at_once() {
    hides_at_once(
        |table| state(&table.window).invoke_breakdown_chosen(1),
        "the day switch",
    );
}

#[test]
fn switching_the_tab_hides_the_card_at_once() {
    hides_at_once(
        |table| state(&table.window).invoke_tab_chosen(1),
        "the tab switch",
    );
}

#[test]
fn switching_the_period_hides_the_card_at_once() {
    hides_at_once(
        |table| state(&table.window).invoke_period_chosen(0),
        "the period switch",
    );
}

#[test]
fn a_new_report_hides_the_card_at_once() {
    hides_at_once(
        |table| deliver(&table.panel.handle, tip_report()),
        "a new report",
    );
}

fn two_limit_groups() -> Vec<LimitGroup> {
    let mut groups = limit_groups();
    groups.push(LimitGroup {
        provider: Provider::Codex,
        bars: groups[0].bars.clone(),
    });
    groups
}

#[test]
fn every_card_stays_inside_a_short_view() {
    for height in [520, 660] {
        let table = Table::short(height, &two_limit_groups());
        let rows = table.fully_visible_rows();
        assert!(!rows.is_empty(), "no row is visible at {height} px");
        for index in rows {
            table.show(index);
            let (top, bottom) = table.card_span();
            let at = format!(
                "row {index} at {height} px: card {top}..{bottom}, view {}..{}",
                table.window.get_view_top(),
                table.window.get_view_bottom()
            );
            assert!(top >= table.window.get_view_top() - 0.5, "{at}");
            assert!(bottom <= table.window.get_view_bottom() + 0.5, "{at}");
            assert!(bottom <= height as f32, "{at}");
            table.let_go();
        }
    }
}

fn cramped_rows(table: &Table, card_height: f32) -> Vec<usize> {
    table
        .fully_visible_rows()
        .into_iter()
        .filter(|&index| {
            table.room_above(index) < card_height && table.room_below(index) < card_height
        })
        .collect()
}

struct Placement {
    row: usize,
    card: (f32, f32),
    view: (f32, f32),
}

fn cramped_placements(roomier_above: bool) -> Vec<Placement> {
    let table = Table::short(520, &two_limit_groups());
    table.show(table.fully_visible_rows()[0]);
    let card_height = table.window.get_row_tip_height();
    table.let_go();
    let picked: Vec<usize> = cramped_rows(&table, card_height)
        .into_iter()
        .filter(|&index| (table.room_above(index) > table.room_below(index)) == roomier_above)
        .collect();
    assert!(!picked.is_empty(), "no cramped row with that side roomier");
    picked
        .into_iter()
        .map(|row| {
            table.show(row);
            let card = table.card_span();
            table.let_go();
            Placement {
                row,
                card,
                view: (table.window.get_view_top(), table.window.get_view_bottom()),
            }
        })
        .collect()
}

#[test]
fn a_cramped_row_with_more_room_above_gets_its_card_at_the_view_top() {
    for placement in cramped_placements(true) {
        assert_eq!(placement.card.0, placement.view.0, "row {}", placement.row);
    }
}

#[test]
fn a_cramped_row_with_more_room_below_gets_its_card_at_the_view_bottom() {
    for placement in cramped_placements(false) {
        assert_eq!(placement.card.1, placement.view.1, "row {}", placement.row);
    }
}

#[test]
fn at_the_minimum_window_height_a_card_taller_than_the_view_pins_to_its_top() {
    for limits in [Vec::new(), two_limit_groups()] {
        let table = Table::short(420, &limits);
        let rows = table.fully_visible_rows();
        assert!(!rows.is_empty(), "no row is visible at 420 px");
        for index in rows {
            table.show(index);
            let (top, bottom) = table.card_span();
            let view_top = table.window.get_view_top();
            let view_bottom = table.window.get_view_bottom();
            let at = format!("row {index}: card {top}..{bottom}, view {view_top}..{view_bottom}");
            if bottom - top > view_bottom - view_top {
                assert_eq!(top, view_top, "{at}");
            } else {
                assert!(top >= view_top - 0.5 && bottom <= view_bottom + 0.5, "{at}");
            }
            assert!(bottom <= 420.0 || top == view_top, "{at}");
            table.let_go();
        }
    }
}
