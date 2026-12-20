use super::*;
use std::collections::BTreeMap;

struct Case {
    id: &'static str,
    data: Option<String>,
    answer: Option<OpenCodeAnswer>,
}

fn json(text: &str) -> String {
    text.replace("CREATED", &base().to_string())
        .replace("DONE", &(base() + 3_000).to_string())
}

fn done() -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(base() + 3_000)
}

fn tokens(input: u64, output: u64, cache_read: u64, cache_write: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m: cache_write,
        cache_write_1h: 0,
    }
}

fn no_tokens() -> TokenUsage {
    tokens(0, 0, 0, 0)
}

fn good(
    id: &'static str,
    data: &str,
    model: &str,
    usage: TokenUsage,
    cost: f64,
    completed: Option<DateTime<Utc>>,
    aborted: bool,
) -> Case {
    Case {
        id,
        data: Some(json(data)),
        answer: Some(OpenCodeAnswer {
            session_id: "s1".to_string(),
            message_id: id.to_string(),
            at: DateTime::from_timestamp_millis(base()).expect("valid instant"),
            completed,
            model: model.to_string(),
            usage,
            reported_cost: cost,
            aborted,
        }),
    }
}

fn unread(id: &'static str, data: Option<&str>) -> Case {
    Case {
        id,
        data: data.map(json),
        answer: None,
    }
}

fn cases() -> Vec<Case> {
    vec![
        good(
            "full",
            r#"{"time":{"created":CREATED,"completed":DONE},"model":{"id":"m1","providerID":"p"},"tokens":{"input":1,"output":2,"reasoning":3,"cache":{"read":4,"write":5}},"cost":0.5,"error":{"type":"aborted"}}"#,
            "p/m1",
            tokens(1, 5, 4, 5),
            0.5,
            done(),
            true,
        ),
        good(
            "no_provider",
            r#"{"time":{"created":CREATED},"model":{"id":"m2"}}"#,
            "m2",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "empty_provider",
            r#"{"time":{"created":CREATED},"model":{"id":"m3","providerID":""}}"#,
            "m3",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "numeric_provider",
            r#"{"time":{"created":CREATED},"model":{"id":"m4","providerID":7}}"#,
            "m4",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "tokens_not_object",
            r#"{"time":{"created":CREATED},"model":{"id":"m5"},"tokens":[1,2]}"#,
            "m5",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "bad_token_types_are_zero",
            r#"{"time":{"created":CREATED},"model":{"id":"m6"},"tokens":{"input":-5,"output":1.5,"reasoning":"9","cache":{"read":true,"write":-1}}}"#,
            "m6",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "cache_not_object",
            r#"{"time":{"created":CREATED},"model":{"id":"m7"},"tokens":{"input":3,"cache":"x"}}"#,
            "m7",
            tokens(3, 0, 0, 0),
            0.0,
            None,
            false,
        ),
        good(
            "token_count_beyond_i64_stays_exact",
            r#"{"time":{"created":CREATED},"model":{"id":"m8"},"tokens":{"input":18446744073709551615}}"#,
            "m8",
            tokens(u64::MAX, 0, 0, 0),
            0.0,
            None,
            false,
        ),
        good(
            "cost_negative_is_zero",
            r#"{"time":{"created":CREATED},"model":{"id":"m9"},"cost":-1}"#,
            "m9",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "cost_text_is_zero",
            r#"{"time":{"created":CREATED},"model":{"id":"m10"},"cost":"0.5"}"#,
            "m10",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "cost_integer_counts",
            r#"{"time":{"created":CREATED},"model":{"id":"m11"},"cost":2}"#,
            "m11",
            no_tokens(),
            2.0,
            None,
            false,
        ),
        good(
            "cost_boolean_is_zero",
            r#"{"time":{"created":CREATED},"model":{"id":"m12"},"cost":true}"#,
            "m12",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "completed_float_is_none",
            r#"{"time":{"created":CREATED,"completed":1.5},"model":{"id":"m13"}}"#,
            "m13",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "completed_text_is_none",
            r#"{"time":{"created":CREATED,"completed":"DONE"},"model":{"id":"m14"}}"#,
            "m14",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "aborted_other_error_type",
            r#"{"time":{"created":CREATED},"model":{"id":"m15"},"error":{"type":"provider.invalid-output"}}"#,
            "m15",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "aborted_text_error_is_not_aborted",
            r#"{"time":{"created":CREATED},"model":{"id":"m16"},"error":"aborted"}"#,
            "m16",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        good(
            "duplicate_time_key_last_wins",
            r#"{"time":[1],"time":{"created":CREATED},"model":{"id":"m17"}}"#,
            "m17",
            no_tokens(),
            0.0,
            None,
            false,
        ),
        unread(
            "duplicate_time_key_ends_unread",
            Some(r#"{"time":{"created":CREATED},"time":[1],"model":{"id":"x6"}}"#),
        ),
        unread(
            "created_float",
            Some(r#"{"time":{"created":1.5},"model":{"id":"x1"}}"#),
        ),
        unread(
            "created_text",
            Some(r#"{"time":{"created":"CREATED"},"model":{"id":"x2"}}"#),
        ),
        unread(
            "created_out_of_range",
            Some(r#"{"time":{"created":9223372036854775807},"model":{"id":"x3"}}"#),
        ),
        unread(
            "time_not_object",
            Some(r#"{"time":[CREATED],"model":{"id":"x4"}}"#),
        ),
        unread(
            "model_not_object",
            Some(r#"{"time":{"created":CREATED},"model":"x5"}"#),
        ),
        unread("model_missing", Some(r#"{"time":{"created":CREATED}}"#)),
        unread(
            "model_id_missing",
            Some(r#"{"time":{"created":CREATED},"model":{"providerID":"p"}}"#),
        ),
        unread(
            "model_id_empty",
            Some(r#"{"time":{"created":CREATED},"model":{"id":""}}"#),
        ),
        unread(
            "model_id_number",
            Some(r#"{"time":{"created":CREATED},"model":{"id":5}}"#),
        ),
        unread("top_level_array", Some("[1,2]")),
        unread("malformed_json", Some(r#"{"time":"#)),
        unread("null_data", None),
    ]
}

fn insert_row(db: &Connection, id: &str, data: Option<&str>) {
    db.execute(
        "insert into session_message (id, session_id, type, time_created, time_updated, data)
         values (?1, 's1', 'assistant', ?2, ?2, ?3)",
        params![id, base(), data],
    )
    .expect("the answer row inserts");
}

#[test]
fn every_answer_rule_reads_the_same_next_to_bad_rows() {
    let dir = TempDir::new("answer-fields");
    let db = dir.db("opencode");
    let connection = create_fixture_db(&db, false);
    let mut expected = BTreeMap::new();
    for case in cases() {
        insert_row(&connection, case.id, case.data.as_deref());
        if let Some(answer) = case.answer {
            expected.insert(case.id.to_string(), answer);
        }
    }
    drop(connection);

    let rows = OpenCodeReader::new(db.clone(), since())
        .read_since(since())
        .expect("the week read succeeds");
    let actual: BTreeMap<String, OpenCodeAnswer> = rows
        .answers
        .into_iter()
        .map(|answer| (answer.message_id.clone(), answer))
        .collect();
    assert_eq!(actual, expected);
}
