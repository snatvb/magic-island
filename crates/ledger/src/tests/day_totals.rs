use super::*;

#[test]
fn day_totals_added_in_two_calls_equal_summarize_day_over_both_sessions() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-02T00:00:00Z"));
    let mut totals = DayTotals::new(start, end);
    totals.add(sessions[..1].iter(), &prices);
    totals.add(sessions[1..].iter(), &prices);
    assert_eq!(
        totals.finish(),
        summarize_day(sessions.iter(), &prices, start, end)
    );
}

#[test]
fn answers_split_into_rows_by_speed_and_long_context() {
    let cases = [
        (
            "same speed and context",
            Speed::Standard,
            Speed::Standard,
            50_000,
            50_000,
            1,
        ),
        (
            "speed differs",
            Speed::Standard,
            Speed::Fast,
            50_000,
            50_000,
            2,
        ),
        (
            "long context differs",
            Speed::Standard,
            Speed::Standard,
            50_000,
            120_000,
            2,
        ),
    ];
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    for (name, first_speed, second_speed, first_input, second_input, expected_rows) in cases {
        let mut session = Session::new(Provider::Claude, "s1".to_string());
        let mut session_script = Script::default();
        claude(
            &mut session,
            &mut session_script,
            utc("2026-11-30T10:00:00Z"),
            "msg_a",
            HAIKU,
            first_speed,
            usage(first_input, 0),
        );
        claude(
            &mut session,
            &mut session_script,
            utc("2026-11-30T11:00:00Z"),
            "msg_b",
            HAIKU,
            second_speed,
            usage(second_input, 0),
        );
        let mut totals = DayTotals::new(start, end);
        totals.add(std::iter::once(&session), &prices);
        let day = totals.finish();
        assert_eq!(day.rows.len(), expected_rows, "{name}");
        let input: u64 = day.rows.iter().map(|row| row.tokens.input).sum();
        assert_eq!(input, first_input + second_input, "{name}");
    }
}

#[test]
fn an_answer_at_the_day_start_counts_and_one_at_the_day_end_does_not() {
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    let mut session = Session::new(Provider::Claude, "s1".to_string());
    let mut session_script = Script::default();
    claude(
        &mut session,
        &mut session_script,
        start,
        "msg_start",
        HAIKU,
        Speed::Standard,
        usage(7, 0),
    );
    claude(
        &mut session,
        &mut session_script,
        end,
        "msg_end",
        HAIKU,
        Speed::Standard,
        usage(1_000, 0),
    );
    let mut totals = DayTotals::new(start, end);
    totals.add(std::iter::once(&session), &prices);
    let day = totals.finish();
    assert_eq!(day.rows.len(), 1);
    assert_eq!(day.rows[0].tokens, usage(7, 0));
}

#[test]
fn a_day_without_answers_has_no_rows() {
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    let mut later = Session::new(Provider::Claude, "s1".to_string());
    let mut later_script = Script::default();
    claude(
        &mut later,
        &mut later_script,
        utc("2026-12-02T00:00:00Z"),
        "msg_late",
        HAIKU,
        Speed::Standard,
        usage(1, 0),
    );
    let cases: [Vec<Session>; 2] = [Vec::new(), vec![later]];
    for case in cases {
        let mut totals = DayTotals::new(start, end);
        totals.add(case.iter(), &prices);
        assert!(totals.finish().rows.is_empty());
    }
}
