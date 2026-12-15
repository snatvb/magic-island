use super::*;
use std::fs;

mod classify;
mod forget;
mod ingest;
mod ownership;
mod subagent_meta;
mod take_session;

const PROMPT: &str = r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":"Fix the build"}}"#;
const TOOL_USE: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":20},"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{}}]}}"#;
const END_TURN: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:09.000Z","requestId":"req_2","message":{"id":"msg_2","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":5,"output_tokens":7}}}"#;
const SUB_ASSISTANT: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:07.000Z","requestId":"req_3","message":{"id":"msg_9","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":2,"output_tokens":3}}}"#;
const SUB_NUMBERED: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:07.000Z","requestId":"req_3","message":{"id":"msg_{}","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":2,"output_tokens":3}}}"#;
const BROKEN: &str = r#"{"type":"#;
const TITLE_FILTER: &str = "-t3code-claude-title-";
const EXPENSIVE: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":1000000,"output_tokens":0}}}"#;
const EXPENSIVE_REQ2: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"req_2","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":1000000,"output_tokens":0}}}"#;
const FOREIGN: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":0,"output_tokens":0}}}"#;

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(name: &str) -> TempRoot {
        let path =
            std::env::temp_dir().join(format!("magic-island-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempRoot { path }
    }

    fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    fn append(&self, relative: &str, content: &str) {
        let path = self.path.join(relative);
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn joined(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn at(second: u32) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339(format!("2026-11-30T10:00:{second:02}.000Z").as_str())
        .expect("valid timestamp")
        .with_timezone(&chrono::Utc)
}

fn classify(root: &Path, relative: &str, filters: &[&str]) -> LogFile {
    classify_path(
        root,
        &root.join(relative),
        &filters.iter().map(|f| f.to_string()).collect::<Vec<_>>(),
    )
}

fn main_session<'a>(store: &'a SessionStore, id: &str) -> &'a Session {
    store
        .sessions()
        .find(|session| session.id() == id)
        .expect("session present")
}

fn ingest(store: &mut SessionStore, path: &Path) -> bool {
    store.ingest(path).unwrap()
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
}

fn total_cost(store: &SessionStore) -> f64 {
    let prices = magic_island_pricing::PriceTable::embedded();
    store
        .sessions()
        .map(|session| session.cost_total(&prices))
        .sum()
}
