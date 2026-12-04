use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const ALPHA: &str = concat!(
    r#"{"type":"custom-title","customTitle":"Alpha","sessionId":"aaaa1111"}"#,
    "\n",
    r#"{"type":"user","timestamp":"2026-11-25T06:05:00.000Z","cwd":"J:\\proj\\demo","sessionId":"aaaa1111","message":{"role":"user","content":"Start"}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-25T06:05:10.000Z","cwd":"J:\\proj\\demo","requestId":"req_a1","message":{"id":"msg_a1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":1000000,"output_tokens":0}}}"#,
    "\n",
);

const ALPHA_SUBAGENT: &str = concat!(
    r#"{"type":"assistant","timestamp":"2026-11-25T06:12:00.000Z","requestId":"req_x1","message":{"id":"msg_x1","model":"claude-haiku-5-5","stop_reason":"end_turn","usage":{"input_tokens":0,"output_tokens":1000000}}}"#,
    "\n",
);

const BETA: &str = concat!(
    r#"{"type":"user","timestamp":"2026-11-25T06:00:00.000Z","cwd":"J:\\proj\\beta","message":{"role":"user","content":"Hi"}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-25T06:01:00.000Z","cwd":"J:\\proj\\beta","requestId":"req_b1","message":{"id":"msg_b1","model":"claude-sonnet-5-5","stop_reason":"end_turn","usage":{"input_tokens":0,"output_tokens":100000}}}"#,
    "\n",
);

const GAMMA: &str = concat!(
    r#"{"type":"user","timestamp":"2026-11-23T12:00:00.000Z","cwd":"J:\\proj\\gamma","message":{"role":"user","content":"Mon"}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-23T12:00:30.000Z","requestId":"req_c1","message":{"id":"msg_c1","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":0,"output_tokens":100000}}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-23T12:01:00.000Z","requestId":"req_c2","message":{"id":"msg_c2","model":"qwen3.8-flash-next","stop_reason":"end_turn","usage":{"input_tokens":5,"output_tokens":5}}}"#,
    "\n",
);

const DELTA: &str = concat!(
    r#"{"type":"user","timestamp":"2026-11-19T12:00:00.000Z","cwd":"J:\\proj\\delta","message":{"role":"user","content":"Old"}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-19T12:00:30.000Z","requestId":"req_d1","message":{"id":"msg_d1","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":0,"output_tokens":100000}}}"#,
    "\n",
);

const EPS: &str = concat!(
    r#"{"type":"user","timestamp":"2026-11-25T06:10:00.000Z","cwd":"J:\\proj\\eps","message":{"role":"user","content":"Hidden"}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-25T06:10:30.000Z","requestId":"req_e1","message":{"id":"msg_e1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":2000000,"output_tokens":0}}}"#,
    "\n",
);

const SCRATCH: &str = concat!(
    r#"{"type":"user","timestamp":"2026-11-25T06:11:00.000Z","cwd":"C:\\x","message":{"role":"user","content":"Scratch"}}"#,
    "\n",
    r#"{"type":"assistant","timestamp":"2026-11-25T06:11:30.000Z","requestId":"req_f1","message":{"id":"msg_f1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":1000000,"output_tokens":0}}}"#,
    "\n",
);

const DEFAULT_OUTPUT: &str = concat!(
    "collapsed running claude count=1 total=$4.50\n",
    "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
    "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
    "hidden 0\n",
    "ring -\n",
    "tps - window=60s combined=-\n",
    "today $9.50\n",
    "week $11.50\n",
    "month $13.50\n",
    "models opus=$10.00,sonnet=$1.00,haiku=$0.50\n",
    "agents Claude=$11.50\n",
    "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
    "agent_tokens Claude=3.2M\n",
    "unpriced qwen3.8-flash-next\n",
    "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
);

