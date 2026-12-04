use std::collections::{HashMap, hash_map::Entry};
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::claude::record::{ClaudeLine, ClaudeRecord, parse_line};
use crate::session::{Provider, Session, Stream, SubagentMeta};
use crate::tail::{LineTail, TailStatus};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogFile {
    Session {
        session_id: String,
        stream: Stream,
        hidden: bool,
    },
    SubagentMeta {
        session_id: String,
        agent: String,
        hidden: bool,
    },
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
    let hidden = matches_filter(slug, filters);
    match parts.as_slice() {
        [_, file] => match jsonl_stem(file) {
            Some(session_id) => LogFile::Session {
                session_id,
                stream: Stream::Main,
                hidden,
            },
            None => LogFile::NotALog,
        },
        [_, session_id, subagents, file] if subagents == &OsStr::new("subagents") => {
            match jsonl_stem(file) {
                Some(agent) => LogFile::Session {
                    session_id: session_id.to_string_lossy().into_owned(),
                    stream: Stream::Subagent(agent),
                    hidden,
                },
                None => match meta_stem(file) {
                    Some(agent) => LogFile::SubagentMeta {
                        session_id: session_id.to_string_lossy().into_owned(),
                        agent,
                        hidden,
                    },
                    None => LogFile::NotALog,
                },
            }
        }
        _ => LogFile::NotALog,
    }
}

fn matches_filter(slug: &OsStr, filters: &[String]) -> bool {
    filters
        .iter()
        .any(|filter| !filter.is_empty() && slug.to_string_lossy().contains(filter.as_str()))
}

fn jsonl_stem(name: &OsStr) -> Option<String> {
    let file = Path::new(name);
    if file.extension()? != OsStr::new("jsonl") {
        return None;
    }
    Some(file.file_stem()?.to_string_lossy().into_owned())
}

fn meta_stem(name: &OsStr) -> Option<String> {
    let agent = name
        .to_string_lossy()
        .strip_suffix(".meta.json")?
        .to_string();
    (!agent.is_empty()).then_some(agent)
}

fn read_meta(path: &Path) -> SubagentMeta {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .map(|value| SubagentMeta {
            description: text_field(&value, "description"),
            model: text_field(&value, "model"),
            finished: value
                .get("finished")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        })
        .unwrap_or_default()
}

fn text_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn response_key(message_id: &str, request_id: Option<&str>) -> u64 {
    let mut hasher = DefaultHasher::new();
    message_id.hash(&mut hasher);
    0u8.hash(&mut hasher);
    request_id.unwrap_or_default().hash(&mut hasher);
    hasher.finish()
}

fn claim_record(record: ClaudeRecord, owner: u32, owners: &mut HashMap<u64, u32>) -> ClaudeRecord {
    let (key, at) = match &record {
        ClaudeRecord::Assistant(message) => (
            response_key(&message.message_id, message.request_id.as_deref()),
            message.at,
        ),
        _ => return record,
    };
    match owners.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert(owner);
            record
        }
        Entry::Occupied(slot) if *slot.get() == owner => record,
        Entry::Occupied(_) => ClaudeRecord::Ignored { at: Some(at) },
    }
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
    owners: HashMap<u64, u32>,
    session_ids: Vec<String>,
    session_indexes: HashMap<String, u32>,
    stats: IngestStats,
}

impl SessionStore {
    pub fn new(root: PathBuf, filters: Vec<String>) -> SessionStore {
        SessionStore {
            root,
            filters,
            sessions: HashMap::new(),
            files: HashMap::new(),
            owners: HashMap::new(),
            session_ids: Vec::new(),
            session_indexes: HashMap::new(),
            stats: IngestStats::default(),
        }
    }

