use super::*;
#[test]
fn usd_groups_thousands_and_keeps_cents() {
    assert_eq!(usd(52_971.36), "$52,971.36");
    assert_eq!(usd(0.0), "$0.00");
    assert_eq!(usd(-0.004), "$0.00");
    assert_eq!(usd(1.5), "$1.50");
    assert_eq!(usd(999.0), "$999.00");
    assert_eq!(usd(999.999), "$1,000.00");
    assert_eq!(usd(1_234_567.8), "$1,234,567.80");
    assert_eq!(usd(-52_971.36), "-$52,971.36");
}

#[test]
fn the_tokens_chart_is_titled_as_processed_tokens() {
    assert_eq!(
        chart_title(UsagePeriod::Hours24, true),
        "Hourly processed tokens"
    );
    assert_eq!(
        chart_title(UsagePeriod::Days7, true),
        "Daily processed tokens"
    );
    assert_eq!(chart_title(UsagePeriod::Days30, false), "Daily cost");
}

#[test]
fn token_counts_keep_one_decimal_only_under_a_hundred_units() {
    for (tokens, shown) in [
        (999, "999"),
        (1_000, "1k"),
        (16_000, "16k"),
        (16_440, "16.4k"),
        (99_949, "99.9k"),
        (99_950, "100k"),
        (999_000, "999k"),
        (999_499, "999k"),
        (999_950, "1M"),
        (9_700_000, "9.7M"),
        (9_949_999, "9.9M"),
        (9_950_000, "10M"),
        (37_600_000, "37.6M"),
        (99_949_999, "99.9M"),
        (99_950_000, "100M"),
        (321_000_000, "321M"),
        (999_500_000, "1B"),
        (15_700_000_000, "15.7B"),
        (1_570_000_000_000, "1570B"),
    ] {
        assert_eq!(token_count(tokens), shown, "{tokens}");
    }
}

#[test]
fn the_window_and_the_island_round_half_cents_alike() {
    for dollars in [1000.005, 2.675, 5610.205, 0.005, -0.005, 999.995, 1.005] {
        assert_eq!(
            usd(dollars).replace(',', ""),
            magic_island_pricing::money::format_usd(dollars),
            "{dollars}"
        );
    }
    assert_eq!(usd(5610.205), "$5,610.21");
}

#[test]
fn every_dollar_amount_in_the_window_groups_thousands() {
    let window = shown(report());
    let tick = state(&window)
        .get_ticks()
        .row_data(1)
        .expect("the $2,000 tick");
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    let claude = state(&window)
        .get_agents()
        .row_data(0)
        .expect("the Claude row");
    assert_eq!(
        [
            state(&window).get_total().to_string(),
            claude.amount.to_string(),
            tick.label.to_string(),
            opus.amount.to_string(),
        ],
        ["≥$5,610.51", "$5,610.20", "$2,000", "$5,610.20"].map(String::from)
    );
    render(&window, &month_report());
    let output = state(&window)
        .get_types()
        .row_data(3)
        .expect("the output type");
    assert_eq!(output.label, "Output");
    assert_eq!(output.amount, "$1,040.88");
    state(&window).set_breakdown_choice(1);
    render(&window, &report());
    let day = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the newest day");
    assert_eq!(day.amount, "$5,200.31");
}

#[test]
fn axis_labels_show_whole_dollars_and_compact_tokens() {
    let window = shown(report());
    let labels: Vec<String> = (0..state(&window).get_ticks().row_count())
        .map(|row| {
            state(&window)
                .get_ticks()
                .row_data(row)
                .expect("a tick")
                .label
                .to_string()
        })
        .collect();
    assert_eq!(labels, ["$0", "$2,000", "$4,000", "$6,000"]);
    assert_eq!(axis_amount(0.25, false), "$0.25");
    assert_eq!(axis_amount(1_000_000_000.0, true), "1B");
    assert_eq!(axis_amount(300_000_000.0, true), "300M");
}

#[test]
fn a_tiny_share_reads_as_under_a_tenth_not_zero() {
    assert_eq!(percent(0.0055), "<0.1 %");
    assert_eq!(percent(0.0), "0.0 %");
    assert_eq!(percent(0.06), "0.1 %");
    assert_eq!(percent(99.995), "100.0 %");
}
