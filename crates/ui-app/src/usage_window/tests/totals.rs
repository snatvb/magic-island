use super::*;
#[test]
fn the_total_agents_and_totals_come_from_the_report() {
    let window = shown(report());
    assert_eq!(state(&window).get_total().to_string(), "≥$5,610.51");
    assert_eq!(
        state(&window).get_period_caption().to_string(),
        "Last 7 days"
    );
    assert_eq!(state(&window).get_chart_title().to_string(), "Daily cost");
    assert_eq!(state(&window).get_agents().row_count(), 2);
    let first = state(&window)
        .get_agents()
        .row_data(0)
        .expect("the Claude row");
    assert_eq!(first.name.to_string(), "Claude");
    assert_eq!(first.amount.to_string(), "$5,610.20");
    assert_eq!(first.secondary.to_string(), "100.0 % · 330M tokens");
    let second = state(&window)
        .get_agents()
        .row_data(1)
        .expect("the OpenCode row");
    assert_eq!(second.amount.to_string(), "$0.31");
    assert_eq!(second.secondary.to_string(), "<0.1 % · 12.3k tokens");
    let amounts: Vec<String> = (0..state(&window).get_totals().row_count())
        .map(|row| {
            state(&window)
                .get_totals()
                .row_data(row)
                .expect("a total")
                .amount
                .to_string()
        })
        .collect();
    assert_eq!(
        amounts,
        ["9.7M", "5M", "4.2M", "180k", "311k", "$52,971.36"].map(String::from)
    );
    let labels: Vec<String> = (0..state(&window).get_totals().row_count())
        .map(|row| {
            state(&window)
                .get_totals()
                .row_data(row)
                .expect("a total")
                .leading
                .to_string()
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Processed tokens",
            "Cached input",
            "Uncached input",
            "Cache write",
            "Output",
            "Cache savings"
        ]
        .map(String::from)
    );
    assert_eq!(state(&window).get_x_right().to_string(), "Nov 29");
    state(&window).set_tab(1);
    render(&window, &report());
    let token_tab_amounts: Vec<String> = (0..state(&window).get_totals().row_count())
        .map(|row| {
            state(&window)
                .get_totals()
                .row_data(row)
                .expect("a total")
                .amount
                .to_string()
        })
        .collect();
    assert_eq!(
        token_tab_amounts, amounts,
        "the Tokens tab must show the same Totals row"
    );
}
