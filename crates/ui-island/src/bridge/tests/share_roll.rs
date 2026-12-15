use super::*;

fn flip_island() -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    island
}

fn flip_snapshot() -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = [("opus", 10.0, 300_u64), ("sonnet", 5.0, 100)]
        .into_iter()
        .map(|(label, usd, tokens)| Share {
            label: label.to_string(),
            usd,
            tokens,
        })
        .collect();
    snapshot
}

fn flipped_shares_view(rings: ShareRings) -> ExpandedView {
    expanded_view(
        &flip_snapshot(),
        utc("2026-11-25T06:20:00Z"),
        rings,
        SharePeriod::Week,
        false,
    )
}

fn slice_commands(slices: &ModelRc<crate::ShareSlice>) -> Vec<String> {
    (0..slices.row_count())
        .map(|index| {
            slices
                .row_data(index)
                .map(|slice| slice.commands.to_string())
                .unwrap_or_default()
        })
        .collect()
}

#[test]
fn flipping_the_rings_rolls_from_the_texts_that_were_on_screen() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Money));
    assert_eq!(island.get_share_roll(), 0.0, "the flip must start the roll");
    assert!(odometers.flip_running(), "the flip must run the animation");
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(first.previous_amount.to_string(), "300");
    assert_eq!(first.amount.to_string(), "$10");
    assert_eq!(first.previous_percent.to_string(), "75%");
    assert_eq!(first.percent.to_string(), "67%");
    let second = legend.row_data(1).expect("the sonnet row");
    assert_eq!(second.previous_amount.to_string(), "100");
    assert_eq!(second.amount.to_string(), "$5.0");
    assert_eq!(island.get_model_previous_total().to_string(), "400");
    assert_eq!(island.get_model_total().to_string(), "$15");
    assert_eq!(island.get_agent_previous_total().to_string(), "");
    odometers.stop_flip();
}

#[test]
fn a_data_tick_during_the_flip_updates_rows_but_not_the_slices_or_the_roll() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Money));
    let slices_before = slice_commands(&island.get_model_slices());
    let roll_before = island.get_share_roll();
    let mut newer = flipped_shares_view(ShareRings::Money);
    newer.model_legend[0].amount = "$12".to_string();
    newer.model_total = "$17".to_string();
    newer.model_slices.clear();
    odometers.show_expanded(&island, &newer);
    assert_eq!(
        island.get_share_roll(),
        roll_before,
        "a tick during the animation must not touch the roll"
    );
    assert_eq!(
        slice_commands(&island.get_model_slices()),
        slices_before,
        "a tick during the animation must not touch the slices"
    );
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(
        first.previous_amount.to_string(),
        "300",
        "the previous texts must stay the ones captured at the flip start"
    );
    assert_eq!(first.amount.to_string(), "$12");
    assert_eq!(island.get_model_previous_total().to_string(), "400");
    assert_eq!(island.get_model_total().to_string(), "$17");
    odometers.stop_flip();
}

#[test]
fn a_second_flip_rolls_from_the_texts_shown_by_the_first() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Money));
    odometers.flip_expanded(&island, &flipped_shares_view(ShareRings::Tokens));
    assert_eq!(island.get_share_roll(), 0.0);
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(
        first.previous_amount.to_string(),
        "$10",
        "the second flip must roll from the money texts shown by the first"
    );
    assert_eq!(first.amount.to_string(), "300");
    assert_eq!(island.get_model_previous_total().to_string(), "$15");
    assert_eq!(island.get_model_total().to_string(), "400");
    odometers.stop_flip();
}

#[test]
fn a_shown_view_without_a_flip_keeps_the_roll_finished() {
    let island = flip_island();
    let odometers = IslandOdometers::default();
    odometers.show_expanded(&island, &flipped_shares_view(ShareRings::Money));
    assert_eq!(island.get_share_roll(), 1.0);
    assert!(
        !odometers.flip_running(),
        "an ordinary data tick must not start the animation"
    );
    let legend = island.get_model_legend();
    let first = legend.row_data(0).expect("the opus row");
    assert_eq!(first.previous_amount.to_string(), first.amount.to_string());
    assert_eq!(
        first.previous_percent.to_string(),
        first.percent.to_string()
    );
    assert_eq!(
        island.get_model_previous_total().to_string(),
        island.get_model_total().to_string()
    );
}

#[test]
fn long_previous_texts_move_no_measured_width_at_the_rest_roll() {
    let island = shares_window(&[("opus", 900.0), ("sonnet", 55.2)], &[("Claude", 955.2)]);
    let before = (
        island.get_model_names_width(),
        island.get_model_amounts_preferred(),
        island.get_model_total_width(),
        island.get_expanded_height(),
    );
    let legend = island.get_model_legend();
    let rows: Vec<LegendEntry> = (0..legend.row_count())
        .map(|index| {
            let mut entry = legend.row_data(index).expect("a legend row");
            entry.previous_amount = "$123,456.78".into();
            entry.previous_percent = "100%".into();
            entry
        })
        .collect();
    island.set_model_legend(ModelRc::from(Rc::new(VecModel::from(rows))));
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    let after = (
        island.get_model_names_width(),
        island.get_model_amounts_preferred(),
        island.get_model_total_width(),
        island.get_expanded_height(),
    );
    assert_eq!(
        after, before,
        "a longer previous text changed a measured width: {before:?} became {after:?}"
    );
}
