use super::*;

const LEDGER_JSON: &str = concat!(
    r#"{"version":3,"tiers":{"claude-haiku-5-5":100000},"filters":["proj-a"],"days":{"#,
    r#""2026-11-30":{"start":"2026-11-30T00:00:00Z","end":"2026-12-01T00:00:00Z","rows":["#,
    r#"{"provider":"claude","session":"s1","model":"claude-opus-5-5","speed":"standard","long_context":false,"#,
    r#""tokens":{"input":1000000,"output":10000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""unreported":{"input":1000000,"output":10000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""reported_usd":0.0},"#,
    r#"{"provider":"claude","session":"s1","model":"claude-haiku-5-5","speed":"standard","long_context":true,"#,
    r#""tokens":{"input":120000,"output":1000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""unreported":{"input":120000,"output":1000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""reported_usd":0.0}],"sessions":[]},"#,
    r#""2026-12-01":{"start":"2026-12-01T00:00:00Z","end":"2026-12-02T00:00:00Z","rows":["#,
    r#"{"provider":"opencode","session":"oc1","model":"gateway/qwen3.8-flash-next","speed":"fast","long_context":false,"#,
    r#""tokens":{"input":3000,"output":900,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""unreported":{"input":0,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""reported_usd":0.03}],"sessions":[]}}}"#,
);

#[test]
fn a_ledger_saved_under_the_old_filtered_meaning_does_not_fit() {
    let prices = PriceTable::embedded();
    let saved = json_ledger()
        .to_json()
        .replace(&format!("\"version\":{LEDGER_VERSION}"), "\"version\":1");
    let old = Ledger::from_json(&saved).expect("the old json still parses");
    assert!(!old.fits(&prices.tiers(), &["proj-a".to_string()]));
}

#[test]
fn json_round_trip_preserves_the_ledger() {
    let ledger = json_ledger();
    let text = ledger.to_json();
    assert_eq!(text, LEDGER_JSON);
    let parsed = Ledger::from_json(&text).expect("the ledger json parses back");
    assert_eq!(parsed, ledger);
}

