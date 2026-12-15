use super::*;

#[test]
fn six_models_keep_three_entries_and_merge_the_rest_into_other() {
    let snapshot = ring_snapshot(
        &[
            ("a", 50.0),
            ("b", 20.0),
            ("c", 10.0),
            ("d", 5.0),
            ("e", 3.0),
            ("f", 2.0),
        ],
        &[("Claude", 90.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    let legend: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(legend, ["a", "b", "c", "Other"]);
    assert_eq!(view.model_legend[3].percent, "11%");
    assert_eq!(view.model_legend[0].percent, "56%");
    assert_eq!(view.model_legend[1].percent, "22%");
    assert_eq!(view.model_slices.len(), 4);
    assert_eq!(view.model_slices[3].colour, OTHER_COLOUR);
    assert_eq!(view.model_slices[0].colour, MODEL_COLOURS[0]);
}

#[test]
fn exactly_four_models_are_all_shown_with_the_palette_in_order() {
    let snapshot = ring_snapshot(
        &[("a", 40.0), ("b", 30.0), ("c", 20.0), ("d", 10.0)],
        &[("Claude", 60.0), ("OpenCode", 40.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 4);
    let colours: Vec<(u8, u8, u8)> = view.model_slices.iter().map(|slice| slice.colour).collect();
    assert_eq!(colours, MODEL_COLOURS.to_vec());
    let agents: Vec<&str> = view
        .agent_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(agents, ["Claude", "OpenCode"]);
    assert_eq!(view.agent_slices[0].colour, (0xe0, 0x7a, 0x4f));
    assert_eq!(view.agent_slices[1].colour, (0x0a, 0x84, 0xff));
}

#[test]
fn percents_round_and_a_share_below_one_percent_shows_below_one() {
    let snapshot = ring_snapshot(&[("third", 2.0), ("two_thirds", 1.0)], &[("Claude", 1.0)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[0].percent, "67%");
    assert_eq!(view.model_legend[1].percent, "33%");
    let tiny = ring_snapshot(
        &[("big", 99.95), ("small", 0.03), ("smaller", 0.02)],
        &[("Claude", 100.0)],
    );
    let view = rings(&tiny, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[0].percent, "100%");
    assert_eq!(view.model_legend[1].percent, "<1%");
    assert_eq!(view.model_legend[2].percent, "<1%");
}

#[test]
fn a_single_share_rings_as_one_full_ring_path() {
    let snapshot = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_slices.len(), 1);
    let commands = &view.model_slices[0].commands;
    assert!(commands.starts_with('M'), "{commands}");
    assert!(commands.ends_with('Z'), "{commands}");
    assert!(commands.contains("A 20 20 0 1 1 20 40"), "{commands}");
    assert!(commands.contains("A 13 13 0 1 0 20 33"), "{commands}");
    assert_eq!(view.model_legend[0].percent, "100%");
}

#[test]
fn slice_paths_open_at_twelve_oclock_and_close() {
    let snapshot = ring_snapshot(&[("big", 60.0), ("small", 40.0)], &[("Claude", 100.0)]);
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_slices.len(), 2);
    for slice in &view.model_slices {
        assert!(slice.commands.starts_with('M'), "{}", slice.commands);
        assert!(slice.commands.contains(" A "), "{}", slice.commands);
        assert!(slice.commands.ends_with('Z'), "{}", slice.commands);
    }
    assert!(
        view.model_slices[0].commands.starts_with("M 20 0 "),
        "{}",
        view.model_slices[0].commands
    );
    assert!(
        view.model_slices[0].commands.contains("A 20 20 0 1 1"),
        "216° arc"
    );
    assert!(
        view.model_slices[1].commands.contains("A 20 20 0 0 1"),
        "144° arc"
    );
}

#[test]
fn a_zero_week_hides_the_share_line() {
    let snapshot = ring_snapshot(&[], &[]);
    assert!(!rings(&snapshot, ShareRings::Money, SharePeriod::Week).shares_visible);
    assert!(!rings(&snapshot, ShareRings::Money, SharePeriod::Today).shares_visible);
}

#[test]
fn off_hides_the_line_and_today_uses_todays_lists() {
    let mut snapshot = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    snapshot.today_models = share_list(&[("sonnet", 1.0)]);
    snapshot.today_agents = share_list(&[("OpenCode", 1.0)]);
    assert!(!rings(&snapshot, ShareRings::Off, SharePeriod::Week).shares_visible);
    assert!(
        rings(&snapshot, ShareRings::Off, SharePeriod::Week)
            .model_slices
            .is_empty()
    );
    let week = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert!(week.shares_visible);
    assert_eq!(week.model_legend[0].label, "opus");
    let today = rings(&snapshot, ShareRings::Money, SharePeriod::Today);
    assert!(today.shares_visible);
    assert_eq!(today.model_legend[0].label, "sonnet");
    assert_eq!(today.agent_legend[0].label, "OpenCode");
}

#[test]
fn month_rings_read_the_month_lists_once_the_month_is_known() {
    let snapshot = month_snapshot(
        &[("haiku", 2.0), ("opus", 1.0)],
        &[("OpenCode", 2.0), ("Claude", 1.0)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
    assert!(view.shares_visible);
    assert_eq!(view.model_legend[0].label, "haiku");
    assert_eq!(view.model_legend[1].label, "opus");
    assert_eq!(view.agent_legend[0].label, "OpenCode");
}

#[test]
fn an_unknown_month_hides_the_rings_line_even_with_lists() {
    let mut snapshot = month_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    snapshot.month_usd = None;
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
    assert!(!view.shares_visible, "an unknown month shows rings");
    assert!(view.model_slices.is_empty());
    assert!(view.agent_slices.is_empty());
    assert!(view.model_legend.is_empty());
}

#[test]
fn token_mode_orders_by_tokens_not_money_and_labels_compact_amounts() {
    let mut snapshot = token_snapshot(
        &[
            ("sonnet", 9_400),
            ("opus", 950),
            ("haiku", 23_000_000),
            ("big", 1_200_000_000),
        ],
        &[("Claude", 1_200_030_350)],
    );
    snapshot.week_models[0].usd = 50.0;
    snapshot.week_models[1].usd = 40.0;
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    let legend: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(legend, ["big", "haiku", "sonnet", "opus"]);
    let amounts: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.amount.as_str())
        .collect();
    assert_eq!(amounts, ["1.2B", "23M", "9.4k", "950"]);
    assert_eq!(view.model_legend[1].percent, "2%");
    assert_eq!(view.model_legend[0].percent, "98%");
    assert!(view.model_slices.len() >= 3, "the token slices vanished");
}

#[test]
fn token_mode_breaks_ties_by_label_and_merges_the_merged_amount_into_other() {
    let snapshot = token_snapshot(
        &[
            ("alpha", 5_000),
            ("beta", 5_000),
            ("gamma", 4_000),
            ("delta", 3_000),
            ("eps", 2_000),
        ],
        &[("Claude", 19_000)],
    );
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    let legend: Vec<&str> = view
        .model_legend
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(legend, ["alpha", "beta", "gamma", "Other"]);
    assert_eq!(view.model_legend[3].amount, "5.0k");
    assert_eq!(view.model_legend[0].percent, "26%");
    assert_eq!(view.model_legend[3].percent, "26%");
    assert_eq!(view.model_slices.len(), 4);
}

#[test]
fn a_lone_small_token_share_prints_the_plain_number() {
    let snapshot = token_snapshot(&[("opus", 950)], &[("Claude", 950)]);
    let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(view.model_legend[0].amount, "950");
    assert_eq!(view.model_legend[0].percent, "100%");
}

#[test]
fn each_measure_hides_the_line_when_its_period_counted_nothing() {
    let money_only = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
    assert!(rings(&money_only, ShareRings::Money, SharePeriod::Week).shares_visible);
    assert!(
        !rings(&money_only, ShareRings::Tokens, SharePeriod::Week).shares_visible,
        "token rings drew a week that counted no tokens"
    );
    let tokens_only = token_snapshot(&[("opus", 5_000)], &[("Claude", 5_000)]);
    assert!(rings(&tokens_only, ShareRings::Tokens, SharePeriod::Week).shares_visible);
    assert!(
        !rings(&tokens_only, ShareRings::Money, SharePeriod::Week).shares_visible,
        "money rings drew a week that cost no money"
    );
}

#[test]
fn the_money_legend_writes_amounts_like_the_ring_total() {
    let snapshot = ring_snapshot(
        &[("big", 1576.41), ("cents", 7.26), ("mote", 0.001)],
        &[("Claude", 1583.671)],
    );
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend[0].amount, "$1.6k");
    assert_eq!(view.model_legend[1].amount, "$7.3");
    assert_eq!(view.model_legend[2].amount, "<$0.1");
}

#[test]
fn a_model_that_cost_nothing_is_invisible_in_money_mode_and_visible_in_token_mode() {
    let paid = [("opus", 6.0), ("sonnet", 3.0), ("qwen3.8-flash-next", 0.4)];
    let mixed = {
        let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
        snapshot.week_models = vec![
            Share {
                label: "opus".to_string(),
                usd: 6.0,
                tokens: 60_000,
            },
            Share {
                label: "sonnet".to_string(),
                usd: 3.0,
                tokens: 30_000,
            },
            Share {
                label: "qwen3.8-flash-next".to_string(),
                usd: 0.4,
                tokens: 4_000,
            },
            Share {
                label: "free".to_string(),
                usd: 0.0,
                tokens: 90_000,
            },
        ];
        snapshot.week_agents = vec![
            Share {
                label: "Claude".to_string(),
                usd: 9.4,
                tokens: 93_000,
            },
            Share {
                label: "OpenCode".to_string(),
                usd: 0.0,
                tokens: 91_000,
            },
        ];
        snapshot
    };
    let without_free = {
        let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
        snapshot.week_models = paid
            .into_iter()
            .map(|(label, usd)| Share {
                label: label.to_string(),
                usd,
                tokens: 0,
            })
            .collect();
        snapshot.week_agents = vec![Share {
            label: "Claude".to_string(),
            usd: 9.4,
            tokens: 0,
        }];
        snapshot
    };
    let mixed_view = rings(&mixed, ShareRings::Money, SharePeriod::Week);
    let without_free_view = rings(&without_free, ShareRings::Money, SharePeriod::Week);
    assert_eq!(
        ExpandedView {
            share_legend_rows: 0,
            ..mixed_view
        },
        ExpandedView {
            share_legend_rows: 0,
            ..without_free_view
        },
        "a model that cost nothing changes what the money mode shows"
    );
    let token_view = rings(&mixed, ShareRings::Tokens, SharePeriod::Week);
    assert_eq!(token_view.model_legend.len(), 4);
    assert_eq!(token_view.model_legend[0].label, "free");
}
