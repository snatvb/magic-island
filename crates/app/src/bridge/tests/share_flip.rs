use super::*;

const NOW: &str = "2026-11-25T06:20:00Z";

fn both_shares(entries: &[(&str, f64, u64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(label, usd, tokens)| Share {
            label: (*label).to_string(),
            usd: *usd,
            tokens: *tokens,
        })
        .collect()
}

fn week_flip_snapshot(models: &[(&str, f64, u64)], agents: &[(&str, f64, u64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = both_shares(models);
    snapshot.week_agents = both_shares(agents);
    snapshot
}

fn hovered(rings: ShareRings) -> DisplaySwitches {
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

fn labels(legend: &[LegendView]) -> Vec<&str> {
    legend.iter().map(|entry| entry.label.as_str()).collect()
}

fn amounts(legend: &[LegendView]) -> Vec<&str> {
    legend.iter().map(|entry| entry.amount.as_str()).collect()
}

fn colours(legend: &[LegendView]) -> Vec<(u8, u8, u8)> {
    legend.iter().map(|entry| entry.colour).collect()
}

#[test]
fn flipping_the_measure_swaps_money_and_tokens() {
    assert_eq!(flipped_rings(ShareRings::Money), ShareRings::Tokens);
    assert_eq!(flipped_rings(ShareRings::Tokens), ShareRings::Money);
    assert_eq!(flipped_rings(ShareRings::Off), ShareRings::Off);
}

#[test]
fn the_money_view_shows_money_amounts_and_the_palette_by_money_rank() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(labels(&view.model_legend), ["A", "B", "C"]);
    assert_eq!(amounts(&view.model_legend), ["$10", "$5.00", "$1.00"]);
    assert_eq!(
        colours(&view.model_legend),
        [MODEL_COLOURS[0], MODEL_COLOURS[1], MODEL_COLOURS[2]]
    );
}

#[test]
fn hovering_shows_tokens_and_every_share_keeps_its_colour() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["B", "C", "A"]);
    assert_eq!(amounts(&view.model_legend), ["300", "200", "100"]);
    assert_eq!(
        colours(&view.model_legend),
        [MODEL_COLOURS[1], MODEL_COLOURS[2], MODEL_COLOURS[0]]
    );
    assert_eq!(
        view.model_slices[0].colour, MODEL_COLOURS[1],
        "the ring slice must match the legend colour"
    );
    assert_eq!(view.model_total, "600");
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
fn the_token_view_keeps_todays_palette_by_token_rank() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(labels(&view.model_legend), ["B", "C", "A"]);
    assert_eq!(
        colours(&view.model_legend),
        [MODEL_COLOURS[0], MODEL_COLOURS[1], MODEL_COLOURS[2]]
    );
}

#[test]
fn hovering_the_token_view_shows_money_ranks_and_colours() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 100), ("B", 5.0, 300), ("C", 1.0, 200)], &[]);
    let view = hovered(ShareRings::Tokens).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["A", "B", "C"]);
    assert_eq!(amounts(&view.model_legend), ["$10", "$5.00", "$1.00"]);
    assert_eq!(
        colours(&view.model_legend),
        [MODEL_COLOURS[2], MODEL_COLOURS[0], MODEL_COLOURS[1]]
    );
}

#[test]
fn a_flipped_ring_beyond_four_shares_takes_the_lowest_unused_colour() {
    let snapshot = week_flip_snapshot(
        &[
            ("A", 10.0, 10),
            ("B", 5.0, 20),
            ("C", 3.0, 30),
            ("D", 2.0, 40),
            ("E", 0.0, 1000),
        ],
        &[],
    );
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["E", "D", "C", "Other"]);
    assert_eq!(view.model_legend[3].amount, "30");
    assert_eq!(
        colours(&view.model_legend),
        [
            MODEL_COLOURS[0],
            MODEL_COLOURS[3],
            MODEL_COLOURS[2],
            OTHER_COLOUR
        ]
    );
    let named: Vec<(u8, u8, u8)> = colours(&view.model_legend).into_iter().take(3).collect();
    let distinct: BTreeSet<(u8, u8, u8)> = named.iter().copied().collect();
    assert_eq!(distinct.len(), 3, "no colour may repeat: {named:?}");
}

#[test]
fn an_unpriced_model_shown_first_never_takes_the_colour_of_a_ranked_one() {
    let snapshot = week_flip_snapshot(&[("A", 10.0, 500), ("B", 5.0, 400), ("E", 0.0, 1000)], &[]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["E", "A", "B"]);
    assert_eq!(
        colours(&view.model_legend),
        [MODEL_COLOURS[2], MODEL_COLOURS[0], MODEL_COLOURS[1]]
    );
}

#[test]
fn a_flipped_agent_ring_keeps_the_provider_colours() {
    let snapshot = week_flip_snapshot(&[], &[("Claude", 5.0, 50), ("OpenCode", 3.0, 70)]);
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.agent_legend), ["OpenCode", "Claude"]);
    assert_eq!(view.agent_legend[0].colour, (0x0a, 0x84, 0xff));
    assert_eq!(view.agent_legend[1].colour, (0xe0, 0x7a, 0x4f));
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
    assert_eq!(labels(&first.model_legend), ["B", "C", "A"]);
    assert_eq!(labels(&second.model_legend), ["B", "C", "A"]);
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
fn legend_rows_are_zero_for_an_unknown_month() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.month_models = both_shares(&[("opus", 5.0, 10)]);
    snapshot.month_agents = both_shares(&[("Claude", 5.0, 10)]);
    assert_eq!(
        rings(&snapshot, ShareRings::Money, SharePeriod::Month).share_legend_rows,
        0
    );
}

#[test]
fn the_hover_flag_starts_off_and_only_moves_on_a_change() {
    let settings = Settings {
        share_rings: ShareRings::Money,
        ..Settings::default()
    };
    let switches = DisplaySwitches::from_settings(&settings, SpeedWindowSwitches::default());
    assert!(!switches.shares_flipped.get());
    assert!(!switches.note_shares_hover(false));
    assert!(switches.note_shares_hover(true));
    assert!(switches.shares_flipped.get());
    assert!(!switches.note_shares_hover(true));
    assert!(switches.note_shares_hover(false));
    assert!(!switches.shares_flipped.get());
}
