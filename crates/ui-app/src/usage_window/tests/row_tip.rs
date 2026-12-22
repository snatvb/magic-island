use super::*;
use crate::RowTipTiming;
use crate::usage_window::breakdown::{BreakdownQuery, source_rows};
use crate::usage_window::palette::Palette;
use crate::usage_window::type_tip::RowTip;
use std::time::Duration;

const ZERO_ROW: usize = 1;
const MODEL_ROWS: usize = 12;
const VISIBLE_ROWS: usize = 8;
const TALL: u32 = 1600;
const CARD_GAP: f32 = 8.0;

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

fn unfiltered_tip(
    report: &UsageReport,
    index: usize,
    by_model: bool,
    tokens: bool,
    colours: &Palette,
) -> Option<RowTip> {
    let query = BreakdownQuery {
        search: "",
        harness: None,
    };
    let row = source_rows(report, by_model, &query).nth(index)?;
    row_tip(&row, tokens, colours)
}

#[test]
fn the_cost_tip_lists_the_priced_types_of_the_row_and_hides_zeros() {
    let window = fresh_window();
    let colours = palette(&window);
    let tip =
        unfiltered_tip(&tip_report(), 0, true, false, &colours).expect("a tip for a priced row");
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
    let tip = unfiltered_tip(&tip_report(), 0, true, true, &palette(&window)).expect("a tip");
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
    let tip = unfiltered_tip(&tip_report(), 0, false, false, &palette(&window)).expect("a tip");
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
            unfiltered_tip(&report, ZERO_ROW, true, tokens, &colours),
            None
        );
        assert_eq!(
            unfiltered_tip(&report, MODEL_ROWS, true, tokens, &colours),
            None
        );
    }
}

struct Timing {
    delay: u64,
    fade_in: u64,
    fade_out: u64,
    rise: f32,
}

