use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::claude::record::parse_line;
use crate::session::{Provider, Session, Stream};
use crate::tail::{LineTail, TailStatus};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogFile {
    Session { session_id: String, stream: Stream },
    Filtered,
    NotALog,
}

pub fn classify_path(root: &Path, path: &Path, filters: &[String]) -> LogFile {
    let Ok(relative) = path.strip_prefix(root) else {
        return LogFile::NotALog;
    };
    let mut parts: Vec<&OsStr> = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part),
            _ => return LogFile::NotALog,
        }
    }
    let Some(slug) = parts.first() else {
        return LogFile::NotALog;
    };
    if filters
        .iter()
        .any(|filter| !filter.is_empty() && slug.to_string_lossy().contains(filter.as_str()))
    {
        return LogFile::Filtered;
    }
    match parts.as_slice() {
        [_, file] => match jsonl_stem(file) {
            Some(session_id) => LogFile::Session {
                session_id,
                stream: Stream::Main,
            },
            None => LogFile::NotALog,
        },
        [_, session_id, subagents, file] if subagents == &OsStr::new("subagents") => {
            match jsonl_stem(file) {
                Some(agent) => LogFile::Session {
                    session_id: session_id.to_string_lossy().into_owned(),
                    stream: Stream::Subagent(agent),
                },
                None => LogFile::NotALog,
            }
        }
        _ => LogFile::NotALog,
    }
}