const EMPTY_OUTPUT: &str = concat!(
    "collapsed idle today=$0.00\n",
    "hidden 0\n",
    "ring -\n",
    "tps - window=60s combined=-\n",
    "today $0.00\n",
    "week $0.00\n",
    "month $0.00\n",
    "models -\n",
    "agents -\n",
    "model_tokens -\n",
    "agent_tokens -\n",
    "unpriced -\n",
    "seen -\n",
);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root =
            std::env::temp_dir().join(format!("magic-island-dump-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Fixture { root }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn write_all_logs(&self) {
        self.write("J--proj-demo/aaaa1111.jsonl", ALPHA);
        self.write(
            "J--proj-demo/aaaa1111/subagents/agent-x.jsonl",
            ALPHA_SUBAGENT,
        );
        self.write("J--proj-demo/bbbb2222.jsonl", BETA);
        self.write("J--proj-demo/cccc3333.jsonl", GAMMA);
        self.write("J--proj-demo/dddd4444.jsonl", DELTA);
        self.write("C--x-t3code-claude-title-y/ffff6666.jsonl", SCRATCH);
        let eps = self.write("J--proj-demo/eeee5555.jsonl", EPS);
        self.set_mtime(&eps, "2026-11-19T12:00:00Z");
    }

    fn set_mtime(&self, path: &Path, instant: &str) {
        let seconds = chrono::DateTime::parse_from_rfc3339(instant)
            .expect("valid instant")
            .timestamp();
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds as u64))
            .unwrap();
    }

    fn dump(&self, logs_dir: &Path, settings: &Path) -> (String, String, Option<i32>) {
        self.dump_with(logs_dir, settings, &["--no-limits"])
    }

    fn dump_with(
        &self,
        logs_dir: &Path,
        settings: &Path,
        extra: &[&str],
    ) -> (String, String, Option<i32>) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_magic-island"));
        command
            .args(["--dump-snapshot", "--logs-dir"])
            .arg(logs_dir)
            .arg("--settings")
            .arg(settings)
            .args(["--now", "2026-11-25T06:20:00Z"])
            .args(extra);
        let output = command.output().expect("the binary runs");
        (
            String::from_utf8(output.stdout).expect("stdout is utf-8"),
            String::from_utf8(output.stderr).expect("stderr is utf-8"),
            output.status.code(),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn default_logs(root: &Path) -> PathBuf {
    root.to_path_buf()
}

fn missing_logs(root: &Path) -> PathBuf {
    root.join("nope")
}

#[test]
fn default_settings() {
    let fixture = Fixture::new("default");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");

    let (stdout, stderr, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(stdout, DEFAULT_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("cold scan: 6 files, "), "{stderr}");
    assert!(!settings.exists(), "settings file must not be created");
}

#[test]
fn empty_filters_show_scratch_folder() {
    let fixture = Fixture::new("empty-filters");
    fixture.write_all_logs();
    let settings = fixture.write("settings.toml", "session_filters = []\n");

    let (stdout, _, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=2 total=$8.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row claude running since=2026-11-25T06:11:00Z last=2026-11-25T06:11:30Z cost=$4.00 model=opus name=x\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
            "hidden 0\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $9.50\n",
            "week $11.50\n",
            "month $13.50\n",
            "models opus=$10.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50\n",
            "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M\n",
            "unpriced qwen3.8-flash-next\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}

#[test]
fn price_overrides_apply() {
    let fixture = Fixture::new("overrides");
    fixture.write_all_logs();
    let settings = fixture.write(
        "settings.toml",
        "[prices.claude-sonnet-5-5]\noutput = 20.0\n\n[prices.\"qwen3.8-flash-next\"]\noutput = 0.0\n",
    );

    let (stdout, _, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=1 total=$4.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$2.00 model=sonnet name=beta\n",
            "hidden 0\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $10.50\n",
            "week $12.50\n",
            "month $14.50\n",
            "models opus=$10.00,sonnet=$2.00,haiku=$0.50\n",
            "agents Claude=$12.50\n",
            "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M\n",
            "unpriced -\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}

#[test]
fn invalid_settings_fall_back_to_defaults() {
    let fixture = Fixture::new("invalid-settings");
    fixture.write_all_logs();
    let settings = fixture.write("settings.toml", "position = 5\n");

    let (stdout, stderr, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(stdout, DEFAULT_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("using defaults"), "{stderr}");
    assert!(
        stderr.contains(&settings.display().to_string()),
        "stderr must name the settings path: {stderr}"
    );
}

#[test]
fn missing_logs_folder() {
    let fixture = Fixture::new("missing-logs");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");

    let (stdout, stderr, code) = fixture.dump(&missing_logs(&fixture.root), &settings);

    assert_eq!(stdout, EMPTY_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("cold scan: 0 files"), "{stderr}");
}

#[test]
fn unknown_flag_fails() {
    let output = Command::new(env!("CARGO_BIN_EXE_magic-island"))
        .args(["--dump-snapshot", "--bogus"])
        .output()
        .expect("the binary runs");
    assert!(
        !output.status.success(),
        "an unknown flag must exit non-zero"
    );
}

#[test]
fn fake_limits_show_bars_and_ring() {
    let fixture = Fixture::new("fake-limits");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");
    let usage = fixture.write(
        "usage.json",
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"u1","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":60,"resets_at":"2026-11-25T08:50:00+00:00"},"seven_day":{"utilization":20,"resets_at":"2026-11-28T06:20:00+00:00"},"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":[{"display_name":"Fable","utilization":0,"resets_at":"2026-11-28T06:20:00+00:00"}]}}}}"#,
    );
    let usage_path = usage.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=1 total=$4.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
            "hidden 0\n",
            "bar five-hour remaining=40.0 time_left=50.0 pace=ahead resets=2026-11-25T08:50:00Z\n",
            "bar seven-day remaining=80.0 time_left=42.9 pace=under resets=2026-11-28T06:20:00Z\n",
            "ring outer=five-hour used=60.0 inner=seven-day used=20.0\n",
            "tps - window=60s combined=-\n",
            "today $9.50\n",
            "week $11.50\n",
            "month $13.50\n",
            "models opus=$10.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50\n",
            "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M\n",
            "unpriced qwen3.8-flash-next\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}

#[test]
fn fake_limits_off_mode_prints_no_ring_line() {
    let fixture = Fixture::new("fake-limits-off");
    fixture.write_all_logs();
    let settings = fixture.write("ring_off.toml", "limit_ring = \"off\"\n");
    let usage = fixture.write(
        "usage.json",
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"u1","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":60,"resets_at":"2026-11-25T08:50:00+00:00"},"seven_day":{"utilization":20,"resets_at":"2026-11-28T06:20:00+00:00"},"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":[]}}}}"#,
    );
    let usage_path = usage.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(code, Some(0));
    assert!(stdout.contains("ring -\n"), "{stdout}");
    assert!(!stdout.contains("outer="), "{stdout}");
}

