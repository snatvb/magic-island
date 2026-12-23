use super::*;

pub(super) const NOW: &str = "2026-11-25T06:20:00Z";

fn both_shares(entries: &[(&str, f64, u64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(label, usd, tokens)| claude_share(label, *usd, *tokens))
        .collect()
}

fn both_agents(entries: &[(&str, f64, u64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(name, usd, tokens)| agent_share(agent_named(name), *usd, *tokens))
        .collect()
}

fn week_flip_snapshot(models: &[(&str, f64, u64)], agents: &[(&str, f64, u64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = both_shares(models);
    snapshot.week_agents = both_agents(agents);
    snapshot
}

pub(super) fn hovered(rings: ShareRings) -> DisplaySwitches {
    let switches = switches(
        rings,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    switches.shares_flipped.set(true);
    switches
}

pub(super) fn labels(legend: &[LegendView]) -> Vec<&str> {
    legend.iter().map(|entry| entry.label.as_str()).collect()
}

fn amounts(legend: &[LegendView]) -> Vec<&str> {
    legend.iter().map(|entry| entry.amount.as_str()).collect()
}

fn percents(legend: &[LegendView]) -> Vec<&str> {
    legend.iter().map(|entry| entry.percent.as_str()).collect()
}

fn colours(legend: &[LegendView]) -> Vec<(u8, u8, u8)> {
    legend.iter().map(|entry| entry.colour).collect()
}

fn sweeps_match(actual: &[f64], expected: &[f64]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-9)
}

fn legend_colours(legend: &[LegendView]) -> Vec<(u8, u8, u8)> {
    legend.iter().map(|entry| entry.colour).collect()
}

#[test]
fn flipping_the_measure_swaps_money_and_tokens() {
    assert_eq!(flipped_rings(ShareRings::Money), ShareRings::Tokens);
    assert_eq!(flipped_rings(ShareRings::Tokens), ShareRings::Money);
    assert_eq!(flipped_rings(ShareRings::Off), ShareRings::Off);
}

#[test]
fn the_money_view_shows_money_amounts_and_the_palette_in_display_order() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(labels(&view.model_legend), ["A", "B", "C"]);
    assert_eq!(amounts(&view.model_legend), ["$10", "$5.0", "$1.0"]);
    assert_eq!(
        colours(&view.model_legend),
        [CLAUDE_SHADES[0], CLAUDE_SHADES[1], CLAUDE_SHADES[2]]
    );
}

#[test]
fn hovering_shows_the_setting_rows_with_shown_measure_amounts_and_total() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["A", "B", "C"]);
    assert_eq!(amounts(&view.model_legend), ["100", "300", "200"]);
    assert_eq!(
        colours(&view.model_legend),
        [CLAUDE_SHADES[0], CLAUDE_SHADES[1], CLAUDE_SHADES[2]]
    );
    assert_eq!(
        view.model_slices[0].colour, CLAUDE_SHADES[0],
        "the ring slice must match the legend colour"
    );
    assert_eq!(view.model_total, "600");
    assert!(sweeps_match(
        &view.model_sweeps,
        &[
            100.0 / 600.0 * 360.0,
            300.0 / 600.0 * 360.0,
            200.0 / 600.0 * 360.0
        ]
    ));
}

#[test]
fn leaving_the_row_returns_the_untouched_money_view() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let switches = switches(
        ShareRings::Money,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    let before = switches.expanded(&snapshot, utc(NOW));
    switches.shares_flipped.set(true);
    let flipped = switches.expanded(&snapshot, utc(NOW));
    assert_ne!(flipped, before, "the flip must actually change the view");
    switches.shares_flipped.set(false);
    assert_eq!(switches.expanded(&snapshot, utc(NOW)), before);
}

#[test]
fn the_unflipped_token_setting_shows_token_amounts_and_the_palette_in_display_order() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(labels(&view.model_legend), ["B", "C", "A"]);
    assert_eq!(
        colours(&view.model_legend),
        [CLAUDE_SHADES[0], CLAUDE_SHADES[1], CLAUDE_SHADES[2]]
    );
}

