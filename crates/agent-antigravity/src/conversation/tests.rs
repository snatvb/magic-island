use super::decode::{Call, Step, Times};
use super::events;
use super::models;
use super::sql::CallRow;
use super::workspace;
use super::*;
use crate::test_support::{
    CallSpec, DbFixture, ProtoWriter, TempRoot, call_data, clock, step_metadata, workspace_data,
};
use chrono::{DateTime, TimeZone, Utc};
use magic_island_domain::session::{AnswerRecord, SessionEvent};
use magic_island_domain::turn::TurnEvent;
use magic_island_pricing::TokenUsage;

const PROMPT: i64 = 14;
const ANSWER: i64 = 15;
const TOOL: i64 = 5;
const DONE: i64 = 3;
const RUNNING: i64 = 2;

type TurnRow = (&'static str, Vec<Step>, Vec<Call>, Vec<TurnEvent>);
type ModelRow = (&'static str, Vec<Call>, Vec<Option<&'static str>>);
type AnswerKey = (String, i64, Option<i64>, Option<i64>);
type AnswerRow = (&'static str, Vec<Step>, Vec<Call>, Vec<AnswerKey>);

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(seconds, 0).unwrap()
}

fn step(idx: i64, kind: i64, status: i64, created: Option<i64>, finished: Option<i64>) -> Step {
    Step {
        idx,
        kind,
        status,
        times: Times {
            created: created.map(at),
            finished: finished.map(at),
        },
    }
}

fn call(idx: i64, steps: &[i64], model: Option<&str>, label: Option<&str>) -> Call {
    Call {
        idx,
        steps: steps.to_vec(),
        model: model.map(str::to_owned),
        label: label.map(str::to_owned),
        usage: TokenUsage::default(),
    }
}

#[test]
fn a_turn_closes_only_on_a_done_answer_that_names_no_other_step() {
    let rows: [TurnRow; 7] = [
        (
            "done answer naming only itself closes at its finish",
            vec![
                step(1, PROMPT, DONE, Some(100), None),
                step(2, ANSWER, DONE, Some(101), Some(105)),
            ],
            vec![call(2, &[2], Some("m"), None)],
            vec![TurnEvent::Open(at(100)), TurnEvent::Close(at(105))],
        ),
        (
            "answer naming a tool step stays open, both steps touch",
            vec![
                step(1, PROMPT, DONE, Some(100), None),
                step(2, TOOL, DONE, Some(101), Some(102)),
                step(3, ANSWER, DONE, Some(103), Some(106)),
            ],
            vec![call(3, &[3, 2], Some("m"), None)],
            vec![
                TurnEvent::Open(at(100)),
                TurnEvent::Touch(at(102)),
                TurnEvent::Touch(at(106)),
            ],
        ),
        (
            "answer without its call row does not close",
            vec![
                step(1, PROMPT, DONE, Some(100), None),
                step(2, ANSWER, DONE, Some(101), Some(105)),
            ],
            vec![],
            vec![TurnEvent::Open(at(100)), TurnEvent::Touch(at(105))],
        ),
        (
            "answer that is not done does not close",
            vec![
                step(1, PROMPT, DONE, Some(100), None),
                step(2, ANSWER, RUNNING, Some(101), Some(105)),
            ],
            vec![call(2, &[2], Some("m"), None)],
            vec![TurnEvent::Open(at(100)), TurnEvent::Touch(at(105))],
        ),
        (
            "steps before the first prompt are ignored",
            vec![
                step(1, TOOL, DONE, Some(90), Some(91)),
                step(2, PROMPT, DONE, Some(100), None),
                step(3, ANSWER, DONE, Some(101), Some(105)),
            ],
            vec![call(3, &[3], Some("m"), None)],
            vec![TurnEvent::Open(at(100)), TurnEvent::Close(at(105))],
        ),
        (
            "a prompt without its created time opens nothing",
            vec![
                step(1, PROMPT, DONE, None, None),
                step(2, TOOL, DONE, Some(101), Some(101)),
            ],
            vec![],
            vec![],
        ),
        (
            "a step without any time after the open is skipped",
            vec![
                step(1, PROMPT, DONE, Some(100), None),
                step(2, TOOL, DONE, None, None),
            ],
            vec![],
            vec![TurnEvent::Open(at(100))],
        ),
    ];
    for (name, steps, calls, expected) in rows {
        assert_eq!(events::turn_events(&steps, &calls), expected, "{name}");
    }
}

#[test]
fn a_call_without_its_model_borrows_one_or_none() {
    let rows: [ModelRow; 5] = [
        (
            "own model wins over the label",
            vec![
                call(1, &[], Some("a"), Some("Flash")),
                call(2, &[], Some("b"), Some("Flash")),
            ],
            vec![Some("a"), Some("b")],
        ),
        (
            "missing model takes the last model seen with its label",
            vec![
                call(1, &[], Some("x"), Some("Flash")),
                call(2, &[], Some("y"), Some("Flash")),
                call(3, &[], None, Some("Flash")),
            ],
            vec![Some("x"), Some("y"), Some("y")],
        ),
        (
            "no label and one model in the conversation takes that model",
            vec![call(1, &[], Some("only"), None), call(2, &[], None, None)],
            vec![Some("only"), Some("only")],
        ),
        (
            "no label and two models leaves the call unresolved",
            vec![
                call(1, &[], Some("a"), None),
                call(2, &[], Some("b"), None),
                call(3, &[], None, None),
            ],
            vec![Some("a"), Some("b"), None],
        ),
        (
            "unknown label falls back to the conversation's only model",
            vec![
                call(1, &[], Some("m"), Some("Pro")),
                call(2, &[], None, Some("Flash")),
            ],
            vec![Some("m"), Some("m")],
        ),
    ];
    for (name, calls, expected) in rows {
        let resolved = models::resolve(&calls);
        let resolved: Vec<Option<&str>> = resolved.iter().map(|model| model.as_deref()).collect();
        assert_eq!(resolved, expected, "{name}");
    }
}

#[test]
fn an_answer_takes_its_times_and_is_skipped_without_one() {
    let rows: [AnswerRow; 4] = [
        (
            "finished time is the answer time",
            vec![step(2, ANSWER, DONE, Some(101), Some(105))],
            vec![call(7, &[2], Some("m"), None)],
            vec![("conv:7".to_string(), 105, Some(101), Some(105))],
        ),
        (
            "created time is the answer time when not finished",
            vec![step(2, ANSWER, RUNNING, Some(101), None)],
            vec![call(7, &[2], Some("m"), None)],
            vec![("conv:7".to_string(), 101, Some(101), None)],
        ),
        (
            "answer step without any time is left for a later read",
            vec![step(2, ANSWER, DONE, None, None)],
            vec![call(7, &[2], Some("m"), None)],
            vec![],
        ),
        (
            "call naming a step that is not an answer is skipped",
            vec![step(2, TOOL, DONE, Some(101), Some(105))],
            vec![call(7, &[2], Some("m"), None)],
            vec![],
        ),
    ];
    for (name, steps, calls, expected) in rows {
        let models = models::resolve(&calls);
        let answers = events::answers("conv", &steps, &calls, &models);
        let got: Vec<AnswerKey> = answers
            .events
            .iter()
            .map(|event| match event {
                SessionEvent::Answer(AnswerRecord {
                    key,
                    at,
                    started,
                    completed,
                    ..
                }) => (
                    key.clone(),
                    at.timestamp(),
                    started.map(|time| time.timestamp()),
                    completed.map(|time| time.timestamp()),
                ),
                other => panic!("not an answer: {other:?}"),
            })
            .collect();
        assert_eq!(got, expected, "{name}");
    }
}

#[test]
fn an_answer_without_a_model_is_skipped_with_one_warning() {
    let steps = vec![step(2, ANSWER, DONE, Some(101), Some(105))];
    let calls = vec![call(7, &[2], None, None)];
    let models = models::resolve(&calls);
    let answers = events::answers("conv", &steps, &calls, &models);
    assert!(answers.events.is_empty());
    assert_eq!(
        answers.warnings,
        vec!["antigravity: model unknown for call 7 in conversation conv, row skipped".to_string()]
    );
}

#[test]
fn call_usage_maps_input_output_cache_write_and_cache_read() {
    let data = call_data(CallSpec {
        steps: &[2],
        model: Some("m"),
        label: None,
        usage: Some([1000, 200, 30, 4000]),
    });
    let decoded = decode::call(&CallRow {
        idx: 9,
        data: Some(data),
    })
    .unwrap();
    assert_eq!(
        decoded.usage,
        TokenUsage {
            input: 1000,
            output: 200,
            cache_read: 4000,
            cache_write_5m: 30,
            cache_write_1h: 0,
        }
    );
}

#[test]
fn a_call_without_usage_counts_zero_tokens() {
    let data = call_data(CallSpec {
        steps: &[2],
        model: Some("m"),
        label: None,
        usage: None,
    });
    let decoded = decode::call(&CallRow {
        idx: 9,
        data: Some(data),
    })
    .unwrap();
    assert_eq!(decoded.usage, TokenUsage::default());
}

#[test]
fn workspace_uri_becomes_a_plain_path() {
    let rows: [(&str, Option<&str>); 4] = [
        ("file:///Users/me/my%20app", Some("/Users/me/my app")),
        ("file:///c%3A/Users/me/app", Some("c:/Users/me/app")),
        ("https://example.com/app", None),
        ("file:///bad%zz", None),
    ];
    for (uri, expected) in rows {
        let cwd = workspace::cwd(&workspace_data(uri)).unwrap();
        assert_eq!(cwd.as_deref(), expected, "{uri}");
    }
}

#[test]
fn a_database_without_steps_or_calls_loads_nothing() {
    let root = TempRoot::new("no-tables");
    let db = root.path().join("empty.db");
    let connection = rusqlite::Connection::open(&db).unwrap();
    connection
        .execute_batch("create table gen_metadata (idx integer primary key, data blob);")
        .unwrap();
    drop(connection);
    assert!(load(&db, "empty").unwrap().is_none());
}

#[test]
fn a_conversation_loads_its_answers_model_cwd_and_turn() {
    let root = TempRoot::new("load-happy");
    let db = root.path().join("conv.db");
    DbFixture::default()
        .step(1, PROMPT, DONE, step_metadata(Some(100), None))
        .step(2, ANSWER, DONE, step_metadata(Some(101), Some(105)))
        .call(
            2,
            call_data(CallSpec {
                steps: &[2],
                model: Some("gemini-3.8-flash"),
                label: None,
                usage: Some([18968, 318, 0, 16289]),
            }),
        )
        .workspace(workspace_data("file:///Users/me/app"))
        .write(&db, false);
    let loaded = load(&db, "conv").unwrap().unwrap();
    assert!(loaded.warnings.is_empty());
    assert_eq!(loaded.session.id(), "conv");
    assert_eq!(loaded.session.name(), "app");
    assert_eq!(loaded.session.model(), Some("gemini-3.8-flash"));
    let usages: Vec<TokenUsage> = loaded.session.usages().copied().collect();
    assert_eq!(
        usages,
        vec![TokenUsage {
            input: 18968,
            output: 318,
            cache_read: 16289,
            cache_write_5m: 0,
            cache_write_1h: 0,
        }]
    );
}

#[test]
fn a_broken_row_is_one_warning_and_the_other_rows_still_count() {
    let root = TempRoot::new("load-broken");
    let db = root.path().join("conv.db");
    DbFixture::default()
        .step(1, PROMPT, DONE, step_metadata(Some(100), None))
        .step(2, ANSWER, DONE, step_metadata(Some(101), Some(105)))
        .call(
            2,
            call_data(CallSpec {
                steps: &[2],
                model: Some("m"),
                label: None,
                usage: None,
            }),
        )
        .call(3, vec![0x0b])
        .write(&db, false);
    let loaded = load(&db, "conv").unwrap().unwrap();
    assert_eq!(loaded.session.message_count(), 1);
    assert_eq!(loaded.warnings.len(), 1);
    assert!(
        loaded.warnings[0].contains("call 3"),
        "{:?}",
        loaded.warnings
    );
}

#[test]
fn a_step_clock_decodes_seconds_and_nanos() {
    let bytes = ProtoWriter::default()
        .message(1, clock(1_800_000_000, 500))
        .finish();
    let row = super::sql::StepRow {
        idx: 1,
        kind: PROMPT,
        status: DONE,
        metadata: Some(bytes),
    };
    let decoded = decode::step(&row).unwrap();
    assert_eq!(
        decoded.times.created,
        Some(Utc.timestamp_opt(1_800_000_000, 500).unwrap())
    );
    assert_eq!(decoded.times.finished, None);
}
