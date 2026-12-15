use super::*;
#[test]
fn the_tokens_tab_shows_processed_tokens_instead_of_money() {
    let window = shown(report());
    state(&window).set_tab(1);
    render(&window, &report());
    assert_eq!(state(&window).get_total().to_string(), "≥330M");
    render(
        &window,
        &UsageReport {
            complete: true,
            ..report()
        },
    );
    assert_eq!(state(&window).get_total().to_string(), "330M");
    assert_eq!(
        state(&window).get_chart_title().to_string(),
        "Daily processed tokens"
    );
    assert_eq!(
        state(&window).get_types_title().to_string(),
        "Tokens by type"
    );
    assert_eq!(
        state(&window)
            .get_agents()
            .row_data(0)
            .expect("a row")
            .amount
            .to_string(),
        "330M"
    );
    assert_eq!(
        state(&window)
            .get_agents()
            .row_data(0)
            .expect("a row")
            .secondary
            .to_string(),
        "100.0 % · $5,610.20"
    );
}

#[test]
fn the_tab_switch_offers_only_cost_and_tokens() {
    let (_, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let lit: Vec<(usize, usize)> = (70..102)
        .flat_map(|y| (SIDEBAR + 205..SIDEBAR + 320).map(move |x| (x, y)))
        .filter(|(x, y)| brightness(&buffer[y * (712 + SIDEBAR) + x]) > 60)
        .collect();
    assert!(
        lit.is_empty(),
        "something is drawn right of the Cost · Tokens switch: {:?}",
        &lit[..lit.len().min(5)]
    );
}
