use super::*;
use magic_island_domain::session::Provider;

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

fn row_with(id: &str, cost_usd: f64, tokens: u64) -> SessionRow {
    SessionRow {
        cost_usd,
        tokens,
        ..SessionRow::new(Provider::Claude, id)
    }
}

fn options(hovered: Option<&str>) -> RowOptions<'_> {
    RowOptions {
        show_speed: false,
        share_window: ShareWindow::Week,
        look: MachinesLook::Groups,
        hovered_row: hovered,
        folds: Folds::default(),
    }
}

fn shown_cost(row: &SessionRow, sub: bool, hovered: Option<&str>) -> String {
    row_view(row, sub, DateTime::<Utc>::MIN_UTC, options(hovered))
        .cost
        .to_string()
}

#[test]
fn a_hovered_row_shows_tokens_in_place_of_the_price() {
    let row = row_with("a", 2.5, 1_234_567);
    assert_eq!(shown_cost(&row, false, Some("a")), "1.2M");
    assert_eq!(shown_cost(&row, false, None), format_usd(2.5));
}

#[test]
fn a_hovered_row_compacts_tokens_like_the_rings_do() {
    for (tokens, expected) in [(0, "0"), (999, "999"), (1_000, "1.0k"), (999_500, "1.0M")] {
        let row = row_with("a", 2.5, tokens);
        assert_eq!(shown_cost(&row, false, Some("a")), expected, "{tokens}");
    }
}

#[test]
fn a_hovered_sub_row_shows_tokens_in_place_of_the_price() {
    let row = row_with("child", 2.5, 1_234_567);
    assert_eq!(shown_cost(&row, true, Some("child")), "1.2M");
    assert_eq!(shown_cost(&row, true, None), format_usd(2.5));
}

#[test]
fn only_the_hovered_of_two_rows_shows_tokens() {
    let a = row_with("a", 2.5, 1_234_567);
    let b = row_with("b", 1.5, 4_500);
    assert_eq!(shown_cost(&a, false, Some("b")), format_usd(2.5));
    assert_eq!(shown_cost(&b, false, Some("b")), "4.5k");
}
