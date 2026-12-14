use super::*;
use magic_island_domain::session::script::Script;
use magic_island_pricing::model_name::short_model;

const V2_LEDGER: &str = r#"{"version":2,"tiers":{},"filters":[],"days":{"2026-11-30":{"start":"2026-11-30T00:00:00Z","end":"2026-12-01T00:00:00Z","rows":[{"provider":"claude","model":"claude-opus-5-5","speed":"standard","long_context":false,"tokens":{"input":1,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"unreported":{"input":1,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"reported_usd":0.0}]}}}"#;

type FoldKey = (Provider, String, Speed, bool);
type FoldTotals = (TokenUsage, TokenUsage, f64);

fn day(date: NaiveDate, sessions: &[Session]) -> LedgerDay {
    let (start, end) = day_bounds(date, &tz(0));
    summarize_day(sessions.iter(), &PriceTable::embedded(), start, end)
}

fn two_sessions_one_model() -> Vec<Session> {
    let mut first = Session::new(Provider::Claude, "a".to_string());
    let mut first_script = Script::default();
    let mut second = Session::new(Provider::Claude, "b".to_string());
    let mut second_script = Script::default();
    let at = utc("2026-11-30T10:00:00Z");
    claude(
        &mut first,
        &mut first_script,
        at,
        "msg_a",
        OPUS,
        Speed::Standard,
        usage(1_000, 0),
    );
    claude(
        &mut second,
        &mut second_script,
        at,
        "msg_b",
        OPUS,
        Speed::Standard,
        usage(2_000, 0),
    );
    vec![first, second]
}

#[test]
fn two_sessions_on_one_model_give_a_row_each_keyed_by_session() {
    let day = day(naive(2026, 11, 30), &two_sessions_one_model());
    let keyed: Vec<(&str, u64)> = day
        .rows
        .iter()
        .map(|row| (row.session.as_str(), row.tokens.input))
        .collect();
    assert_eq!(keyed, vec![("a", 1_000), ("b", 2_000)]);
}

#[test]
fn the_day_table_names_each_session_with_answers_that_day() {
    let prices = PriceTable::embedded();
    let mut sessions = sessions();
    let mut late = Session::new(Provider::Claude, "late".to_string());
    let mut late_script = Script::default();
    claude(
        &mut late,
        &mut late_script,
        utc("2026-12-02T08:00:00Z"),
        "msg_late",
        HAIKU,
        Speed::Standard,
        usage(1, 0),
    );
    sessions.push(late);
    let day = day(naive(2026, 11, 30), &sessions);
    assert_eq!(
        day.sessions,
        vec![
            LedgerSession {
                provider: Provider::Claude,
                id: "s1".to_string(),
                name: "s1".to_string(),
                model: Some(short_model(&prices, SONNET)),
                last_activity: Some(utc("2026-12-01T10:00:01Z")),
                hidden: false,
            },
            LedgerSession {
                provider: Provider::OpenCode,
                id: "oc1".to_string(),
                name: "oc1".to_string(),
                model: Some(short_model(&prices, QWEN)),
                last_activity: Some(utc("2026-12-01T09:30:00Z")),
                hidden: false,
            },
        ]
    );
}

#[test]
fn a_hidden_session_keeps_its_totals_and_is_marked_in_the_table() {
    let mut hidden = Session::new(Provider::Claude, "secret".to_string());
    let mut hidden_script = Script::default();
    hidden.set_hidden();
    claude(
        &mut hidden,
        &mut hidden_script,
        utc("2026-11-30T10:00:00Z"),
        "msg_secret",
        HAIKU,
        Speed::Standard,
        usage(120_000, 1_000),
    );
    let day = day(naive(2026, 11, 30), std::slice::from_ref(&hidden));
    assert_eq!(day.rows.len(), 1);
    assert_eq!(day.rows[0].tokens, usage(120_000, 1_000));
    assert_eq!(day.sessions.len(), 1);
    assert!(day.sessions[0].hidden);
}

#[test]
fn a_day_sums_to_the_same_totals_as_the_fold_by_model_provider_speed_and_context() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    for date in [naive(2026, 11, 30), naive(2026, 12, 1)] {
        let (start, end) = day_bounds(date, &tz(0));
        let mut expected: BTreeMap<FoldKey, FoldTotals> = BTreeMap::new();
        for session in &sessions {
            for answer in session.answers_between(start, end) {
                let long_context = prices.long_context(answer.model, answer.usage);
                let entry = expected
                    .entry((
                        answer.provider,
                        answer.model.to_string(),
                        answer.speed,
                        long_context,
                    ))
                    .or_default();
                entry.0 = sum_tokens(entry.0, *answer.usage);
                match answer.reported {
                    Some(reported) => entry.2 += reported,
                    None => entry.1 = sum_tokens(entry.1, *answer.usage),
                }
            }
        }
        let mut actual: BTreeMap<FoldKey, FoldTotals> = BTreeMap::new();
        for row in summarize_day(sessions.iter(), &prices, start, end).rows {
            let entry = actual
                .entry((row.provider, row.model, row.speed, row.long_context))
                .or_default();
            entry.0 = sum_tokens(entry.0, row.tokens);
            entry.1 = sum_tokens(entry.1, row.unreported);
            entry.2 += row.reported_usd;
        }
        assert_eq!(
            actual.keys().collect::<Vec<_>>(),
            expected.keys().collect::<Vec<_>>(),
            "{date}"
        );
        for (key, (tokens, unreported, reported)) in &expected {
            let (actual_tokens, actual_unreported, actual_reported) = actual[key];
            assert_eq!(actual_tokens, *tokens, "{date} {key:?}");
            assert_eq!(actual_unreported, *unreported, "{date} {key:?}");
            assert!(within(actual_reported, *reported), "{date} {key:?}");
        }
    }
}

#[test]
fn a_day_with_session_tables_survives_the_saved_json() {
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let (start, end) = day_bounds(naive(2026, 11, 30), &tz(0));
    ledger.insert(
        naive(2026, 11, 30),
        summarize_day(sessions().iter(), &PriceTable::embedded(), start, end),
    );
    let parsed = Ledger::from_json(&ledger.to_json()).expect("the ledger parses back");
    assert_eq!(parsed, ledger);
}

#[test]
fn a_ledger_from_before_the_session_rows_is_refused() {
    assert!(Ledger::from_json(V2_LEDGER).is_err());
}

#[test]
fn a_group_member_session_is_labelled_with_the_group_name() {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(magic_island_pricing::PriceSettings {
        groups: std::collections::BTreeMap::from([("local".to_string(), vec![OPUS.to_string()])]),
        ..Default::default()
    });
    let mut session = Session::new(Provider::Claude, "s".to_string());
    let mut script = Script::default();
    claude(
        &mut session,
        &mut script,
        utc("2026-11-30T10:00:00Z"),
        "msg",
        OPUS,
        Speed::Standard,
        usage(1_000, 0),
    );
    let (start, end) = day_bounds(naive(2026, 11, 30), &tz(0));
    let day = summarize_day(std::slice::from_ref(&session).iter(), &prices, start, end);
    assert_eq!(day.sessions[0].model.as_deref(), Some("local"));
}
