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

#[test]
fn a_day_of_mixed_answers_folds_into_the_expected_day() {
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    let mut claude_one = Session::new(Provider::Claude, "s1".to_string());
    let mut claude_one_script = Script::default();
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-11-29T23:59:59Z"),
        "msg_before",
        HAIKU,
        Speed::Standard,
        usage(900, 0),
    );
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-11-30T10:00:00Z"),
        "msg_a",
        HAIKU,
        Speed::Standard,
        usage(50_000, 0),
    );
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-11-30T11:00:00Z"),
        "msg_b",
        HAIKU,
        Speed::Standard,
        usage(20_000, 5_000),
    );
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-11-30T12:00:00Z"),
        "msg_c",
        HAIKU,
        Speed::Standard,
        usage(120_000, 0),
    );
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-11-30T13:00:00Z"),
        "msg_d",
        HAIKU,
        Speed::Fast,
        usage(10_000, 0),
    );
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-11-30T14:00:00Z"),
        "msg_e",
        SONNET,
        Speed::Standard,
        usage(30_000, 0),
    );
    claude(
        &mut claude_one,
        &mut claude_one_script,
        utc("2026-12-01T00:00:00Z"),
        "msg_after",
        HAIKU,
        Speed::Standard,
        usage(999, 0),
    );
    let mut claude_two = Session::new(Provider::Claude, "s2".to_string());
    let mut claude_two_script = Script::default();
    claude(
        &mut claude_two,
        &mut claude_two_script,
        utc("2026-11-30T09:00:00Z"),
        "msg_f",
        HAIKU,
        Speed::Standard,
        usage(7_000, 700),
    );
    let mut open_code = Session::new(Provider::OpenCode, "o1".to_string());
    opencode(
        &mut open_code,
        utc("2026-11-30T10:00:00Z"),
        "msg_g",
        SONNET,
        usage(1_000, 100),
        0.0,
    );
    opencode(
        &mut open_code,
        utc("2026-11-30T11:00:00Z"),
        "msg_h",
        SONNET,
        usage(2_000, 200),
        0.25,
    );
    opencode(
        &mut open_code,
        utc("2026-11-30T12:00:00Z"),
        "msg_i",
        SONNET,
        usage(3_000, 300),
        0.125,
    );

    let mut totals = DayTotals::new(start, end);
    totals.add([&claude_one, &claude_two, &open_code].into_iter(), &prices);
    let day = totals.finish();

    let expected = LedgerDay {
        start,
        end,
        rows: vec![
            LedgerRow {
                provider: Provider::Claude,
                session: "s1".to_string(),
                model: HAIKU.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: usage(70_000, 5_000),
                unreported: usage(70_000, 5_000),
                reported_usd: 0.0,
            },
            LedgerRow {
                provider: Provider::Claude,
                session: "s1".to_string(),
                model: HAIKU.to_string(),
                speed: Speed::Standard,
                long_context: true,
                tokens: usage(120_000, 0),
                unreported: usage(120_000, 0),
                reported_usd: 0.0,
            },
            LedgerRow {
                provider: Provider::Claude,
                session: "s1".to_string(),
                model: HAIKU.to_string(),
                speed: Speed::Fast,
                long_context: false,
                tokens: usage(10_000, 0),
                unreported: usage(10_000, 0),
                reported_usd: 0.0,
            },
            LedgerRow {
                provider: Provider::Claude,
                session: "s1".to_string(),
                model: SONNET.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: usage(30_000, 0),
                unreported: usage(30_000, 0),
                reported_usd: 0.0,
            },
            LedgerRow {
                provider: Provider::Claude,
                session: "s2".to_string(),
                model: HAIKU.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: usage(7_000, 700),
                unreported: usage(7_000, 700),
                reported_usd: 0.0,
            },
            LedgerRow {
                provider: Provider::OpenCode,
                session: "o1".to_string(),
                model: SONNET.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: usage(6_000, 600),
                unreported: usage(1_000, 100),
                reported_usd: 0.375,
            },
        ],
        absent: BTreeSet::new(),
        sessions: vec![
            LedgerSession {
                provider: Provider::Claude,
                id: "s1".to_string(),
                name: "s1".to_string(),
                model: Some(model_label(&prices, HAIKU)),
                last_activity: Some(utc("2026-12-01T00:00:00Z")),
                hidden: false,
            },
            LedgerSession {
                provider: Provider::Claude,
                id: "s2".to_string(),
                name: "s2".to_string(),
                model: Some(model_label(&prices, HAIKU)),
                last_activity: Some(utc("2026-11-30T09:00:00Z")),
                hidden: false,
            },
            LedgerSession {
                provider: Provider::OpenCode,
                id: "o1".to_string(),
                name: "o1".to_string(),
                model: Some(model_label(&prices, SONNET)),
                last_activity: Some(utc("2026-11-30T12:00:00Z")),
                hidden: false,
            },
        ],
    };
    assert_eq!(day, expected);
}
