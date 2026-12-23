use super::*;

fn opencode_fixture(name: &str) -> (Fixture, PathBuf) {
    let fixture = Fixture::new(name);
    fixture.write_all_logs();
    let db = fixture.root.join("opencode.db");
    let connection = rusqlite::Connection::open(&db).expect("the fixture opens");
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
             create table account (token text);
             insert into account values ('a token the dump must never read');
             insert into session_v2 (id, parent_id, directory, title, time_busy, time_idle, time_updated)
             values ('s1', null, 'J:\\proj\\demo', 'Fix the build',
                     1795586940000, 1795587060000, 1795587060000);
             insert into session_message (id, session_id, type, time_created, time_updated, data)
             values ('m1', 's1', 'assistant', 1795587000000, 1795587060000,
                     '{\"time\":{\"created\":1795587000000,\"completed\":1795587060000},\"model\":{\"id\":\"claude-opus-5-5\"},\"tokens\":{\"input\":1000000,\"output\":0}}');",
        )
        .expect("the fixture rows insert");
    drop(connection);
    (fixture, db)
}

#[test]
fn opencode_db_fixture_adds_its_session_to_the_dump() {
    let (fixture, db) = opencode_fixture("opencode-dump");
    let settings = fixture.root.join("none.toml");
    let db_path = db.display().to_string();

    let (stdout, stderr, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--no-limits", "--opencode-db", &db_path],
    );

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=1 total=$4.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row opencode idle since=- last=2026-11-25T06:11:00Z cost=$4.00 model=opus name=Fix the build\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $13.50\n",
            "week $15.50\n",
            "month $17.50\n",
            "models opus=$10.00,opus=$4.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50,OpenCode=$4.00\n",
            "model_tokens opus=2.1M,haiku=1.0M,opus=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M,OpenCode=1.0M\n",
            "unpriced qwen3.8-flash-next\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
    assert!(stderr.contains("opencode: 1 sessions"), "{stderr}");
}

#[test]
fn logs_dir_without_an_opencode_db_keeps_the_dump_claude_only() {
    let (fixture, db) = opencode_fixture("opencode-excluded");
    let settings = fixture.root.join("none.toml");
    assert!(db.exists());

    let (stdout, _, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(code, Some(0));
    assert_eq!(stdout, DEFAULT_OUTPUT);
}

fn t3_fixture(fixture: &Fixture) -> PathBuf {
    let db = fixture.root.join("statev2.sqlite");
    let connection = rusqlite::Connection::open(&db).expect("the fixture opens");
    connection
        .execute_batch(
            "create table orchestration_v2_projection_subagents (
                 thread_id text,
                 child_thread_id text,
                 provider text,
                 origin text,
                 updated_at text
             );
             create table orchestration_v2_projection_provider_threads (
                 thread_id text,
                 provider text,
                 driver text,
                 payload_json text
             );
             create table auth_sessions (secret text);
             insert into auth_sessions values ('a secret the dump must never read');
             insert into orchestration_v2_projection_provider_threads values
                 ('t-alpha', 'claudeAgent', 'claudeAgent', '{\"nativeThreadRef\":{\"nativeId\":\"aaaa1111\"}}'),
                 ('t-qwen', 'opencode', 'opencode', '{\"nativeThreadRef\":{\"nativeId\":\"s1\"}}');
             insert into orchestration_v2_projection_subagents values
                 ('t-alpha', 't-qwen', 'opencode', 'app_owned', '2026-11-25T06:09:00.000Z');",
        )
        .expect("the fixture rows insert");
    drop(connection);
    db
}

#[test]
fn a_t3_link_folds_the_opencode_child_into_its_claude_thread() {
    let (fixture, opencode) = opencode_fixture("t3-dump");
    let t3 = t3_fixture(&fixture);
    let settings = fixture.root.join("none.toml");
    let opencode_path = opencode.display().to_string();
    let t3_path = t3.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &[
            "--no-limits",
            "--opencode-db",
            &opencode_path,
            "--t3-db",
            &t3_path,
        ],
    );

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=1 total=$8.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$8.50 model=opus name=Alpha\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $13.50\n",
            "week $15.50\n",
            "month $17.50\n",
            "models opus=$10.00,opus=$4.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50,OpenCode=$4.00\n",
            "model_tokens opus=2.1M,haiku=1.0M,opus=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M,OpenCode=1.0M\n",
            "unpriced qwen3.8-flash-next\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}