fn jsonl_stem(name: &OsStr) -> Option<String> {
    let file = Path::new(name);
    if file.extension()? != OsStr::new("jsonl") {
        return None;
    }
    Some(file.file_stem()?.to_string_lossy().into_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct IngestStats {
    pub lines: u64,
    pub skipped_lines: u64,
}

struct TrackedFile {
    session_id: String,
    stream: Stream,
    tail: LineTail,
    needs_reset: bool,
}

pub struct SessionStore {
    root: PathBuf,
    filters: Vec<String>,
    sessions: HashMap<String, Session>,
    files: HashMap<PathBuf, TrackedFile>,
    stats: IngestStats,
}

impl SessionStore {
    pub fn new(root: PathBuf, filters: Vec<String>) -> SessionStore {
        SessionStore {
            root,
            filters,
            sessions: HashMap::new(),
            files: HashMap::new(),
            stats: IngestStats::default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn ingest(&mut self, path: &Path) -> io::Result<bool> {
        let (session_id, stream) = match classify_path(&self.root, path, &self.filters) {
            LogFile::Session { session_id, stream } => (session_id, stream),
            LogFile::Filtered | LogFile::NotALog => return Ok(false),
        };
        let size = std::fs::metadata(path)?.len();
        self.sessions
            .entry(session_id.clone())
            .or_insert_with(|| Session::new(Provider::Claude, session_id.clone()));
        let SessionStore {
            files,
            sessions,
            stats,
            ..
        } = self;
        let key = path.to_path_buf();
        let restarted = {
            let entry = files.entry(key.clone()).or_insert_with(|| TrackedFile {
                session_id: session_id.clone(),
                stream: stream.clone(),
                tail: LineTail::new(),
                needs_reset: false,
            });
            let restarted = entry.needs_reset || size < entry.tail.offset();
            entry.needs_reset = false;
            restarted
        };
        let session = sessions
            .get_mut(&session_id)
            .expect("session created above");
        if restarted {
            session.reset_stream(&stream);
            if stream == Stream::Main {
                for other in files.values_mut() {
                    if other.session_id == session_id && other.stream != Stream::Main {
                        other.tail = LineTail::new();
                        other.needs_reset = true;
                    }
                }
            }
        }
        let mut applied = false;
        let entry = files.get_mut(&key).expect("tracked file created above");
        let status = entry.tail.read_new_lines(path, |line| {
            if line.is_empty() {
                return;
            }
            stats.lines += 1;
            match parse_line(line) {
                Ok(parsed) => {
                    session.apply(&stream, parsed);
                    applied = true;
                }
                Err(_) => stats.skipped_lines += 1,
            }
        })?;
        Ok(applied || restarted || status == TailStatus::Restarted)
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values()
    }

    pub fn stats(&self) -> IngestStats {
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const PROMPT: &str = r#"{"type":"user","timestamp":"2026-11-30T10:00:00.000Z","message":{"role":"user","content":"Fix the build"}}"#;
    const TOOL_USE: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":20},"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{}}]}}"#;
    const END_TURN: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:09.000Z","requestId":"req_2","message":{"id":"msg_2","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":5,"output_tokens":7}}}"#;
    const SUB_ASSISTANT: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:07.000Z","requestId":"req_3","message":{"id":"msg_9","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":2,"output_tokens":3}}}"#;
    const SUB_NUMBERED: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:07.000Z","requestId":"req_3","message":{"id":"msg_{}","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":2,"output_tokens":3}}}"#;
    const BROKEN: &str = r#"{"type":"#;
    const TITLE_FILTER: &str = "-t3code-claude-title-";

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("agent-island-store-{name}-{}", std::process::id()));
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

    #[test]
    fn main_log_classifies_as_main() {
        let root = TempRoot::new("classify-main");
        assert_eq!(
            classify(&root.path, "p1/s1.jsonl", &[]),
            LogFile::Session {
                session_id: "s1".to_string(),
                stream: Stream::Main,
            }
        );
    }

    #[test]
    fn subagent_log_classifies_as_subagent() {
        let root = TempRoot::new("classify-sub");
        assert_eq!(
            classify(&root.path, "p1/s1/subagents/a1.jsonl", &[]),
            LogFile::Session {
                session_id: "s1".to_string(),
                stream: Stream::Subagent("a1".to_string()),
            }
        );
    }

    #[test]
    fn other_shapes_are_not_logs() {
        let root = TempRoot::new("classify-shapes");
        for relative in [
            "p1/s1.json",
            "s1.jsonl",
            "p1/x/s1.jsonl",
            "p1/s1/other/a.jsonl",
        ] {
            assert_eq!(
                classify(&root.path, relative, &[]),
                LogFile::NotALog,
                "{relative}"
            );
        }
    }

    #[test]
    fn path_outside_root_is_not_a_log() {
        let root = TempRoot::new("classify-outside");
        let outside = std::env::temp_dir().join("agent-island-store-somewhere-else/p1/s1.jsonl");
        assert_eq!(classify_path(&root.path, &outside, &[]), LogFile::NotALog);
    }

    #[test]
    fn uppercase_extension_is_not_a_log() {
        let root = TempRoot::new("classify-upper");
        assert_eq!(classify(&root.path, "p1/s1.JSONL", &[]), LogFile::NotALog);
    }

    #[test]
    fn filtered_slug_classifies_as_filtered() {
        let root = TempRoot::new("classify-filtered");
        let slug = "C--Users-x-AppData-Local-Temp-t3code-claude-title-abc";
        assert_eq!(
            classify(&root.path, &format!("{slug}/s1.jsonl"), &[TITLE_FILTER]),
            LogFile::Filtered
        );
    }

    #[test]
    fn filter_is_case_sensitive() {
        let root = TempRoot::new("classify-case");
        assert_eq!(
            classify(
                &root.path,
                "x-T3CODE-CLAUDE-TITLE-y/s1.jsonl",
                &[TITLE_FILTER]
            ),
            LogFile::Session {
                session_id: "s1".to_string(),
                stream: Stream::Main,
            }
        );
    }

    #[test]
    fn new_store_has_root_and_zero_stats() {
        let root = TempRoot::new("new-store");
        let store = SessionStore::new(root.path.clone(), Vec::new());
        assert_eq!(store.root(), root.path.as_path());
        assert_eq!(
            store.stats(),
            IngestStats {
                lines: 0,
                skipped_lines: 0
            }
        );
        assert_eq!(store.sessions().count(), 0);
    }

    #[test]
    fn filtered_file_is_not_ingested_and_creates_no_session() {
        let root = TempRoot::new("ingest-filtered");
        let path = root.write(
            "C--temp-t3code-claude-title-abc/s1.jsonl",
            &joined(&[PROMPT]),
        );
        let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
        assert!(!ingest(&mut store, &path));
        assert_eq!(store.sessions().count(), 0);
        assert_eq!(store.stats().lines, 0);
    }

    #[test]
    fn not_a_log_file_is_not_ingested_and_nothing_is_read() {
        let root = TempRoot::new("ingest-notalog");
        let path = root.write("p1/notes.txt", &joined(&[PROMPT, TOOL_USE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(!ingest(&mut store, &path));
        assert_eq!(store.sessions().count(), 0);
        assert_eq!(store.stats().lines, 0);
    }

    #[test]
    fn main_lines_create_a_running_session() {
        let root = TempRoot::new("ingest-open");
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(ingest(&mut store, &path));
        assert_eq!(store.sessions().count(), 1);
        let session = main_session(&store, "s1");
        assert_eq!(session.provider(), Provider::Claude);
        assert_eq!(session.message_count(), 1);
        assert_eq!(session.turn().running_since(at(6)), Some(at(0)));
    }

    #[test]
    fn closing_assistant_ends_the_turn() {
        let root = TempRoot::new("ingest-close");
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &path);
        root.append("p1/s1.jsonl", &format!("{END_TURN}\n"));
        assert!(ingest(&mut store, &path));
        let session = main_session(&store, "s1");
        assert_eq!(session.message_count(), 2);
        assert_eq!(session.turn().running_since(at(10)), None);
    }

    #[test]
    fn unchanged_file_is_not_ingested_again() {
        let root = TempRoot::new("ingest-unchanged");
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(ingest(&mut store, &path));
        assert!(!ingest(&mut store, &path));
    }

    #[test]
    fn subagent_file_joins_the_same_session() {
        let root = TempRoot::new("ingest-sub");
        let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE, END_TURN]));
        let sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        assert!(ingest(&mut store, &sub));
        assert_eq!(store.sessions().count(), 1);
        assert_eq!(main_session(&store, "s1").message_count(), 3);
    }

    #[test]
    fn broken_line_is_skipped_and_counted() {
        let root = TempRoot::new("ingest-broken");
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, BROKEN, TOOL_USE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(ingest(&mut store, &path));
        assert_eq!(
            store.stats(),
            IngestStats {
                lines: 3,
                skipped_lines: 1
            }
        );
        assert_eq!(main_session(&store, "s1").message_count(), 1);
        assert_eq!(
            main_session(&store, "s1").turn().running_since(at(6)),
            Some(at(0))
        );
    }

    #[test]
    fn empty_lines_are_not_counted() {
        let root = TempRoot::new("ingest-empty-line");
        let path = root.write("p1/s1.jsonl", &format!("{PROMPT}\n\n{TOOL_USE}\n"));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &path);
        assert_eq!(store.stats().lines, 2);
        assert_eq!(store.stats().skipped_lines, 0);
    }

    #[test]
    fn main_restart_clears_main_but_keeps_subagent() {
        let root = TempRoot::new("ingest-restart");
        let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        ingest(&mut store, &sub);
        assert_eq!(main_session(&store, "s1").message_count(), 2);
        let truncated = root.write("p1/s1.jsonl", &joined(&[PROMPT]));
        assert_eq!(truncated, main);
        assert!(ingest(&mut store, &main));
        let session = main_session(&store, "s1");
        assert_eq!(session.message_count(), 1);
        assert_eq!(session.model(), None);
        assert_eq!(session.turn().running_since(at(1)), Some(at(0)));
    }

    #[test]
    fn subagent_is_reread_after_main_restart() {
        let root = TempRoot::new("ingest-sub-reread");
        let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        ingest(&mut store, &sub);
        store
            .ingest(&root.write("p1/s1.jsonl", &joined(&[PROMPT])))
            .unwrap();
        let before = store.stats().lines;
        assert!(ingest(&mut store, &sub));
        assert_eq!(store.stats().lines, before + 1);
        assert_eq!(main_session(&store, "s1").message_count(), 1);
    }

    #[test]
    fn missing_file_is_an_error_then_store_recovers() {
        let root = TempRoot::new("ingest-missing");
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        let missing = root.path.join("p1/missing.jsonl");
        let error = store.ingest(&missing).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT]));
        assert!(ingest(&mut store, &path));
        assert_eq!(main_session(&store, "s1").message_count(), 0);
    }

    #[test]
    fn missing_file_creates_no_session() {
        let root = TempRoot::new("ingest-missing-nosession");
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        let missing = root.path.join("p1/s1.jsonl");
        assert!(store.ingest(&missing).is_err());
        assert_eq!(store.sessions().count(), 0);
    }

    #[test]
    fn main_restart_does_not_reread_other_sessions() {
        let root = TempRoot::new("ingest-restart-isolation");
        let s1_main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let s1_sub = root.write("p1/s1/subagents/a1.jsonl", &joined(&[SUB_ASSISTANT]));
        let s2_main = root.write("p2/s2.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let s2_sub = root.write("p2/s2/subagents/b1.jsonl", &joined(&[SUB_ASSISTANT]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s1_main);
        ingest(&mut store, &s1_sub);
        ingest(&mut store, &s2_main);
        ingest(&mut store, &s2_sub);
        root.write("p1/s1.jsonl", &joined(&[PROMPT]));
        ingest(&mut store, &s1_main);
        let before = store.stats().lines;
        assert!(!ingest(&mut store, &s2_sub));
        assert_eq!(store.stats().lines, before);
    }

    #[test]
    fn empty_filter_matches_nothing() {
        let root = TempRoot::new("classify-empty-filter");
        assert_eq!(
            classify(&root.path, "p1/s1.jsonl", &[""]),
            LogFile::Session {
                session_id: "s1".to_string(),
                stream: Stream::Main,
            }
        );
    }

    #[test]
    fn subagent_messages_count_once_after_main_restart() {
        let root = TempRoot::new("ingest-sub-once");
        let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let sub_lines: Vec<String> = (1..=20)
            .map(|n| SUB_NUMBERED.replace("{}", &n.to_string()))
            .collect();
        let sub_content: String = sub_lines.iter().map(|line| format!("{line}\n")).collect();
        let sub = root.write("p1/s1/subagents/a1.jsonl", &sub_content);
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        ingest(&mut store, &sub);
        assert_eq!(main_session(&store, "s1").message_count(), 21);
        root.write("p1/s1.jsonl", &joined(&[PROMPT]));
        ingest(&mut store, &main);
        assert!(ingest(&mut store, &sub));
        assert_eq!(main_session(&store, "s1").message_count(), 20);
    }

    #[test]
    fn restart_with_no_lines_is_reported() {
        let root = TempRoot::new("ingest-restart-empty");
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT, TOOL_USE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(ingest(&mut store, &path));
        root.write("p1/s1.jsonl", "");
        assert!(ingest(&mut store, &path));
        assert_eq!(main_session(&store, "s1").message_count(), 0);
    }
}