#[test]
fn hovering_the_token_setting_shows_money_on_the_token_ordered_rows() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = hovered(ShareRings::Tokens).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["B", "C", "A"]);
    assert_eq!(amounts(&view.model_legend), ["$5.0", "$1.0", "$10"]);
    assert_eq!(
        colours(&view.model_legend),
        [CLAUDE_SHADES[0], CLAUDE_SHADES[1], CLAUDE_SHADES[2]]
    );
}

#[test]
fn hovering_the_token_setting_rolls_money_onto_the_token_rows() {
    let snapshot = week_flip_snapshot(
        &[
            ("opus", 1576.41, 87_000_000),
            ("qwen", 22.62, 36_000_000),
            ("haiku", 2.70, 2_600_000),
            ("sonnet", 7.26, 1_800_000),
        ],
        &[],
    );
    let view = hovered(ShareRings::Tokens).expanded(&snapshot, utc(NOW));
    assert_eq!(
        labels(&view.model_legend),
        ["opus", "qwen", "haiku", "sonnet"]
    );
    assert_eq!(
        amounts(&view.model_legend),
        ["$1.6k", "$23", "$2.7", "$7.3"]
    );
    assert_eq!(colours(&view.model_legend), CLAUDE_SHADES.to_vec());
    assert_eq!(view.model_total, "$1.6k");
    let plain = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(
        labels(&plain.model_legend),
        ["opus", "qwen", "haiku", "sonnet"]
    );
    assert_eq!(amounts(&plain.model_legend), ["87M", "36M", "2.6M", "1.8M"]);
    assert_eq!(colours(&plain.model_legend), CLAUDE_SHADES.to_vec());
}

#[test]
fn flipping_two_money_shares_shows_token_amounts_and_sweeps() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 10), ("B", 5.0, 20)], &[]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["A", "B"]);
    assert_eq!(amounts(&view.model_legend), ["10", "20"]);
    assert!(
        sweeps_match(&view.model_sweeps, &[120.0, 240.0]),
        "{:?}",
        view.model_sweeps
    );
    assert!(view.shares_visible);
}

#[test]
fn an_unnamed_share_with_a_shown_value_appends_a_grey_other_row() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 10), ("B", 5.0, 20), ("E", 0.0, 1000)], &[]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["A", "B", "Other"]);
    assert_eq!(view.model_legend[2].amount, "1.0k");
    assert_eq!(view.model_legend[2].colour, OTHER_COLOUR);
    assert_eq!(
        colours(&view.model_legend),
        [CLAUDE_SHADES[0], CLAUDE_SHADES[1], OTHER_COLOUR]
    );
    assert_eq!(view.share_legend_rows, 3);
}

#[test]
fn a_fourth_named_row_becomes_other_when_unnamed_shares_have_a_shown_value() {
    let snapshot = week_flip_snapshot(
        &[
            ("A", 4.0, 10),
            ("B", 3.0, 10),
            ("C", 2.0, 10),
            ("D", 1.0, 10),
            ("E", 0.0, 1000),
        ],
        &[],
    );
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["A", "B", "C", "Other"]);
    assert_eq!(view.model_legend[3].amount, "1.0k");
    assert_eq!(view.model_legend[3].colour, OTHER_COLOUR);
    assert_eq!(
        colours(&view.model_legend),
        [
            CLAUDE_SHADES[0],
            CLAUDE_SHADES[1],
            CLAUDE_SHADES[2],
            OTHER_COLOUR
        ]
    );
}

#[test]
fn the_other_row_sums_the_shown_value_of_every_share_the_setting_view_leaves_out() {
    let snapshot = week_flip_snapshot(
        &[
            ("A", 10.0, 10),
            ("B", 5.0, 20),
            ("C", 3.0, 30),
            ("D", 2.0, 40),
            ("E", 1.0, 50),
            ("F", 0.0, 60),
        ],
        &[],
    );
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["A", "B", "C", "Other"]);
    assert_eq!(view.model_legend[3].amount, "150");
}

#[test]
fn a_flip_to_a_measure_without_money_keeps_zero_rows_and_hides_nothing() {
    let snapshot = week_flip_snapshot(&[("A", 0.0, 10), ("B", 0.0, 20)], &[]);
    let view = hovered(ShareRings::Tokens).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["B", "A"]);
    assert_eq!(amounts(&view.model_legend), ["$0", "$0"]);
    assert_eq!(percents(&view.model_legend), ["0%", "0%"]);
    assert!(sweeps_match(&view.model_sweeps, &[0.0, 0.0]));
    assert!(view.model_slices.is_empty(), "zero sweeps draw no slices");
    assert_eq!(view.model_total, "$0");
    assert!(view.shares_visible, "the rows under the cursor must stay");
}

