
use rusqlite::{Connection, params};
use std::path::Path;

pub fn create_fixture_db(path: &Path, with_account: bool) -> Connection {
    let connection = Connection::open(path).expect("the fixture database opens");
    connection
            .execute_batch(
                "pragma journal_mode = wal;
                 create table session_v2 (
                     id text primary key,
                     parent_id text,
                     directory text,
                     title text,
                     time_busy integer,
                     time_idle integer,
                     time_updated integer,
                     cost real,
                     tokens_input integer,
                     tokens_output integer,
                     tokens_reasoning integer,
                     tokens_cache_read integer,
                     tokens_cache_write integer,
                     model text
                 );
                 create table session_message (
                     id text primary key,
                     session_id text,
                     type text,
                     time_created integer,
                     time_updated integer,
                     data text
                 );
                 create index session_message_time_created_idx on session_message (time_created);
                 create index session_message_session_time_created_id_idx on session_message (session_id, time_created, id);",
            )
            .expect("the fixture tables exist");
    if with_account {
        connection
            .execute_batch(
                "create table account (token text);
                     insert into account values ('a token the reader must never read');",
            )
            .expect("the token table exists");
    }
    connection
}

pub fn insert_session(db: &Connection, id: &str, busy: i64, idle: Option<i64>, updated: i64) {
    db.execute(
            "insert into session_v2 (id, parent_id, directory, title, time_busy, time_idle, time_updated)
             values (?1, null, 'J:\\proj\\demo', 'Fix the build', ?2, ?3, ?4)",
            params![id, busy, idle, updated],
        )
        .expect("the session row inserts");
}

pub struct FixtureTotals<'a> {
    pub cost: f64,
    pub input: i64,
    pub output: i64,
    pub reasoning: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub model: Option<&'a str>,
}

pub fn insert_session_with_totals(
    db: &Connection,
    id: &str,
    busy: i64,
    idle: Option<i64>,
    updated: i64,
    totals: &FixtureTotals<'_>,
) {
    db.execute(
            "insert into session_v2 (id, parent_id, directory, title, time_busy, time_idle, \
             time_updated, cost, tokens_input, tokens_output, tokens_reasoning, \
             tokens_cache_read, tokens_cache_write, model)
             values (?1, null, 'J:\\proj\\demo', 'Fix the build', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                busy,
                idle,
                updated,
                totals.cost,
                totals.input,
                totals.output,
                totals.reasoning,
                totals.cache_read,
                totals.cache_write,
                totals.model
            ],
        )
        .expect("the session row with totals inserts");
}

pub fn insert_answer(
    db: &Connection,
    id: &str,
    session_id: &str,
    kind: &str,
    created: i64,
    updated: i64,
    data: &str,
) {
    db.execute(
        "insert into session_message (id, session_id, type, time_created, time_updated, data)
             values (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, session_id, kind, created, updated, data],
    )
    .expect("the answer row inserts");
}

pub fn answer_data(
    created: i64,
    completed: Option<i64>,
    model: &str,
    input: u64,
    output: u64,
) -> String {
    match completed {
        Some(completed) => format!(
            r#"{{"time":{{"created":{created},"completed":{completed}}},"model":{{"id":"{model}","providerID":"claude"}},"tokens":{{"input":{input},"output":{output}}}}}"#
        ),
        None => format!(
            r#"{{"time":{{"created":{created}}},"model":{{"id":"{model}","providerID":"claude"}},"tokens":{{"input":{input},"output":{output}}}}}"#
        ),
    }
}
