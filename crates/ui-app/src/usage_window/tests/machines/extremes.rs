use super::*;

#[test]
fn a_day_before_the_first_one_here_is_in_the_total_and_in_the_models() {
    let desk = Desk::with_own(vec![on("mac")]);
    let mut west = mac_usage();
    west.points[0].start_local = utc("2026-11-26T00:00:00Z").naive_utc();
    desk.answer("mac", west);
    choose(&desk, 2);
    assert_eq!(desk.total(), "$1,402.63");
    let row = desk.state().get_breakdown().row_data(0).unwrap();
    assert_eq!(
        (row.amount, row.share),
        ("$1,402.63".into(), "100.0 %".into())
    );
}

#[test]
fn tokens_beyond_the_largest_number_do_not_break_the_page() {
    let desk = Desk::with_own(vec![on("mac")]);
    let mut huge = mac_usage();
    let providers = huge.points[0].providers.as_mut().unwrap();
    providers[0].split.tokens.input = u64::MAX;
    providers[0].split.tokens.output = u64::MAX;
    desk.answer("mac", huge);
    let processed = desk.state().get_totals().row_data(0).unwrap();
    assert_eq!(processed.amount, token_count(u64::MAX));
}

#[test]
fn a_long_name_of_a_machine_stays_in_its_column() {
    const COLUMN_END: usize = SIDEBAR + 20 + 326;
    let lit_beside_the_column = |name: &str| {
        let desk = Desk::with_own(vec![on(name)]);
        let beside = || {
            let picture = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
                SCREEN_WIDTH,
                SCREEN_HEIGHT,
            );
            let below_the_chart = picture.chunks(SCREEN_WIDTH as usize).skip(400);
            below_the_chart
                .map(|line| line[COLUMN_END..COLUMN_END + 20].to_vec())
                .collect::<Vec<_>>()
        };
        desk.answer(name, small_usage(9_000.0));
        assert_eq!(desk.machine_rows()[0].0, name);
        beside()
    };
    let long = "attic-machine-".repeat(4);
    assert!(lit_beside_the_column(&long) == lit_beside_the_column("mac"));
}