#[test]
fn a_row_without_the_shown_measure_reads_zero_percent_and_zero_amount() {
    let snapshot = week_flip_snapshot(&[("A", 5.0, 10), ("B", 0.0, 20)], &[]);
    let view = hovered(ShareRings::Tokens).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["B", "A"]);
    assert_eq!(view.model_legend[0].amount, "$0");
    assert_eq!(view.model_legend[0].percent, "0%");
    assert_eq!(view.model_legend[1].amount, "$5.0");
    assert_eq!(view.model_legend[1].percent, "100%");
}

#[test]
fn the_unflipped_view_of_a_flip_input_stays_the_plain_measure_view() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 10), ("B", 5.0, 20), ("E", 0.0, 1000)], &[]);
    let now = utc(NOW);
    let plain = expanded_view(&snapshot, now, ShareRings::Money, SharePeriod::Week, false);
    let not_flipped = expanded_view_flipped(
        &snapshot,
        now,
        ShareRings::Money,
        ShareRings::Money,
        SharePeriod::Week,
        RowOptions::default(),
    );
    assert_eq!(plain, not_flipped);
    assert_eq!(labels(&plain.model_legend), ["A", "B"]);
    assert_eq!(amounts(&plain.model_legend), ["$10", "$5.0"]);
    assert_eq!(plain.model_sweeps.len(), 2);
}

#[test]
fn a_flipped_agent_ring_keeps_the_provider_colours() {
    let snapshot = week_flip_snapshot(&[], &[("Claude", 5.0, 50), ("OpenCode", 3.0, 70)]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.agent_legend), ["Claude", "OpenCode"]);
    assert_eq!(amounts(&view.agent_legend), ["50", "70"]);
    assert_eq!(view.agent_legend[0].colour, (0xe0, 0x7a, 0x4f));
    assert_eq!(view.agent_legend[1].colour, (0x0a, 0x84, 0xff));
}

#[test]
fn off_shares_stay_off_under_the_hover() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100)], &[("Claude", 5.0, 50)]);
    let view = hovered(ShareRings::Off).expanded(&snapshot, utc(NOW));
    assert!(!view.shares_visible);
    assert_eq!(view.share_legend_rows, 0);
}

#[test]
fn every_redraw_during_the_hover_shows_the_flipped_measure() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let switches = hovered(ShareRings::Money);
    let first = switches.expanded(&snapshot, utc(NOW));
    let second = switches.expanded(&snapshot, utc("2026-11-25T06:20:01Z"));
    assert_eq!(
        first, second,
        "a tick during hover must not change the view"
    );
    assert_eq!(labels(&first.model_legend), ["A", "B", "C"]);
    assert_eq!(labels(&second.model_legend), ["A", "B", "C"]);
}