fn timing(window: &AppWindow) -> Timing {
    let global = window.global::<RowTipTiming>();
    let millis = |value: i64| u64::try_from(value).expect("a positive duration");
    Timing {
        delay: millis(global.get_delay()),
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
    fn tall(report: &UsageReport, tab: i32) -> Table {
        let (window, panel) = attached(report, tab);
        let timing = timing(&window);
        let table = Table {
            window,
            panel,
            timing,
            height: TALL,
        };
        table.wait(0);
        table
    }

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

    fn at(height: u32, scroll: f32) -> Table {
        let (window, panel) = attached(&tip_report(), 0);
        let timing = timing(&window);
        let table = Table {
            window,
            panel,
            timing,
            height,
        };
        state(&table.window).set_scroll_y(scroll);
        table.wait(0);
        table
    }

    fn short(height: u32, limits: &[LimitGroup]) -> Table {
        Table::scrolled(height, limits, 0.0)
    }

    fn scrolled(height: u32, limits: &[LimitGroup], rows_above_view: f32) -> Table {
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
                delta_y: table.window.get_view_top()
                    - table.window.get_rows_top()
                    - rows_above_view,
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
        self.row_top(index) - CARD_GAP - self.window.get_view_top()
    }

    fn room_below(&self, index: usize) -> f32 {
        self.window.get_view_bottom() - self.row_bottom(index) - CARD_GAP
    }

    fn let_go(&self) {
        pointer_to(&self.window, (5.0, 5.0));
        self.wait(0);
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

    fn hover_at(&self, index: usize, x: f32) {
        pointer_to(&self.window, (x, self.row_point(index).1));
        self.wait(0);
    }

    fn highlight(&self, index: usize) -> f32 {
        self.highlight_at(index, self.window.get_content_x() + 40.0)
    }

    fn highlight_at(&self, index: usize, x: f32) -> f32 {
        let theme = self.window.global::<Theme>();
        let full = f32::from(theme.get_fill().red()) * theme.get_hover_alpha();
        let ground = f32::from(theme.get_ground().red());
        let x = x as usize;
        let y = (self.row_top(index) - 2.0) as usize;
        let pixels = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
            SCREEN_WIDTH,
            self.height,
        );
        (f32::from(pixels[y * SCREEN_WIDTH as usize + x].r) - ground) / (full - ground)
    }

    fn card_left(&self) -> f32 {
        self.window.get_row_tip_x()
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
fn leaving_the_rows_fades_the_card_out_at_once() {
    let table = Table::open(0);
    table.show(0);
    table.leave_rows();
    assert!(!table.shown(), "the card waits before fading");
    table.wait(table.timing.fade_out / 2);
    let fading = table.opacity();
    assert!(fading > 0.0 && fading < 1.0, "no fade out: {fading}");
    table.wait(table.timing.fade_out);
    table.assert_hidden("after the fade");
}

#[test]
fn coming_back_while_the_card_fades_restores_it_without_a_new_delay() {
    let table = Table::open(0);
    table.show(0);
    table.leave_rows();
    table.wait(table.timing.fade_out / 2);
    table.hover(0);
    assert!(table.shown(), "the card waits for a new delay");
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
fn the_card_sits_under_its_row_starting_just_left_of_the_pointer() {
    let table = Table::open(0);
    let pointer_x = table.window.get_content_x() + 200.0;
    table.hover_at(0, pointer_x);
    table.wait(table.timing.delay);
    table.wait(table.timing.fade_in);
    assert_eq!(table.card_left(), pointer_x - 16.0);
    assert_eq!(table.window.get_row_tip_y(), table.row_bottom(0) + CARD_GAP);
}

#[test]
fn the_card_stays_within_the_table_at_both_edges() {
    let table = Table::open(0);
    table.hover_at(0, table.window.get_content_x() + 5.0);
    table.wait(table.timing.delay);
    assert_eq!(table.card_left(), table.window.get_content_x());
    table.hover_at(2, table.window.get_content_right() - 5.0);
    let right = table.card_left() + table.window.get_row_tip_width();
    assert_eq!(right, table.window.get_content_right());
}

#[test]
fn the_card_holds_still_while_the_pointer_moves_inside_its_row() {
    let table = Table::open(0);
    let first_x = table.window.get_content_x() + 120.0;
    table.hover_at(0, first_x);
    table.wait(table.timing.delay);
    table.wait(table.timing.fade_in);
    let left = table.card_left();
    table.hover_at(0, first_x + 150.0);
    table.wait(table.timing.fade_in);
    assert_eq!(table.card_left(), left, "the card followed the pointer");
    let switch_x = first_x + 60.0;
    table.hover_at(2, switch_x);
    assert_eq!(
        table.card_left(),
        switch_x - 16.0,
        "a row switch kept the old x"
    );
}

#[test]
fn the_highlight_starts_on_entering_a_row_before_any_card() {
    for index in [0, ZERO_ROW] {
        let table = Table::open(0);
        assert_eq!(table.highlight(index), 0.0);
        table.hover(index);
        table.wait(table.timing.fade_in / 4);
        assert!(
            table.highlight(index) > 0.25,
            "row {index} is not lit right away: {}",
            table.highlight(index)
        );
        table.wait(table.timing.fade_in - table.timing.fade_in / 4);
        assert!(
            (table.highlight(index) - 1.0).abs() < 0.08,
            "row {index} is not fully lit after the fade-in: {}",
            table.highlight(index)
        );
        assert!(!table.shown(), "a card came with the highlight");
    }
}

fn card_fade_in(table: &Table, index: usize, steps: u64) -> Vec<f32> {
    table.hover(index);
    table.wait(table.timing.delay);
    (0..=steps)
        .map(|step| {
            if step > 0 {
                table.wait(table.timing.fade_in / steps);
            }
            table.opacity()
        })
        .collect()
}

#[test]
fn the_highlight_reaches_past_the_row_text_on_both_sides() {
    let table = Table::open(0);
    table.hover(0);
    table.wait(table.timing.fade_in);
    let left = table.window.get_content_x();
    let right = table.window.get_content_right();
    for (side, x, expected) in [
        ("just past the dot", left - 6.0, 1.0),
        ("the left page margin", left - 10.0, 0.0),
        ("just past the tokens", right + 5.0, 1.0),
        ("the right page margin", right + 9.0, 0.0),
    ] {
        let lit = table.highlight_at(0, x);
        assert!((lit - expected).abs() < 0.08, "{side}: {lit}");
    }
}

#[test]
fn the_highlight_fades_in_like_the_card() {
    let steps = 6;
    let table = Table::open(0);
    let card = card_fade_in(&table, 0, steps);
    let lit = Table::open(0);
    lit.hover(2);
    let highlight: Vec<f32> = (0..=steps)
        .map(|step| {
            if step > 0 {
                lit.wait(lit.timing.fade_in / steps);
            }
            lit.highlight(2)
        })
        .collect();
    for (step, (card, highlight)) in card.iter().zip(&highlight).enumerate() {
        assert!(
            (card - highlight).abs() < 0.08,
            "step {step}: card {card:?}, highlight {highlight:?}"
        );
    }
}

#[test]
fn the_card_and_the_highlight_fade_out_together() {
    let steps = 5;
    let table = Table::open(0);
    table.show(0);
    table.leave_rows();
    for step in 0..=steps {
        let card = table.opacity();
        let highlight = table.highlight(0);
        assert!(
            (card - highlight).abs() < 0.08,
            "step {step}: card {card}, highlight {highlight}"
        );
        table.wait(table.timing.fade_out / steps);
    }
    table.assert_hidden("after the fade");
}

#[test]
fn crossing_from_row_to_row_never_passes_through_no_row() {
    let table = Table::open(0);
    table.show(2);
    let x = table.row_point(2).0;
    let from = table.row_point(2).1 as i32;
    let to = table.row_point(3).1 as i32;
    for y in from..=to {
        pointer_to(&table.window, (x, y as f32));
        table.wait(0);
        assert!(table.shown(), "the card fades at y {y}");
        assert!(
            [2, 3].contains(&table.row()),
            "no row under the pointer at y {y}: {}",
            table.row()
        );
    }
    assert_eq!(table.row(), 3);
}

#[test]
fn the_card_flips_above_the_last_row_near_the_bottom_of_the_view() {
    let table = Table::open(0);
    let last = VISIBLE_ROWS - 1;
    assert!(table.row_bottom(last) <= table.window.get_view_bottom());
    table.show(last);
    let top = table.window.get_row_tip_y();
    let bottom = top + table.window.get_row_tip_height();
    assert_eq!(bottom, table.row_top(last) - CARD_GAP);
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
    groups.push(LimitGroup::new(Provider::Codex, groups[0].bars.clone()));
    groups
}

#[test]
fn every_card_stays_inside_a_short_view() {
    for height in [cramped_height(), 520, 660] {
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

fn cramped_height() -> u32 {
    let probe = Table::short(660, &two_limit_groups());
    probe.show(probe.fully_visible_rows()[0]);
    let card_height = probe.window.get_row_tip_height();
    let view = probe.window.get_view_bottom() - probe.window.get_view_top();
    let room_for_one_side = card_height + probe.window.get_row_height() + 2.0 * CARD_GAP;
    (660.0 - view + room_for_one_side + 2.0 * probe.window.get_row_pitch()).round() as u32
}

fn cramped_placements(roomier_above: bool) -> Vec<Placement> {
    let table = Table::short(cramped_height(), &two_limit_groups());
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

#[test]
fn a_card_that_exactly_fills_the_room_below_goes_below() {
    let row = 5;
    let probe = Table::at(TALL, 0.0);
    probe.show(row);
    let card_height = probe.window.get_row_tip_height();
    let height = TALL as f32 + card_height - probe.room_below(row);
    assert_eq!(
        height.fract(),
        0.0,
        "no whole window height fits the card exactly"
    );
    let table = Table::at(height as u32, 0.0);
    assert_eq!(table.room_below(row), card_height);
    assert!(table.room_above(row) >= card_height);
    table.show(row);
    assert_eq!(
        table.window.get_row_tip_y(),
        table.row_bottom(row) + CARD_GAP
    );
}

#[test]
fn a_card_that_exactly_fills_the_room_above_goes_above() {
    let row = 5;
    let probe = Table::at(TALL, 0.0);
    probe.show(row);
    let card_height = probe.window.get_row_tip_height();
    let scroll = probe.room_above(row) - card_height;
    let below_view = TALL as f32 - probe.window.get_view_bottom();
    let height = (probe.row_bottom(row) - scroll + 20.0 + below_view).ceil() as u32;
    let table = Table::at(height, scroll);
    assert_eq!(table.room_above(row), card_height);
    assert!(table.room_below(row) < card_height);
    assert!(table.row_bottom(row) <= table.window.get_view_bottom());
    table.show(row);
    let (_, bottom) = table.card_span();
    assert_eq!(bottom, table.row_top(row) - CARD_GAP);
}

#[test]
fn the_card_appears_after_300_ms() {
    let table = Table::open(0);
    table.hover(0);
    table.wait(299);
    table.assert_hidden("at 299 ms");
    table.wait(1);
    assert!(table.shown(), "no card at 300 ms");
}

fn samples(table: &Table, count: usize) -> Vec<(f32, f32)> {
    (0..count)
        .map(|step| {
            if step > 0 {
                table.wait(10);
            }
            (table.opacity(), table.window.get_row_tip_y())
        })
        .collect()
}

#[test]
fn the_card_fades_in_over_120_ms_easing_out_and_rises_4_px() {
    let table = Table::open(0);
    table.hover(2);
    table.wait(300);
    let samples = samples(&table, 13);
    assert!(samples[0].0 < 0.01, "{samples:?}");
    assert!(samples[11].0 < 1.0, "done before 120 ms: {samples:?}");
    assert_eq!(samples[12].0, 1.0, "not done at 120 ms: {samples:?}");
    assert!(samples[3].0 > 0.3, "no ease-out: {samples:?}");
    assert!(
        (samples[0].1 - samples[12].1 - 4.0).abs() < 0.01,
        "{samples:?}"
    );
}

#[test]
fn the_card_fades_out_over_100_ms_easing_in_without_moving() {
    let table = Table::open(0);
    table.show(2);
    let rest_y = table.window.get_row_tip_y();
    table.leave_rows();
    let samples = samples(&table, 11);
    assert!(samples[0].0 > 0.99, "{samples:?}");
    assert!(samples[9].0 > 0.0, "gone before 100 ms: {samples:?}");
    assert_eq!(samples[10].0, 0.0, "not gone at 100 ms: {samples:?}");
    assert!(samples[3].0 > 0.7, "no ease-in: {samples:?}");
    assert!(
        samples.iter().all(|(_, y)| *y == rest_y),
        "moved: {samples:?}"
    );
}

fn input_split(input_usd: f64) -> TypeSplit {
    TypeSplit {
        cost: CostByType {
            input: input_usd,
            ..CostByType::default()
        },
        tokens: TokenTotals {
            input: 1_000,
            ..TokenTotals::default()
        },
    }
}

fn mixed_model(label: &str, provider: Provider, input_usd: f64) -> ModelShare {
    ModelShare {
        label: label.to_string(),
        provider,
        usd: input_usd,
        processed_tokens: 1_000,
        share_percent: 25.0,
        split: input_split(input_usd),
    }
}

fn harness_report() -> UsageReport {
    UsageReport {
        models: vec![
            mixed_model("alpha", Provider::Claude, 1.0),
            mixed_model("bravo", Provider::OpenCode, 2.0),
            mixed_model("charlie", Provider::Claude, 3.0),
            mixed_model("delta", Provider::OpenCode, 4.0),
        ],
        ..tip_report()
    }
}

fn shown_tip(table: &Table, index: usize) -> (String, String) {
    table.show(index);
    (
        state(&table.window).get_row_tip_label().to_string(),
        state(&table.window).get_row_tip_amount().to_string(),
    )
}

#[test]
fn a_filtered_row_shows_the_split_of_the_model_it_lists() {
    let harness = Table::tall(&harness_report(), 0);
    state(&harness.window).invoke_breakdown_harness_chosen(2);
    harness.wait(0);
    assert_eq!(
        shown_tip(&harness, 1),
        ("delta".to_string(), "$4.00".to_string())
    );
    let searched = Table::tall(&harness_report(), 0);
    state(&searched.window).set_breakdown_search("r".into());
    state(&searched.window).invoke_breakdown_search_changed();
    searched.wait(0);
    assert_eq!(
        shown_tip(&searched, 1),
        ("charlie".to_string(), "$3.00".to_string())
    );
}

fn harness_day_report() -> UsageReport {
    let mut report = tip_report();
    let opencode_split = TypeSplit {
        cost: CostByType {
            input: 0.21,
            agent_reported: 0.10,
            ..CostByType::default()
        },
        tokens: TokenTotals {
            input: 10_000,
            output: 2_345,
            ..TokenTotals::default()
        },
    };
    for point in &mut report.points {
        for usage in point.providers.iter_mut().flatten() {
            if usage.provider == Provider::OpenCode {
                usage.split = opencode_split;
            }
        }
    }
    report
}

#[test]
fn a_harness_day_row_shows_that_harnesses_own_split() {
    for tab in [0, 1] {
        let table = Table::tall(&harness_day_report(), tab);
        state(&table.window).invoke_breakdown_chosen(1);
        state(&table.window).invoke_breakdown_harness_chosen(2);
        table.wait(0);
        let row = state(&table.window)
            .get_breakdown()
            .row_data(0)
            .expect("the OpenCode day");
        let (label, amount) = shown_tip(&table, 0);
        assert_eq!(label, row.leading.to_string());
        assert_eq!(amount, row.amount.to_string(), "tab {tab}");
        let types: Vec<(String, String, String)> = state(&table.window)
            .get_row_tip_types()
            .iter()
            .map(|kind| {
                (
                    kind.label.to_string(),
                    kind.amount.to_string(),
                    kind.share.to_string(),
                )
            })
            .collect();
        let expected = if tab == 0 {
            vec![
                line("Input", "$0.21", "67.7 %"),
                line("Priced by agent", "$0.10", "32.3 %"),
            ]
        } else {
            vec![
                line("Input", "10k", "81.0 %"),
                line("Output", "2.3k", "19.0 %"),
            ]
        };
        assert_eq!(types, expected, "tab {tab}");
    }
}

#[test]
fn searching_hides_the_card_at_once() {
    hides_at_once(
        |table| {
            state(&table.window).set_breakdown_search("model".into());
            state(&table.window).invoke_breakdown_search_changed();
        },
        "a search",
    );
}

#[test]
fn choosing_a_harness_hides_the_card_at_once() {
    hides_at_once(
        |table| state(&table.window).invoke_breakdown_harness_chosen(1),
        "a harness choice",
    );
}