#[test]
fn json_rejects_garbage() {
    assert!(Ledger::from_json("{").is_err());
    assert!(Ledger::from_json(r#"{"version":1}"#).is_err());
}

pub(super) fn json_ledger() -> Ledger {
    let mut ledger = Ledger::new(
        BTreeMap::from([(HAIKU.to_string(), 100_000)]),
        vec!["proj-a".to_string()],
    );
    ledger.insert(
        naive(2026, 11, 30),
        LedgerDay {
            start: utc("2026-11-30T00:00:00Z"),
            end: utc("2026-12-01T00:00:00Z"),
            rows: vec![
                LedgerRow {
                    provider: Provider::Claude,
                    session: "s1".to_string(),
                    model: OPUS.to_string(),
                    speed: Speed::Standard,
                    long_context: false,
                    tokens: usage(1_000_000, 10_000),
                    unreported: usage(1_000_000, 10_000),
                    reported_usd: 0.0,
                },
                LedgerRow {
                    provider: Provider::Claude,
                    session: "s1".to_string(),
                    model: HAIKU.to_string(),
                    speed: Speed::Standard,
                    long_context: true,
                    tokens: usage(120_000, 1_000),
                    unreported: usage(120_000, 1_000),
                    reported_usd: 0.0,
                },
            ],
            absent: BTreeSet::new(),
            sessions: Vec::new(),
        },
    );
    ledger.insert(
        naive(2026, 12, 1),
        LedgerDay {
            start: utc("2026-12-01T00:00:00Z"),
            end: utc("2026-12-02T00:00:00Z"),
            rows: vec![LedgerRow {
                provider: Provider::OpenCode,
                session: "oc1".to_string(),
                model: QWEN.to_string(),
                speed: Speed::Fast,
                long_context: false,
                tokens: usage(3_000, 900),
                unreported: TokenUsage::default(),
                reported_usd: 0.03,
            }],
            absent: BTreeSet::new(),
            sessions: Vec::new(),
        },
    );
    ledger
}

#[test]
fn an_absent_day_survives_the_saved_json_and_an_unmarked_day_needs_no_flag() {
    let mut ledger = json_ledger();
    ledger.insert(naive(2026, 12, 2), absent_day());
    let parsed = Ledger::from_json(&ledger.to_json()).expect("the flag survives the round trip");
    assert_eq!(parsed, ledger);
    let legacy = Ledger::from_json(LEDGER_JSON).expect("json without the flag still parses");
    assert!(
        !legacy
            .stored_day(naive(2026, 11, 30), &tz(0))
            .expect("the day")
            .is_absent(Provider::Claude)
    );
    assert_eq!(legacy, json_ledger());
}

fn ledger_with_day_fields(fields: &str) -> String {
    format!(
        r#"{{"version":3,"tiers":{{"claude-haiku-5-5":100000}},"filters":["proj-a"],"days":{{"2026-11-30":{{"start":"2026-11-30T00:00:00Z","end":"2026-12-01T00:00:00Z","rows":[]{fields},"sessions":[]}}}}}}"#
    )
}

#[test]
fn a_day_reads_the_absent_providers_and_saves_them_as_a_set() {
    let cases: [(&str, bool, bool, Option<&str>); 4] = [
        (
            r#","claude_absent":true"#,
            true,
            false,
            Some(r#""absent":["claude"]"#),
        ),
        (r#","claude_absent":false"#, false, false, None),
        (
            r#","absent":["claude","opencode"]"#,
            true,
            true,
            Some(r#""absent":["claude","opencode"]"#),
        ),
        ("", false, false, None),
    ];
    for (fields, claude, opencode, written) in cases {
        let ledger = Ledger::from_json(&ledger_with_day_fields(fields)).expect("the day parses");
        let day = ledger
            .stored_day(naive(2026, 11, 30), &tz(0))
            .expect("the day");
        assert_eq!(day.is_absent(Provider::Claude), claude, "{fields}");
        assert_eq!(day.is_absent(Provider::OpenCode), opencode, "{fields}");
        let saved = ledger.to_json();
        assert!(!saved.contains("claude_absent"), "{fields}");
        match written {
            Some(fragment) => assert!(saved.contains(fragment), "{fields}"),
            None => assert!(!saved.contains("\"absent\""), "{fields}"),
        }
        let reparsed = Ledger::from_json(&saved).expect("the saved json parses");
        assert_eq!(reparsed, ledger, "{fields}");
    }
}

const KNOWN_ROW: &str = r#"{"provider":"claude","session":"s1","model":"claude-haiku-5-5","speed":"standard","long_context":false,"tokens":{"input":1000,"output":100,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"unreported":{"input":0,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"reported_usd":0.0}"#;
const KNOWN_SESSION: &str = r#"{"provider":"claude","id":"s1","name":"Work","model":null,"last_activity":null,"hidden":false}"#;

fn day_with(rows: &str, extra: &str) -> String {
    format!(
        r#"{{"version":3,"tiers":{{"claude-haiku-5-5":100000}},"filters":["proj-a"],"days":{{"2026-11-30":{{"start":"2026-11-30T00:00:00Z","end":"2026-12-01T00:00:00Z","rows":[{rows}]{extra}}}}}}}"#
    )
}

#[derive(Default)]
struct Kept {
    rows: usize,
    sessions: usize,
    claude_absent: bool,
    absent: usize,
}

#[test]
fn a_day_drops_only_the_entries_of_an_unknown_provider() {
    let zeta_row = KNOWN_ROW.replace("\"claude\"", "\"zeta\"");
    let zeta_session = KNOWN_SESSION.replace("\"claude\"", "\"zeta\"");
    let row_without_session = KNOWN_ROW.replace("\"session\":\"s1\",", "");
    let cases = [
        (
            format!("{KNOWN_ROW},{zeta_row}"),
            String::new(),
            Some(Kept {
                rows: 1,
                ..Kept::default()
            }),
        ),
        (
            String::new(),
            format!(r#","sessions":[{KNOWN_SESSION},{zeta_session}]"#),
            Some(Kept {
                sessions: 1,
                ..Kept::default()
            }),
        ),
        (
            String::new(),
            r#","absent":["claude","zeta"]"#.to_string(),
            Some(Kept {
                claude_absent: true,
                absent: 1,
                ..Kept::default()
            }),
        ),
        (row_without_session, String::new(), None),
    ];
    for (rows, extra, expected) in cases {
        let json = day_with(&rows, &extra);
        let Some(expected) = expected else {
            assert!(Ledger::from_json(&json).is_err(), "{rows}");
            continue;
        };
        let ledger = Ledger::from_json(&json).expect("the day parses without the unknown entries");
        let day = ledger
            .stored_day(naive(2026, 11, 30), &tz(0))
            .expect("the day");
        assert_eq!(day.rows.len(), expected.rows, "{extra}");
        assert_eq!(day.sessions.len(), expected.sessions, "{extra}");
        assert_eq!(
            day.is_absent(Provider::Claude),
            expected.claude_absent,
            "{extra}"
        );
        assert_eq!(day.absent.len(), expected.absent, "{extra}");
    }
}
