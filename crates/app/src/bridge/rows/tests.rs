use super::limit_share_text;

#[test]
fn a_limit_share_reads_as_a_percent_with_one_decimal_below_ten() {
    let cases = [
        (None, ""),
        (Some(0.0), ""),
        (Some(0.04), ""),
        (Some(0.1), "0.1%"),
        (Some(3.24), "3.2%"),
        (Some(9.96), "10%"),
        (Some(11.4), "11%"),
        (Some(100.0), "100%"),
    ];
    for (percent, expected) in cases {
        assert_eq!(limit_share_text(percent), expected, "{percent:?}");
    }
}
