use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

use crate::CodexLog;
use crate::record::{CodexMeta, CodexRecord, parse_line};
use magic_island_core::session::{Lane, Provider, Session, SessionEvent, SubagentMeta};
use magic_island_core::tail::LineTail;

const ROLLOUT_PREFIX: &str = "rollout-";
const UUID_LEN: usize = 36;

pub fn file_session_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let id = if stem.starts_with(ROLLOUT_PREFIX) {
        stem.get(stem.len().saturating_sub(UUID_LEN)..)
            .unwrap_or(stem)
    } else {
        stem
    };
    Some(id.to_string())
}

pub fn file_owner(path: &Path) -> io::Result<String> {
    Ok(owner_of(path)?.session_id)
}

struct Owner {
    session_id: String,
    subagent: Option<CodexMeta>,
}

impl Owner {
    fn main(session_id: String) -> Owner {
        Owner {
            session_id,
            subagent: None,
        }
    }
}

fn owner_of(path: &Path) -> io::Result<Owner> {
    let own_id = file_session_id(path)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "rollout file has no name"))?;
    let Some(CodexRecord::Meta(meta)) = first_record(path)? else {
        return Ok(Owner::main(own_id));
    };
    match meta.parent.clone() {
        Some(parent) => Ok(Owner {
            session_id: parent,
            subagent: Some(meta),
        }),
        None => Ok(Owner::main(own_id)),
    }
}

fn first_record(path: &Path) -> io::Result<Option<CodexRecord>> {
    let mut bytes = Vec::new();
    BufReader::new(File::open(path)?).read_until(b'\n', &mut bytes)?;
    let line = String::from_utf8_lossy(&bytes);
    Ok(parse_line(&line).ok())
}

fn lane_of(subagent: Option<&CodexMeta>) -> Lane {
    match subagent {
        Some(meta) => Lane::Subagent(meta.id.clone()),
        None => Lane::Main,
    }
}

fn subagent_meta(meta: &CodexMeta) -> SubagentMeta {
    SubagentMeta {
        description: meta.agent_name.clone(),
        model: None,
        finished: false,
    }
}

struct TrackedFile {
    session_id: String,
    lane: Lane,
    tail: LineTail,
}

struct TrackedSession {
    session: Session,
    log: CodexLog,
}

#[derive(Default)]
pub struct CodexStore {
    sessions: HashMap<String, TrackedSession>,
    files: HashMap<PathBuf, TrackedFile>,
    skipped_lines: u64,
}

impl CodexStore {
    pub fn new() -> CodexStore {
        CodexStore::default()
    }

    pub fn ingest(&mut self, path: &Path) -> io::Result<bool> {
        let size = fs::metadata(path)?.len();
        let mut changed = false;
        if !self.files.contains_key(path) {
            changed = self.track_file(path, owner_of(path)?);
        }
        let CodexStore {
            sessions,
            files,
            skipped_lines,
        } = self;
        let file = files.get_mut(path).expect("tracked above");
        let tracked = sessions
            .get_mut(&file.session_id)
            .expect("session registered with its file");
        let restarted = size < file.tail.offset();
        if restarted {
            let reset = tracked.log.reset(&file.lane);
            tracked.session.apply_event(reset);
        }
        let mut applied = false;
        file.tail.read_new_lines(path, |line| {
            if line.is_empty() {
                return;
            }
            match parse_line(line) {
                Ok(record) => {
                    let events = tracked.log.events(&file.lane, record);
                    applied |= !events.is_empty();
                    tracked.session.apply_events(events);
                }
                Err(_) => *skipped_lines += 1,
            }
        })?;
        Ok(changed || restarted || applied)
    }

    fn track_file(&mut self, path: &Path, owner: Owner) -> bool {
        let Owner {
            session_id,
            subagent,
        } = owner;
        let tracked = self
            .sessions
            .entry(session_id.clone())
            .or_insert_with(|| TrackedSession {
                session: Session::new(Provider::Codex, session_id.clone()),
                log: CodexLog::default(),
            });
        let meta_changed = match &subagent {
            Some(meta) => tracked
                .session
                .set_subagent_meta(&meta.id, subagent_meta(meta)),
            None => false,
        };
        let lane = lane_of(subagent.as_ref());
        self.files.insert(
            path.to_path_buf(),
            TrackedFile {
                session_id,
                lane,
                tail: LineTail::new(),
            },
        );
        meta_changed
    }

    pub fn skipped_lines(&self) -> u64 {
        self.skipped_lines
    }

    pub fn forget_inactive(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let stale: Vec<String> = self
            .sessions
            .values()
            .map(|tracked| &tracked.session)
            .filter(|session| is_inactive(session, before, now))
            .map(|session| session.id().to_string())
            .collect();
        for id in &stale {
            self.drop_session(id);
        }
        stale.len()
    }

    pub fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions.values().map(|tracked| &tracked.session)
    }

    pub fn apply_name(&mut self, id: &str, name: &str) -> bool {
        match self.sessions.get_mut(id) {
            Some(tracked) => {
                tracked.session.apply_event(SessionEvent::Title {
                    lane: Lane::Main,
                    title: name.to_string(),
                });
                true
            }
            None => false,
        }
    }

    pub fn take_session(&mut self, id: &str) -> Option<Session> {
        self.drop_session(id)
    }

    fn drop_session(&mut self, id: &str) -> Option<Session> {
        self.files.retain(|_, file| file.session_id != id);
        self.sessions.remove(id).map(|tracked| tracked.session)
    }
}

fn is_inactive(session: &Session, before: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    session.running_since(now).is_none() && session.last_activity().is_none_or(|last| last < before)
}

#[cfg(test)]
pub(crate) mod tests;
