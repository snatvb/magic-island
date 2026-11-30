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
    "today $5.50\n",
    "week $7.50\n",
    "unpriced qwen3.8-flash-next\n",
    "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
);

const EMPTY_OUTPUT: &str = concat!(
    "collapsed idle today=$0.00\n",
    "hidden 0\n",
    "ring -\n",
    "today $0.00\n",
    "week $0.00\n",
    "unpriced -\n",
    "seen -\n",
);

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root =
            std::env::temp_dir().join(format!("agent-island-dump-{name}-{}", std::process::id()));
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
        self.write("C--x--t3-scratch-y/ffff6666.jsonl", SCRATCH);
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
        let output = Command::new(env!("CARGO_BIN_EXE_agent-island"))
            .args(["--dump-snapshot", "--logs-dir"])
            .arg(logs_dir)
            .arg("--settings")
            .arg(settings)
            .args(["--now", "2026-11-25T06:20:00Z"])
            .output()
            .expect("the binary runs");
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
            "today $9.50\n",
            "week $11.50\n",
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
            "today $6.50\n",
            "week $8.50\n",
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
    assert!(stderr.contains("logs folder not readable"), "{stderr}");
}

#[test]
fn unknown_flag_fails() {
    let output = Command::new(env!("CARGO_BIN_EXE_agent-island"))
        .args(["--dump-snapshot", "--bogus"])
        .output()
        .expect("the binary runs");
    assert!(
        !output.status.success(),
        "an unknown flag must exit non-zero"
    );
}