#[test]
fn legend_rows_count_the_larger_ring_over_both_measures() {
    let snapshot = week_flip_snapshot(&[("A", 1.0, 10), ("B", 0.0, 50)], &[]);
    let switches = switches(
        ShareRings::Money,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    assert_eq!(switches.expanded(&snapshot, utc(NOW)).share_legend_rows, 2);
    switches.shares_flipped.set(true);
    assert_eq!(switches.expanded(&snapshot, utc(NOW)).share_legend_rows, 2);
}

#[test]
fn legend_rows_cap_at_four_names() {
    let none = week_flip_snapshot(&[], &[]);
    assert_eq!(
        rings(&none, ShareRings::Money, SharePeriod::Week).share_legend_rows,
        0
    );
    let four = week_flip_snapshot(
        &[("a", 4.0, 0), ("b", 3.0, 0), ("c", 2.0, 0), ("d", 1.0, 0)],
        &[],
    );
    assert_eq!(
        rings(&four, ShareRings::Money, SharePeriod::Week).share_legend_rows,
        4
    );
    let five = week_flip_snapshot(
        &[
            ("a", 5.0, 0),
            ("b", 4.0, 0),
            ("c", 3.0, 0),
            ("d", 2.0, 0),
            ("e", 1.0, 0),
        ],
        &[],
    );
    assert_eq!(
        rings(&five, ShareRings::Money, SharePeriod::Week).share_legend_rows,
        4
    );
}

#[test]
fn legend_rows_follow_the_ring_with_more_names() {
    let snapshot = week_flip_snapshot(
        &[("opus", 9.0, 0)],
        &[("Claude", 4.0, 0), ("OpenCode", 3.0, 0), ("Codex", 2.0, 0)],
    );
    assert_eq!(
        rings(&snapshot, ShareRings::Money, SharePeriod::Week).share_legend_rows,
        3
    );
}

#[test]
fn legend_rows_reserve_a_row_for_the_other_a_flip_would_add() {
    let snapshot = week_flip_snapshot(
        &[
            ("A", 1.0, 10),
            ("B", 1.0, 10),
            ("C", 1.0, 10),
            ("E", 0.0, 1000),
        ],
        &[],
    );
    assert_eq!(
        rings(&snapshot, ShareRings::Money, SharePeriod::Week).share_legend_rows,
        4
    );
}

#[test]
fn legend_rows_count_one_for_the_only_share_of_a_setting_measure() {
    let snapshot = week_flip_snapshot(&[("A", 0.0, 10)], &[]);
    assert_eq!(
        rings(&snapshot, ShareRings::Tokens, SharePeriod::Week).share_legend_rows,
        1
    );
}

#[test]
fn legend_rows_are_zero_for_an_unknown_month() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.month_models = both_shares(&[("opus", 5.0, 10)]);
    snapshot.month_agents = both_agents(&[("Claude", 5.0, 10)]);
    assert_eq!(
        rings(&snapshot, ShareRings::Money, SharePeriod::Month).share_legend_rows,
        0
    );
}

#[test]
fn the_ring_slices_are_exactly_the_sweeps_painted_with_the_legend_colours() {
    let snapshot = week_flip_snapshot(
        &[
            ("A", 40.0, 10),
            ("B", 30.0, 20),
            ("C", 20.0, 30),
            ("D", 10.0, 40),
        ],
        &[],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 4);
    assert_eq!(
        view.model_slices,
        slices_from_sweeps(&view.model_sweeps, &legend_colours(&view.model_legend))
    );
}

#[test]
fn a_full_sweep_becomes_the_full_ring_and_a_thin_slice_is_skipped() {
    let full = slices_from_sweeps(&[360.0], &[CLAUDE_SHADES[0]]);
    assert_eq!(full.len(), 1);
    assert_eq!(
        full[0].commands,
        "M 20 0 A 20 20 0 1 1 20 40 A 20 20 0 1 1 20 0 M 20 7 A 13 13 0 1 0 20 33 A 13 13 0 1 0 20 7 Z"
    );
    assert_eq!(full[0].colour, CLAUDE_SHADES[0]);
    let thin = slices_from_sweeps(&[0.001, 359.999], &[CLAUDE_SHADES[0], CLAUDE_SHADES[1]]);
    assert_eq!(
        thin.len(),
        1,
        "the thin slice must be skipped, leaving one full ring"
    );
    assert_eq!(
        thin[0].commands,
        "M 20 0 A 20 20 0 1 1 20 40 A 20 20 0 1 1 20 0 M 20 7 A 13 13 0 1 0 20 33 A 13 13 0 1 0 20 7 Z"
    );
}

#[test]
fn a_sweep_without_a_colour_of_its_own_is_drawn_grey() {
    let slices = slices_from_sweeps(&[180.0, 180.0], &[CLAUDE_SHADES[0]]);
    assert_eq!(slices.len(), 2);
    assert_eq!(slices[1].colour, OTHER_COLOUR);
}

#[test]
fn the_hover_flag_starts_off_and_only_moves_on_a_change() {
    let settings = Settings {
        share_rings: ShareRings::Money,
        ..Settings::default()
    };
    let switches = DisplaySwitches::new(SpeedWindowSwitches::from_settings(&settings));
    assert!(!switches.shares_flipped.get());
    assert!(!switches.note_shares_hover(false));
    assert!(switches.note_shares_hover(true));
    assert!(switches.shares_flipped.get());
    assert!(!switches.note_shares_hover(true));
    assert!(switches.note_shares_hover(false));
    assert!(!switches.shares_flipped.get());
}