    fn register_session(&mut self, session_id: &str) -> u32 {
        let index = match self.session_indexes.get(session_id) {
            Some(index) => *index,
            None => {
                let index = self.session_ids.len() as u32;
                self.session_ids.push(session_id.to_string());
                self.session_indexes.insert(session_id.to_string(), index);
                index
            }
        };
        self.sessions
            .entry(session_id.to_string())
            .or_insert_with(|| Session::new(Provider::Claude, session_id.to_string()));
        index
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn filters(&self) -> &[String] {
        &self.filters
    }

    pub fn ingest(&mut self, path: &Path) -> io::Result<bool> {
        let (session_id, stream, hidden) = match classify_path(&self.root, path, &self.filters) {
            LogFile::Session {
                session_id,
                stream,
                hidden,
            } => (session_id, stream, hidden),
            LogFile::SubagentMeta {
                session_id,
                agent,
                hidden,
            } => {
                return Ok(self.sessions.get_mut(&session_id).is_some_and(|session| {
                    if hidden {
                        session.set_hidden();
                    }
                    session.set_subagent_meta(&agent, read_meta(path))
                }));
            }
            LogFile::NotALog => return Ok(false),
        };
        let size = std::fs::metadata(path)?.len();
        let owner = self.register_session(&session_id);
        let SessionStore {
            files,
            sessions,
            owners,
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
        if hidden {
            session.set_hidden();
        }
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
                    let ClaudeLine { cwd, record } = parsed;
                    let record = claim_record(record, owner, owners);
                    session.apply(&stream, ClaudeLine { cwd, record });
                    applied = true;
                }
                Err(_) => stats.skipped_lines += 1,
            }
        })?;
        let meta_changed = match &stream {
            Stream::Subagent(agent) => {
                session.set_subagent_meta(agent, read_meta(&path.with_extension("meta.json")))
            }
            Stream::Main => false,
        };
        Ok(applied || restarted || status == TailStatus::Restarted || meta_changed)
    }

    pub fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .values()
            .filter(|session| {
                session.running_since(now).is_none()
                    && session.last_activity().is_none_or(|last| last < before)
            })
            .map(|session| session.id().to_string())
            .collect();
        if stale.is_empty() {
            return 0;
        }
        for id in &stale {
            if let Some(index) = self.session_indexes.remove(id) {
                self.session_ids[index as usize] = String::new();
                self.owners.retain(|_, owner| *owner != index);
            }
            self.sessions.remove(id);
            self.files.retain(|_, tracked| &tracked.session_id != id);
        }
        self.sessions.shrink_to_fit();
        self.files.shrink_to_fit();
        self.owners.shrink_to_fit();
        self.session_indexes.shrink_to_fit();
        stale.len()
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values()
    }

    pub fn stats(&self) -> IngestStats {
        self.stats
    }

    #[cfg(test)]
    pub fn owner_map_len(&self) -> usize {
        self.owners.len()
    }

    #[cfg(test)]
    pub fn interned_count(&self) -> usize {
        self.session_indexes.len()
    }

    #[cfg(test)]
    pub fn interned_id_is_empty(&self, index: usize) -> bool {
        self.session_ids[index].is_empty()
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
    const EXPENSIVE: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":1000000,"output_tokens":0}}}"#;
    const EXPENSIVE_REQ2: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:05.000Z","requestId":"req_2","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":1000000,"output_tokens":0}}}"#;
    const FOREIGN: &str = r#"{"type":"assistant","timestamp":"2026-11-30T10:00:00.000Z","requestId":"req_1","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"tool_use","usage":{"input_tokens":0,"output_tokens":0}}}"#;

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

    fn within(cost: f64, expected: f64) -> bool {
        (cost - expected).abs() < 1e-9
    }

    fn total_cost(store: &SessionStore) -> f64 {
        let prices = crate::pricing::PriceTable::embedded();
        store
            .sessions()
            .map(|session| session.cost_total(&prices))
            .sum()
    }

    #[test]
    fn main_log_classifies_as_main() {
        let root = TempRoot::new("classify-main");
        assert_eq!(
            classify(&root.path, "p1/s1.jsonl", &[]),
            LogFile::Session {
                session_id: "s1".to_string(),
                stream: Stream::Main,
                hidden: false,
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
                hidden: false,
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
    fn filtered_slug_classifies_as_a_hidden_main_session() {
        let root = TempRoot::new("classify-filtered");
        let slug = "C--Users-x-AppData-Local-Temp-t3code-claude-title-abc";
        assert_eq!(
            classify(&root.path, &format!("{slug}/s1.jsonl"), &[TITLE_FILTER]),
            LogFile::Session {
                session_id: "s1".to_string(),
                stream: Stream::Main,
                hidden: true,
            }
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
                hidden: false,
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
    fn filtered_file_is_ingested_as_a_hidden_session_with_its_money() {
        let root = TempRoot::new("ingest-hidden");
        let path = root.write(
            "C--temp-t3code-claude-title-abc/s1.jsonl",
            &joined(&[PROMPT, EXPENSIVE]),
        );
        let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
        assert!(ingest(&mut store, &path));
        assert_eq!(store.sessions().count(), 1);
        assert_eq!(store.stats().lines, 2);
        let session = main_session(&store, "s1");
        assert!(session.hidden());
        assert!(
            within(total_cost(&store), 4.0),
            "a filtered folder must still bring its money: {:?}",
            total_cost(&store)
        );
    }

    #[test]
    fn a_file_outside_the_filters_marks_the_session_visible() {
        let root = TempRoot::new("ingest-visible");
        let path = root.write("p1/s1.jsonl", &joined(&[PROMPT]));
        let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
        assert!(ingest(&mut store, &path));
        assert!(!main_session(&store, "s1").hidden());
    }

    #[test]
    fn a_subagent_meta_in_a_filtered_folder_marks_its_session_hidden() {
        let root = TempRoot::new("ingest-hidden-meta");
        let slug = "C--temp-t3code-claude-title-abc";
        let main = root.write(&format!("{slug}/s1.jsonl"), &joined(&[PROMPT]));
        let meta = root.write(
            &format!("{slug}/s1/subagents/a1.meta.json"),
            r#"{"description":"title work"}"#,
        );
        let mut store = SessionStore::new(root.path.clone(), vec![TITLE_FILTER.to_string()]);
        assert!(ingest(&mut store, &main));
        assert!(ingest(&mut store, &meta));
        assert!(main_session(&store, "s1").hidden());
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
    fn subagent_meta_file_classifies_as_meta() {
        let root = TempRoot::new("classify-meta");
        assert_eq!(
            classify(&root.path, "p1/s1/subagents/agent-a1.meta.json", &[]),
            LogFile::SubagentMeta {
                session_id: "s1".to_string(),
                agent: "agent-a1".to_string(),
                hidden: false,
            }
        );
        for relative in [
            "p1/s1/subagents/.meta.json",
            "p1/s1/agent-a1.meta.json",
            "p1/s1/subagents/notes.txt",
        ] {
            assert_eq!(
                classify(&root.path, relative, &[]),
                LogFile::NotALog,
                "{relative}"
            );
        }
    }

    #[test]
    fn a_subagent_meta_file_names_the_stream_and_its_model() {
        let root = TempRoot::new("ingest-meta-name");
        let sub = root.write("p1/s1/subagents/agent-a1.jsonl", &joined(&[PROMPT]));
        root.write(
            "p1/s1/subagents/agent-a1.meta.json",
            r#"{"agentType":"general","description":"44 Usage window UX fixes","model":"opus","worktreePath":"J:\\x","toolUseId":"t1","finished":false}"#,
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(ingest(&mut store, &sub));
        assert_eq!(
            main_session(&store, "s1").subagent_meta("agent-a1"),
            Some(&SubagentMeta {
                description: Some("44 Usage window UX fixes".to_string()),
                model: Some("opus".to_string()),
                finished: false,
            })
        );
        let running = main_session(&store, "s1").running_subagents(at(9));
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].agent, "agent-a1");
        assert_eq!(running[0].name, "44 Usage window UX fixes");
        assert_eq!(running[0].model, Some("opus"));
        assert_eq!(running[0].running_since, at(0));
    }

    #[test]
    fn a_missing_or_broken_meta_file_is_not_an_error() {
        let root = TempRoot::new("ingest-meta-broken");
        let sub = root.write(
            "p1/s1/subagents/agent-a1.jsonl",
            &joined(&[PROMPT, TOOL_USE]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        assert!(ingest(&mut store, &sub));
        assert_eq!(
            main_session(&store, "s1").subagent_meta("agent-a1"),
            Some(&SubagentMeta::default())
        );
        assert_eq!(
            main_session(&store, "s1").running_subagents(at(9))[0].name,
            "subagent"
        );
        root.write("p1/s1/subagents/agent-a1.meta.json", "{ not json");
        assert!(!ingest(&mut store, &sub));
        assert_eq!(
            main_session(&store, "s1").subagent_meta("agent-a1"),
            Some(&SubagentMeta::default())
        );
        assert_eq!(
            main_session(&store, "s1").running_subagents(at(9))[0].name,
            "subagent"
        );
    }

    #[test]
    fn a_meta_file_marking_finished_drops_the_subagent_on_reread() {
        let root = TempRoot::new("ingest-meta-finished");
        let sub = root.write(
            "p1/s1/subagents/agent-a1.jsonl",
            &joined(&[PROMPT, TOOL_USE]),
        );
        root.write(
            "p1/s1/subagents/agent-a1.meta.json",
            r#"{"description":"work"}"#,
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &sub);
        assert_eq!(main_session(&store, "s1").running_subagents(at(9)).len(), 1);
        let meta = root.write(
            "p1/s1/subagents/agent-a1.meta.json",
            r#"{"description":"work","finished":true}"#,
        );
        assert!(ingest(&mut store, &meta));
        assert!(
            main_session(&store, "s1")
                .running_subagents(at(9))
                .is_empty()
        );
        root.write(
            "p1/s1/subagents/agent-a1.meta.json",
            r#"{"description":"work","finished":false}"#,
        );
        assert!(ingest(&mut store, &sub));
        assert_eq!(main_session(&store, "s1").running_subagents(at(9)).len(), 1);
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
                hidden: false,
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

    #[test]
    fn response_copied_into_a_later_session_is_counted_once() {
        let root = TempRoot::new("owner-first-wins");
        let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
        let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s1);
        ingest(&mut store, &s2);
        assert_eq!(main_session(&store, "s1").message_count(), 1);
        assert_eq!(main_session(&store, "s2").message_count(), 0);
        assert!(within(total_cost(&store), 4.0), "{:?}", total_cost(&store));
    }

    #[test]
    fn response_is_owned_by_whichever_session_was_ingested_first() {
        let root = TempRoot::new("owner-second-wins");
        let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
        let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s2);
        ingest(&mut store, &s1);
        assert_eq!(main_session(&store, "s1").message_count(), 0);
        assert_eq!(main_session(&store, "s2").message_count(), 1);
        assert!(within(total_cost(&store), 4.0), "{:?}", total_cost(&store));
    }

    #[test]
    fn same_message_id_with_another_request_id_is_owned_twice() {
        let root = TempRoot::new("owner-request-id");
        let s1 = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
        let s2 = root.write("p1/s2.jsonl", &joined(&[EXPENSIVE_REQ2]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s1);
        ingest(&mut store, &s2);
        assert_eq!(main_session(&store, "s1").message_count(), 1);
        assert_eq!(main_session(&store, "s2").message_count(), 1);
        assert!(within(total_cost(&store), 8.0), "{:?}", total_cost(&store));
    }

    #[test]
    fn same_key_in_main_and_subagent_of_one_session_counts_twice() {
        let root = TempRoot::new("owner-own-streams");
        let main = root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
        let sub = root.write("p1/s1/subagents/a.jsonl", &joined(&[EXPENSIVE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        ingest(&mut store, &sub);
        assert_eq!(main_session(&store, "s1").message_count(), 2);
        assert!(within(total_cost(&store), 8.0), "{:?}", total_cost(&store));
    }

    #[test]
    fn owner_keeps_its_response_after_its_file_is_truncated() {
        let root = TempRoot::new("owner-truncate");
        let main = root.write("p1/s1.jsonl", &joined(&[PROMPT, EXPENSIVE]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        assert_eq!(store.owner_map_len(), 1);
        root.write("p1/s1.jsonl", &joined(&[EXPENSIVE]));
        ingest(&mut store, &main);
        assert_eq!(main_session(&store, "s1").message_count(), 1);
        assert_eq!(store.owner_map_len(), 1);
    }

    #[test]
    fn foreign_duplicate_counts_only_as_activity() {
        let root = TempRoot::new("owner-foreign-activity");
        let s1 = root.write("p1/s1.jsonl", &joined(&[PROMPT, FOREIGN]));
        let s2 = root.write("p2/s2.jsonl", &joined(&[FOREIGN]));
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s1);
        ingest(&mut store, &s2);
        let session = main_session(&store, "s2");
        assert_eq!(session.message_count(), 0);
        assert_eq!(session.turn().last_activity(), Some(at(0)));
    }

    #[test]
    fn owner_map_holds_one_entry_per_distinct_response() {
        let root = TempRoot::new("owner-map-size");
        let first: String = (1..=1_000)
            .map(|number| format!("{}\n", SUB_NUMBERED.replace("{}", &number.to_string())))
            .collect();
        let second: String = (1_001..=2_000)
            .map(|number| format!("{}\n", SUB_NUMBERED.replace("{}", &number.to_string())))
            .collect();
        let s1 = root.write("p1/s1.jsonl", &first);
        let s2 = root.write("p2/s2.jsonl", &second);
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s1);
        ingest(&mut store, &s2);
        assert_eq!(store.owner_map_len(), 2_000);
        assert_eq!(main_session(&store, "s1").message_count(), 1_000);
        assert_eq!(main_session(&store, "s2").message_count(), 1_000);
    }

    const BEFORE: &str = "2026-11-23T00:00:00.000Z";
    const NOW: &str = "2026-11-25T06:20:00.000Z";

    fn stamp(instant: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&chrono::Utc)
    }

    fn dated_prompt(instant: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{instant}","message":{{"role":"user","content":"Go"}}}}"#
        )
    }

    fn dated_assistant(instant: &str, message_id: &str, stop_reason: &str, input: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{instant}","requestId":"req_1","message":{{"id":"{message_id}","model":"claude-opus-5-5","stop_reason":"{stop_reason}","usage":{{"input_tokens":{input},"output_tokens":0}}}}}}"#
        )
    }

    #[test]
    fn forgets_a_session_from_before_the_week_and_keeps_a_current_one() {
        let root = TempRoot::new("forget-old-and-current");
        let old = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-20T10:00:00.000Z"),
                &dated_assistant("2026-11-20T10:00:01.000Z", "msg_old", "end_turn", 0),
            ]),
        );
        let current = root.write(
            "p/s2.jsonl",
            &joined(&[
                &dated_prompt("2026-11-25T06:00:00.000Z"),
                &dated_assistant("2026-11-25T06:00:01.000Z", "msg_new", "end_turn", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &old);
        ingest(&mut store, &current);

        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
        let ids: Vec<&str> = store.sessions().map(|session| session.id()).collect();
        assert_eq!(ids, ["s2"]);
    }

    #[test]
    fn keeps_a_session_active_exactly_at_the_week_start() {
        let root = TempRoot::new("forget-boundary-kept");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt(BEFORE),
                &dated_assistant(BEFORE, "msg_edge", "end_turn", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);

        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 0);
        assert_eq!(store.sessions().count(), 1);
    }

    #[test]
    fn forgets_a_session_one_second_before_the_week_start() {
        let root = TempRoot::new("forget-boundary-gone");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-22T23:59:58.000Z"),
                &dated_assistant("2026-11-22T23:59:59.000Z", "msg_edge", "end_turn", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);

        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
        assert_eq!(store.sessions().count(), 0);
    }

    #[test]
    fn keeps_a_running_turn_from_before_the_week_start() {
        let root = TempRoot::new("forget-running");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-22T23:55:00.000Z"),
                &dated_assistant("2026-11-22T23:58:00.000Z", "msg_run", "tool_use", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);

        assert_eq!(
            store.forget_inactive(stamp(BEFORE), stamp("2026-11-23T00:01:00.000Z")),
            0
        );
        assert_eq!(store.sessions().count(), 1);
    }

    #[test]
    fn keeps_a_session_running_only_through_its_subagent() {
        let root = TempRoot::new("forget-subagent-running");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-22T23:50:00.000Z"),
                &dated_assistant("2026-11-22T23:50:01.000Z", "msg_main", "end_turn", 0),
            ]),
        );
        let sub = root.write(
            "p/s1/subagents/a1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-22T23:55:00.000Z"),
                &dated_assistant("2026-11-22T23:58:00.000Z", "msg_sub", "tool_use", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        ingest(&mut store, &sub);

        assert_eq!(
            store.forget_inactive(stamp(BEFORE), stamp("2026-11-23T00:01:00.000Z")),
            0
        );
        assert_eq!(store.sessions().count(), 1);
    }

    #[test]
    fn forgets_a_turn_idle_for_ten_minutes() {
        let root = TempRoot::new("forget-idle-ten");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-22T23:55:00.000Z"),
                &dated_assistant("2026-11-22T23:58:00.000Z", "msg_run", "tool_use", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);

        assert_eq!(
            store.forget_inactive(stamp(BEFORE), stamp("2026-11-23T00:20:00.000Z")),
            1
        );
        assert_eq!(store.sessions().count(), 0);
    }

    #[test]
    fn forgets_a_session_with_only_a_title_line() {
        let root = TempRoot::new("forget-title-only");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[r#"{"type":"custom-title","customTitle":"T"}"#]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        assert_eq!(store.sessions().count(), 1);

        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
        assert_eq!(store.sessions().count(), 0);
    }

    #[test]
    fn a_forgotten_sessions_files_are_read_from_the_start_again() {
        let root = TempRoot::new("forget-subagent-reread");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-20T10:00:00.000Z"),
                &dated_assistant("2026-11-20T10:00:01.000Z", "msg_main", "end_turn", 0),
            ]),
        );
        let sub = root.write(
            "p/s1/subagents/a.jsonl",
            &joined(&[
                &dated_assistant("2026-11-20T10:00:02.000Z", "msg_a1", "end_turn", 0),
                &dated_assistant("2026-11-20T10:00:03.000Z", "msg_a2", "end_turn", 0),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        ingest(&mut store, &sub);
        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);

        let before = store.stats().lines;
        assert!(ingest(&mut store, &sub));
        assert_eq!(store.stats().lines, before + 2);
    }

    #[test]
    fn a_forgotten_session_releases_its_responses() {
        let root = TempRoot::new("forget-ownership");
        let old = root.write(
            "p/s1.jsonl",
            &joined(&[&dated_assistant(
                "2026-11-20T10:00:00.000Z",
                "msg_1",
                "end_turn",
                1_000_000,
            )]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &old);
        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);

        let fresh = root.write(
            "p/s3.jsonl",
            &joined(&[&dated_assistant(
                "2026-11-25T06:00:00.000Z",
                "msg_1",
                "end_turn",
                1_000_000,
            )]),
        );
        ingest(&mut store, &fresh);
        assert_eq!(main_session(&store, "s3").message_count(), 1);
    }

    #[test]
    fn a_forgotten_session_returns_with_its_whole_file_re_read() {
        let root = TempRoot::new("forget-return");
        let main = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-20T10:00:00.000Z"),
                &dated_assistant("2026-11-20T10:00:01.000Z", "msg_1", "end_turn", 1_000_000),
            ]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &main);
        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
        assert_eq!(store.sessions().count(), 0);

        root.append(
            "p/s1.jsonl",
            &format!(
                "{}\n",
                dated_assistant("2026-11-25T06:10:00.000Z", "msg_2", "end_turn", 1_000_000)
            ),
        );
        assert!(ingest(&mut store, &main));
        let session = main_session(&store, "s1");
        assert_eq!(session.message_count(), 2);
        let prices = crate::pricing::PriceTable::embedded();
        let cost = session.cost_between(&prices, stamp(BEFORE), stamp(NOW));
        assert!(within(cost, 4.0), "{cost:?}");
    }

    #[test]
    fn nothing_is_forgotten_when_all_sessions_are_current() {
        let root = TempRoot::new("forget-nothing");
        let s1 = root.write(
            "p/s1.jsonl",
            &joined(&[
                &dated_prompt("2026-11-25T06:00:00.000Z"),
                &dated_assistant("2026-11-25T06:00:01.000Z", "msg_a", "end_turn", 0),
            ]),
        );
        let s2 = root.write(
            "p/s2.jsonl",
            &joined(&[&dated_assistant(
                "2026-11-25T06:05:00.000Z",
                "msg_b",
                "end_turn",
                0,
            )]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &s1);
        ingest(&mut store, &s2);

        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 0);
        assert_eq!(store.sessions().count(), 2);
    }

    #[test]
    fn a_second_forget_finds_nothing_more() {
        let root = TempRoot::new("forget-twice");
        let old = root.write(
            "p/s1.jsonl",
            &joined(&[&dated_assistant(
                "2026-11-20T10:00:00.000Z",
                "msg_old",
                "end_turn",
                0,
            )]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &old);
        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 0);
    }

    #[test]
    fn forgetting_releases_the_interning_and_the_next_index_is_new() {
        let root = TempRoot::new("forget-interning");
        let old = root.write(
            "p/s1.jsonl",
            &joined(&[&dated_assistant(
                "2026-11-20T10:00:00.000Z",
                "msg_old",
                "end_turn",
                0,
            )]),
        );
        let current = root.write(
            "p/s2.jsonl",
            &joined(&[&dated_assistant(
                "2026-11-25T06:00:00.000Z",
                "msg_new",
                "end_turn",
                0,
            )]),
        );
        let mut store = SessionStore::new(root.path.clone(), Vec::new());
        ingest(&mut store, &old);
        ingest(&mut store, &current);
        assert_eq!(store.interned_count(), 2);

        assert_eq!(store.forget_inactive(stamp(BEFORE), stamp(NOW)), 1);
        assert_eq!(store.interned_count(), 1);
        assert!(store.interned_id_is_empty(0));

        assert!(ingest(&mut store, &old));
        assert_eq!(store.interned_count(), 2);
        assert!(store.interned_id_is_empty(0));
    }
}
