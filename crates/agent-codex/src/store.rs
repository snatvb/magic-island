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

pub fn file_owner(path: &Path) -> io::Result<Option<String>> {
    let own_id = own_id(path)?;
    let Some(CodexRecord::Meta(meta)) = first_record(path)? else {
        return Ok(None);
    };
    Ok(Some(owner_id(&own_id, &meta)))
}

fn own_id(path: &Path) -> io::Result<String> {
    file_session_id(path)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "rollout file has no name"))
}

fn owner_id(own_id: &str, meta: &CodexMeta) -> String {
    meta.parent.clone().unwrap_or_else(|| own_id.to_string())
}

fn first_record(path: &Path) -> io::Result<Option<CodexRecord>> {
    let mut bytes = Vec::new();
    BufReader::new(File::open(path)?).read_until(b'\n', &mut bytes)?;
    let line = String::from_utf8_lossy(&bytes);
    Ok(parse_line(&line).ok())
}

fn lane_of(meta: &CodexMeta) -> Lane {
    match meta.parent {
        Some(_) => Lane::Subagent(meta.id.clone()),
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
    route: FileRoute,
    tail: LineTail,
}

struct FileRoute {
    own_id: String,
    owner: Option<FileOwner>,
}

struct FileOwner {
    session_id: String,
    lane: Lane,
}

impl FileRoute {
    fn session_id(&self) -> Option<&str> {
        self.owner.as_ref().map(|owner| owner.session_id.as_str())
    }

    fn reset_lane(&self, sessions: &mut HashMap<String, TrackedSession>) {
        let Some(owner) = &self.owner else {
            return;
        };
        let tracked = owner.tracked(sessions);
        let reset = tracked.log.reset(&owner.lane);
        tracked.session.apply_event(reset);
    }

    fn apply(
        &mut self,
        sessions: &mut HashMap<String, TrackedSession>,
        record: CodexRecord,
    ) -> bool {
        let mut changed = false;
        if self.owner.is_none() {
            let CodexRecord::Meta(meta) = &record else {
                return false;
            };
            changed = self.adopt(sessions, meta);
        }
        let Some(owner) = &self.owner else {
            return changed;
        };
        let tracked = owner.tracked(sessions);
        let events = tracked.log.events(&owner.lane, record);
        changed |= !events.is_empty();
        tracked.session.apply_events(events);
        changed
    }

    fn adopt(&mut self, sessions: &mut HashMap<String, TrackedSession>, meta: &CodexMeta) -> bool {
        let session_id = owner_id(&self.own_id, meta);
        let tracked = sessions
            .entry(session_id.clone())
            .or_insert_with(|| TrackedSession {
                session: Session::new(Provider::Codex, session_id.clone()),
                log: CodexLog::default(),
            });
        let lane = lane_of(meta);
        let meta_changed = match lane {
            Lane::Main => false,
            _ => tracked
                .session
                .set_subagent_meta(&meta.id, subagent_meta(meta)),
        };
        self.owner = Some(FileOwner { session_id, lane });
        meta_changed
    }
}

impl FileOwner {
    fn tracked<'a>(
        &self,
        sessions: &'a mut HashMap<String, TrackedSession>,
    ) -> &'a mut TrackedSession {
        sessions
            .get_mut(&self.session_id)
            .expect("session registered with its file owner")
    }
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
        if !self.files.contains_key(path) {
            let route = FileRoute {
                own_id: own_id(path)?,
                owner: None,
            };
            let file = TrackedFile {
                route,
                tail: LineTail::new(),
            };
            self.files.insert(path.to_path_buf(), file);
        }
        let CodexStore {
            sessions,
            files,
            skipped_lines,
        } = self;
        let TrackedFile { route, tail } = files.get_mut(path).expect("tracked above");
        let restarted = size < tail.offset();
        if restarted {
            route.reset_lane(sessions);
        }
        let mut applied = false;
        tail.read_new_lines(path, |line| {
            if line.is_empty() {
                return;
            }
            match parse_line(line) {
                Ok(record) => applied |= route.apply(sessions, record),
                Err(_) => *skipped_lines += 1,
            }
        })?;
        Ok(restarted || applied)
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
        self.files
            .retain(|_, file| file.route.session_id() != Some(id));
        self.sessions.remove(id).map(|tracked| tracked.session)
    }
}

fn is_inactive(session: &Session, before: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    session.running_since(now).is_none() && session.last_activity().is_none_or(|last| last < before)
}

#[cfg(test)]
pub(crate) mod tests;