#[test]
fn fake_limits_single_mode_prints_only_its_own_line() {
    let fixture = Fixture::new("fake-limits-five-hour");
    fixture.write_all_logs();
    let settings = fixture.write("ring_five.toml", "limit_ring = \"five_hour\"\n");
    let usage = fixture.write(
        "usage.json",
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"u1","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":60,"resets_at":"2026-11-25T08:50:00+00:00"},"seven_day":{"utilization":20,"resets_at":"2026-11-28T06:20:00+00:00"},"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":[]}}}}"#,
    );
    let usage_path = usage.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(code, Some(0));
    assert!(stdout.contains("ring five-hour used=60.0\n"), "{stdout}");
    assert!(!stdout.contains("seven-day used"), "{stdout}");
    assert!(!stdout.contains("outer="), "{stdout}");
}

#[test]
fn fake_limits_bad_file_shows_no_limits() {
    let fixture = Fixture::new("fake-limits-bad");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");
    let usage = fixture.write("usage.json", "not json");
    let usage_path = usage.display().to_string();

    let (stdout, stderr, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(stdout, DEFAULT_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("limits: "), "{stderr}");
}

#[test]
fn no_limits_and_fake_limits_together_fail() {
    let output = Command::new(env!("CARGO_BIN_EXE_magic-island"))
        .args([
            "--dump-snapshot",
            "--no-limits",
            "--fake-limits",
            "D:\\u.json",
        ])
        .output()
        .expect("the binary runs");
    assert!(
        !output.status.success(),
        "conflicting flags must exit non-zero"
    );
}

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
            "hidden 0\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $13.50\n",
            "week $15.50\n",
            "month $17.50\n",
            "models opus=$14.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50,OpenCode=$4.00\n",
            "model_tokens opus=3.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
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
            "hidden 0\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $13.50\n",
            "week $15.50\n",
            "month $17.50\n",
            "models opus=$14.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50,OpenCode=$4.00\n",
            "model_tokens opus=3.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M,OpenCode=1.0M\n",
            "unpriced qwen3.8-flash-next\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}

#[test]
fn the_dump_backfills_a_missing_day_and_shows_the_month() {
    let fixture = Fixture::new("month-backfill");
    let today = chrono::Local::now().date_naive();
    let then = today
        .checked_sub_signed(chrono::TimeDelta::days(10))
        .expect("the test date is inside the chrono range");
    let day = then.format("%Y-%m-%d").to_string();
    let log = format!(
        concat!(
            "{{\"type\":\"user\",\"timestamp\":\"{day}T10:00:00.000Z\",\"cwd\":\"J:\\\\proj\\\\old\",\"message\":{{\"role\":\"user\",\"content\":\"Old\"}}}}\n",
            "{{\"type\":\"assistant\",\"timestamp\":\"{day}T10:01:00.000Z\",\"requestId\":\"req_o1\",\"message\":{{\"id\":\"msg_o1\",\"model\":\"claude-opus-5-5\",\"stop_reason\":\"end_turn\",\"usage\":{{\"input_tokens\":1000000,\"output_tokens\":0}}}}}}\n"
        ),
        day = day
    );
    let old = fixture.write("J--proj-old/oooo9999.jsonl", &log);
    fixture.set_mtime(&old, &format!("{day}T10:01:00Z"));
    let settings = fixture.write("settings.toml", "session_filters = [\"**/*.jsonl\"]\n");

    let now = format!("{}T21:00:00Z", today.format("%Y-%m-%d"));
    let now_utc = chrono::DateTime::parse_from_rfc3339(&now)
        .expect("valid timestamp")
        .with_timezone(&chrono::Utc);
    let ledger_path = fixture.root.join("ledger\\days.json");
    fs::create_dir_all(ledger_path.parent().unwrap()).unwrap();
    fs::write(&ledger_path, preseeded_ledger_json(now_utc, then)).unwrap();

    let (stdout, _stderr, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &[
            "--no-limits",
            "--now",
            &now,
            "--ledger",
            ledger_path.to_str().unwrap(),
        ],
    );

    assert_eq!(code, Some(0), "{_stderr}");
    assert!(stdout.contains("week $0.00\n"), "{stdout}");
    assert!(stdout.contains("month $4.00\n"), "{stdout}");

    let written = fs::read_to_string(&ledger_path).expect("the dump persists the ledger");
    let reloaded = magic_island_core::ledger::Ledger::from_json(&written).expect("it parses");
    assert!(reloaded.contains_day(then, &chrono::Local));
}

fn preseeded_ledger_json(now: chrono::DateTime<chrono::Utc>, skip: chrono::NaiveDate) -> String {
    use magic_island_core::ledger::{Ledger, LedgerDay, day_bounds};
    use magic_island_core::pricing::PriceTable;

    let prices = PriceTable::embedded();
    let mut ledger = Ledger::new(prices.tiers(), vec!["**/*.jsonl".to_string()]);
    let week_start_day = magic_island_core::island::week_start(now, &chrono::Local)
        .with_timezone(&chrono::Local)
        .date_naive();
    let mut date = now
        .with_timezone(&chrono::Local)
        .date_naive()
        .checked_sub_signed(chrono::TimeDelta::days(29))
        .expect("the test window is inside the chrono range");
    while date < week_start_day {
        if date != skip {
            let (start, end) = day_bounds(date, &chrono::Local);
            ledger.insert(
                date,
                LedgerDay {
                    start,
                    end,
                    rows: vec![],
                    claude_absent: false,
                },
            );
        }
        date = date
            .checked_add_signed(chrono::TimeDelta::days(1))
            .expect("the test window is inside the chrono range");
    }
    ledger.to_json()
}
