use super::*;

fn split_report() -> UsageReport {
    let mut report = report();
    for model in &mut report.models {
        model.split = input_only(model.usd);
    }
    report
}

fn answered_once(second_answer_label: &str) -> (Desk, UsageParts) {
    let desk = Desk::waiting(vec![on("mac")]);
    deliver(&desk.handle, split_report());
    desk.answer("mac", usage_of(Provider::Claude, "opus", 1.0, 10));
    let second = usage_of(Provider::Claude, second_answer_label, 101.0, 10);
    (desk, second)
}

#[test]
fn the_card_over_a_row_lives_through_an_added_report_and_shows_the_new_sum() {
    let (desk, second) = answered_once("opus");
    desk.rest_on_row("opus");
    assert_eq!(desk.row_tip(), ("opus".into(), "$5,611.20".into()));
    desk.answer("mac", second);
    desk.draw();
    assert!(desk.window.get_row_tip_shown());
    assert_eq!(desk.row_tip(), ("opus".into(), "$5,711.20".into()));
}

#[test]
fn the_card_goes_when_another_row_takes_the_place_of_its_one() {
    let (desk, second) = answered_once("fable");
    desk.rest_on_row("qwen");
    desk.answer("mac", second);
    advance_time(Duration::from_millis(1));
    assert!(!desk.window.get_row_tip_shown());
}

#[test]
fn the_card_goes_when_the_table_moves_away_from_it() {
    let desk = Desk::waiting(vec![on("mac")]);
    deliver(&desk.handle, split_report());
    desk.rest_on_row("opus");
    let before = desk.window.get_rows_top();
    desk.answer("mac", small_usage(1.0));
    desk.draw();
    assert!(desk.window.get_rows_top() > before);
    assert!(!desk.window.get_row_tip_shown());
}

#[test]
fn the_tip_of_the_chart_lives_through_an_added_report() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.state().invoke_hovered_at(1.0);
    assert_eq!(desk.state().get_tip_total(), "$5,200.31");
    desk.answer("mac", small_usage(100.0));
    assert!(desk.state().get_hovered());
    assert_eq!(desk.state().get_tip_total(), "$5,300.31");
}
