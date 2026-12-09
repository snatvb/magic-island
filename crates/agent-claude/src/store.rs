use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::SessionLog;
use crate::record::{ClaudeLine, ClaudeRecord, parse_line};
use magic_island_core::session::{Lane, Provider, Session, SubagentMeta};
use magic_island_core::tail::{LineTail, TailStatus};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogFile {
    Session {
        session_id: String,
        stream: Lane,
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
                stream: Lane::Main,
                hidden,
            },
            None => LogFile::NotALog,
        },
        [_, session_id, subagents, file] if subagents == &OsStr::new("subagents") => {
            match jsonl_stem(file) {
                Some(agent) => LogFile::Session {
                    session_id: session_id.to_string_lossy().into_owned(),
                    stream: Lane::Subagent(agent),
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

pub(crate) fn response_key(message_id: &str, request_id: Option<&str>) -> u64 {
    let mut hasher = DefaultHasher::new();
    message_id.hash(&mut hasher);
    0u8.hash(&mut hasher);
    request_id.unwrap_or_default().hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Session(u32),
    Foreign,
}

fn claim_record(
    record: ClaudeRecord,
    owner: Owner,
    owners: &mut HashMap<u64, Owner>,
) -> ClaudeRecord {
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
    stream: Lane,
    tail: LineTail,
    needs_reset: bool,
}

struct TrackedSession {
    session: Session,
    log: SessionLog,
}

pub struct SessionStore {
    root: PathBuf,
    filters: Vec<String>,
    sessions: HashMap<String, TrackedSession>,
    files: HashMap<PathBuf, TrackedFile>,
    owners: HashMap<u64, Owner>,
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
            .or_insert_with(|| TrackedSession {
                session: Session::new(Provider::Claude, session_id.to_string()),
                log: SessionLog::default(),
            });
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
                return Ok(self.sessions.get_mut(&session_id).is_some_and(|tracked| {
                    if hidden {
                        tracked.session.set_hidden();
                    }
                    tracked.session.set_subagent_meta(&agent, read_meta(path))
                }));
            }
            LogFile::NotALog => return Ok(false),
        };
        let size = std::fs::metadata(path)?.len();
        let owner = Owner::Session(self.register_session(&session_id));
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
        let tracked = sessions
            .get_mut(&session_id)
            .expect("session created above");
        if hidden {
            tracked.session.set_hidden();
        }
        if restarted {
            let reset = tracked.log.reset(&stream);
            tracked.session.apply_event(reset);
            if stream == Lane::Main {
                for other in files.values_mut() {
                    if other.session_id == session_id && other.stream != Lane::Main {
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
                    let events = tracked.log.events(&stream, ClaudeLine { cwd, record });
                    tracked.session.apply_events(events);
                    applied = true;
                }
                Err(_) => stats.skipped_lines += 1,
            }
        })?;
        let meta_changed = match &stream {
            Lane::Subagent(agent) => tracked
                .session
                .set_subagent_meta(agent, read_meta(&path.with_extension("meta.json"))),
            Lane::Main | Lane::Child(_) => false,
        };
        Ok(applied || restarted || status == TailStatus::Restarted || meta_changed)
    }

    pub fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .values()
            .map(|tracked| &tracked.session)
            .filter(|session| session.is_stale(before, now))
            .map(|session| session.id().to_string())
            .collect();
        if stale.is_empty() {
            return 0;
        }
        for id in &stale {
            if let Some(index) = self.session_indexes.remove(id) {
                self.session_ids[index as usize] = String::new();
                self.owners
                    .retain(|_, owner| *owner != Owner::Session(index));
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

    pub fn shrink_to_fit(&mut self) {
        for tracked in self.sessions.values_mut() {
            tracked.log.shrink_to_fit();
            tracked.session.shrink_to_fit();
        }
        self.sessions.shrink_to_fit();
        self.files.shrink_to_fit();
        self.owners.shrink_to_fit();
        self.session_ids.shrink_to_fit();
        self.session_indexes.shrink_to_fit();
    }

    pub fn file_paths(&self) -> HashSet<PathBuf> {
        self.files.keys().cloned().collect()
    }

    pub fn owned_keys(&self) -> HashSet<u64> {
        self.owners.keys().copied().collect()
    }

    pub fn claim_foreign(&mut self, keys: HashSet<u64>) {
        for key in keys {
            self.owners.insert(key, Owner::Foreign);
        }
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values().map(|tracked| &tracked.session)
    }

    pub fn take_session(&mut self, session_id: &str) -> Option<Session> {
        self.files
            .retain(|_, tracked| tracked.session_id != session_id);
        self.sessions
            .remove(session_id)
            .map(|tracked| tracked.session)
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
mod foreign_claims;
#[cfg(test)]
mod tests;
