use super::*;
use crate::sessions::active::read_active;
use crate::sessions::fixture::{META, OTHER_SESSION, SESSION, TempHome, USAGE, at, set_modified};
use chrono::{TimeDelta, TimeZone};
use magic_island_pricing::TokenUsage;

const LISTED: &str = r#"[{"session_id":"2025c0de-0000-4000-8000-000000000001","pid":26819,"cwd":"/private/tmp/work","opened_at":"2026-12-23T12:00:00Z"}]"#;
const OTHER_ONLY: &str = r#"[{"session_id":"2025c0de-0000-4000-8000-000000000002"}]"#;
const NOBODY: &str = "[]";
const BROKEN: &str = r#"[{"session_id":"#;

type RunningRow = (
    Option<i64>,
    Option<&'static str>,
    Option<i64>,
    i64,
    Option<i64>,
);

fn read(home: &TempHome, id: &str) -> Session {
    let active = read_active(&home.path);
    read_session(&home.folder(id), active.as_deref())
        .unwrap()
        .expect("a session")
}

fn usage_file(turns: &[&str]) -> String {
    format!(r#"{{"turns":[{}]}}"#, turns.join(","))
}

fn usages_of(turns: &[&str]) -> Vec<TokenUsage> {
    let home = TempHome::new("grok-usages");
    home.session_file(SESSION, "meta.json", r#"{"title":"usages"}"#);
    home.session_file(SESSION, "usage.json", &usage_file(turns));
    let mut usages: Vec<TokenUsage> = read(&home, SESSION).usages().copied().collect();
    usages.sort_by_key(|usage| {
        (
            usage.input,
            usage.output,
            usage.cache_read,
            usage.cache_write_5m,
        )
    });
    usages
}

fn inputs_of(turns: &[&str]) -> Vec<u64> {
    usages_of(turns).iter().map(|usage| usage.input).collect()
}

#[test]
fn the_sample_folder_gives_name_model_tokens_and_last_activity() {
    let home = TempHome::new("grok-sample");
    home.session(SESSION);
    home.session_file(SESSION, "usage.json", USAGE);
    home.session_file(SESSION, "grok-session-model", "grok-4.7");
    let session = read(&home, SESSION);
    assert_eq!(session.name(), "Run sleep echo then reply done");
    assert_eq!(session.model(), Some("grok-4.7"));
    let half = TokenUsage {
        input: 7636,
        output: 75,
        cache_read: 10048,
        ..TokenUsage::default()
    };
    let usages: Vec<TokenUsage> = session.usages().copied().collect();
    assert_eq!(usages, vec![half, half]);
    let ended =
        Utc.with_ymd_and_hms(2026, 12, 23, 12, 3, 58).unwrap() + TimeDelta::microseconds(38_268);
    assert_eq!(session.turn().last_activity(), Some(ended));
}

#[test]
fn a_running_turn_follows_the_started_file_the_active_list_and_the_wal() {
    let rows: [RunningRow; 9] = [
        (Some(0), Some(LISTED), None, 1, Some(0)),
        (Some(0), None, None, 1, Some(0)),
        (Some(0), Some(BROKEN), None, 1, Some(0)),
        (Some(0), Some(NOBODY), None, 1, None),
        (Some(0), Some(OTHER_ONLY), None, 1, None),
        (None, Some(LISTED), None, 1, None),
        (Some(0), Some(LISTED), None, 9, Some(0)),
        (Some(0), Some(LISTED), None, 10, None),
        (Some(0), Some(LISTED), Some(15), 16, Some(0)),
    ];
    for (index, (started, active, wal, now, expected)) in rows.into_iter().enumerate() {
        let home = TempHome::new(&format!("grok-running-{index}"));
        home.session(SESSION);
        if let Some(started) = started {
            let path = home.session_file(SESSION, STARTED_FILE, "");
            set_modified(&path, at(started));
        }
        if let Some(wal) = wal {
            let path = home.session_file(SESSION, WAL_FILE, "");
            set_modified(&path, at(wal));
        }
        if let Some(active) = active {
            home.write_active(active);
        }
        let session = read(&home, SESSION);
        assert_eq!(
            session.turn().running_since(at(now)),
            expected.map(at),
            "row {index}"
        );
    }
}

#[test]
fn tokens_split_into_the_counters_of_one_model_call() {
    let rows = [
        (
            r#"{"endedAt":"2026-12-23T12:00:00Z","modelUsage":{"grok-4.7":{"inputTokens":1000,"outputTokens":50,"cachedReadTokens":300,"cacheCreationTokens":200,"modelCalls":1}}}"#,
            TokenUsage {
                input: 500,
                output: 50,
                cache_read: 300,
                cache_write_5m: 200,
                ..TokenUsage::default()
            },
        ),
        (
            r#"{"endedAt":"2026-12-23T12:00:00Z","modelUsage":{"grok-4.7":{"inputTokens":100,"outputTokens":5,"cachedReadTokens":300,"cacheCreationTokens":0,"modelCalls":1}}}"#,
            TokenUsage {
                input: 0,
                output: 5,
                cache_read: 300,
                ..TokenUsage::default()
            },
        ),
        (
            r#"{"endedAt":"2026-12-23T12:00:00Z","modelUsage":{"grok-4.7":{"inputTokens":1000,"outputTokens":50,"modelCalls":1}}}"#,
            TokenUsage {
                input: 1000,
                output: 50,
                ..TokenUsage::default()
            },
        ),
        (
            r#"{"endedAt":"2026-12-23T12:00:00Z","primaryModelId":"grok-4.7","inputTokens":1000,"outputTokens":50,"cachedReadTokens":0,"modelCalls":1}"#,
            TokenUsage {
                input: 1000,
                output: 50,
                ..TokenUsage::default()
            },
        ),
    ];
    for (index, (turn, expected)) in rows.into_iter().enumerate() {
        assert_eq!(usages_of(&[turn]), vec![expected], "row {index}");
    }
}

#[test]
fn model_calls_share_the_tokens_with_the_remainder_on_the_first() {
    let rows: [(u64, u64, Vec<u64>); 4] = [
        (1, 7, vec![7]),
        (0, 7, vec![7]),
        (3, 10, vec![3, 3, 4]),
        (2000, 2500, [vec![2; 500], vec![3; 500]].concat()),
    ];
    for (calls, input, expected) in rows {
        let turn = format!(
            r#"{{"endedAt":"2026-12-23T12:00:00Z","turnId":"t","modelUsage":{{"grok-4.7":{{"inputTokens":{input},"outputTokens":0,"modelCalls":{calls}}}}}}}"#
        );
        assert_eq!(
            inputs_of(&[turn.as_str()]),
            expected,
            "calls {calls}, input {input}"
        );
    }
}

#[test]
fn a_forked_session_skips_turns_that_ended_before_it_was_created() {
    let home = TempHome::new("grok-fork");
    let meta = format!(
        r#"{{"createdAtMs":{},"workspacePaths":["/work"]}}"#,
        at(0).timestamp_millis()
    );
    home.session_file(SESSION, "meta.json", &meta);
    let before = r#"{"endedAt":"2026-11-23T12:00:00Z","turnId":"before","modelUsage":{"grok-4.7":{"inputTokens":100,"outputTokens":1,"modelCalls":1}}}"#;
    let boundary = r#"{"endedAt":"2026-12-23T12:00:00Z","turnId":"boundary","modelUsage":{"grok-4.7":{"inputTokens":200,"outputTokens":1,"modelCalls":1}}}"#;
    let after = r#"{"endedAt":"2026-12-23T12:05:00Z","turnId":"after","modelUsage":{"grok-4.7":{"inputTokens":300,"outputTokens":1,"modelCalls":1}}}"#;
    home.session_file(
        SESSION,
        "usage.json",
        &usage_file(&[before, boundary, after]),
    );
    let session = read(&home, SESSION);
    let inputs: Vec<u64> = {
        let mut inputs: Vec<u64> = session.usages().map(|usage| usage.input).collect();
        inputs.sort_unstable();
        inputs
    };
    assert_eq!(inputs, vec![200, 300]);
}

#[test]
fn rows_without_tokens_or_an_end_are_not_answers() {
    let rows: [(&str, usize); 4] = [
        (
            r#"{"endedAt":"2026-12-23T12:00:00Z","turnId":"a","modelUsage":{"grok-4.7":{"modelCalls":2}}}"#,
            0,
        ),
        (
            r#"{"turnId":"b","modelUsage":{"grok-4.7":{"inputTokens":5,"modelCalls":1}}}"#,
            0,
        ),
        (
            r#"{"endedAt":"2026-12-23T12:00:00Z","turnId":"c","zzz":1,"modelUsage":{"grok-4.7":{"inputTokens":5,"zzz":2}}}"#,
            1,
        ),
        (
            r#"{"endedAt":"not a time","modelUsage":{"grok-4.7":{"inputTokens":5}}}"#,
            0,
        ),
    ];
    for (index, (turn, expected)) in rows.into_iter().enumerate() {
        assert_eq!(usages_of(&[turn]).len(), expected, "row {index}");
    }
}

#[test]
fn a_blank_title_falls_back_to_the_folder_of_the_first_workspace_path() {
    let home = TempHome::new("grok-blank-title");
    home.session_file(
        SESSION,
        "meta.json",
        r#"{"title":"  ","workspacePaths":["/private/tmp/work"]}"#,
    );
    assert_eq!(read(&home, SESSION).name(), "work");
}

#[test]
fn the_model_file_names_the_session_until_a_turn_says_otherwise() {
    let home = TempHome::new("grok-model-file");
    home.session(SESSION);
    home.session_file(SESSION, MODEL_FILE, "grok-4.6\n");
    assert_eq!(read(&home, SESSION).model(), Some("grok-4.6"));
}

#[test]
fn a_folder_without_meta_is_not_a_session() {
    let home = TempHome::new("grok-no-meta");
    home.session_file(OTHER_SESSION, "usage.json", USAGE);
    let outcome = read_session(&home.folder(OTHER_SESSION), None);
    assert!(matches!(outcome, Ok(None)));
}

#[test]
fn a_half_written_file_is_a_failed_read() {
    let home = TempHome::new("grok-broken");
    home.session_file(SESSION, "meta.json", META);
    home.session_file(SESSION, "usage.json", r#"{"turns":["#);
    let outcome = read_session(&home.folder(SESSION), None);
    assert_eq!(outcome.unwrap_err().kind(), io::ErrorKind::InvalidData);
}
