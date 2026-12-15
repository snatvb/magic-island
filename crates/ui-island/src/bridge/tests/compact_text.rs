use super::*;

fn compact_cases() -> Vec<(f64, &'static str)> {
    vec![
        (0.0, "$0"),
        (0.04, "<$0.1"),
        (0.06, "$0.1"),
        (9.4, "$9.4"),
        (9.94, "$9.9"),
        (9.96, "$10"),
        (955.2, "$955"),
        (999.4, "$999"),
        (999.6, "$1.0k"),
        (1_234.0, "$1.2k"),
        (9_940.0, "$9.9k"),
        (9_960.0, "$10k"),
        (999_400.0, "$999k"),
        (999_600.0, "$1.0M"),
        (12_300_000.0, "$12M"),
    ]
}

#[test]
fn the_speed_text_compacts_from_a_thousand_like_token_amounts() {
    let shown: Vec<String> = [999.0, 1_000.0, 1_200.0, 9_950.0]
        .into_iter()
        .map(speed_amount)
        .collect();
    assert_eq!(
        shown,
        ["999 t/s", "1.0k t/s", "1.2k t/s", "10k t/s"].map(String::from)
    );
}

#[test]
fn speed_that_rounds_up_to_a_thousand_is_written_in_k() {
    let shown: Vec<String> = [999.4, 999.5, 999.6]
        .into_iter()
        .map(speed_amount)
        .collect();
    assert_eq!(shown, ["999 t/s", "1.0k t/s", "1.0k t/s"].map(String::from));
}

#[test]
fn compact_token_amounts_never_show_a_value_that_belongs_in_the_next_unit() {
    let shown: Vec<String> = [
        999_u64,
        1_000,
        9_949,
        9_950,
        9_999,
        10_000,
        999_499,
        999_500,
        999_999,
        1_000_000,
        9_999_999,
        999_999_999,
        1_000_000_000,
    ]
    .into_iter()
    .map(token_amount)
    .collect();
    assert_eq!(
        shown,
        [
            "999", "1.0k", "9.9k", "10k", "10k", "10k", "999k", "1.0M", "1.0M", "1.0M", "10M",
            "1.0B", "1.0B"
        ]
        .map(String::from)
    );
}

#[test]
fn the_compact_ring_total_never_shows_a_value_that_belongs_in_the_next_unit() {
    for (usd, expected) in compact_cases() {
        assert_eq!(compact_money(usd), expected, "the total for {usd} USD");
    }
}
