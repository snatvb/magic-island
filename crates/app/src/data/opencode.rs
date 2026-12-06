use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Instant;

use chrono::{DateTime, TimeZone, Utc};
use notify::Watcher;

use magic_island_core::opencode::OpenCodeStore;

use super::*;
use crate::opencode_source::{ChangeStamp, OpenCodeReader, change_stamp, is_opencode_change};

pub(super) struct OpenCodePart {
    pub(super) db: PathBuf,
    pub(super) store: OpenCodeStore,
    reader: Option<OpenCodeReader>,
    stamp: Option<ChangeStamp>,
    pub(super) warned: bool,
    #[cfg(test)]
    pub(super) reads: usize,
}

pub(super) enum OpencodeRead {
    Window(DateTime<Utc>),
    New,
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn with_opencode(self, db: PathBuf) -> DataSource<Tz> {
        DataSource {
            opencode: Some(OpenCodePart {
                db,
                store: OpenCodeStore::default(),
                reader: None,
                stamp: None,
                warned: false,
                #[cfg(test)]
                reads: 0,
            }),
            ..self
        }
    }

    pub fn opencode_db(&self) -> Option<&Path> {
        self.opencode.as_ref().map(|part| part.db.as_path())
    }

    pub(super) fn read_opencode(&mut self, mode: OpencodeRead) {
        let window = self.memory_window_start();
        let keep_from = self.memory_since.unwrap_or(window);
        let Some(part) = self.opencode.as_mut() else {
            return;
        };
        if part.reader.is_none() {
            if !part.db.is_file() {
                return;
            }
            part.reader = Some(OpenCodeReader::new(part.db.clone(), window));
        }
        let reader = part.reader.as_mut().expect("the reader was just created");
        let stamp = change_stamp(&part.db);
        #[cfg(test)]
        {
            part.reads += 1;
        }
        let outcome = match mode {
            OpencodeRead::Window(window_start) => reader.read_since(window_start),
            OpencodeRead::New => reader.read_new(),
        };
        match outcome {
            Ok(rows) => {
                part.stamp = stamp;
                part.warned = false;
                if matches!(mode, OpencodeRead::Window(_)) {
                    part.store.clear();
                }
                for row in rows.sessions {
                    part.store.apply_session(row);
                }
                for answer in rows
                    .answers
                    .into_iter()
                    .filter(|answer| answer.at >= keep_from)
                {
                    part.store.apply_answer(answer);
                }
            }
            Err(error) => warn_once(part, &error.to_string()),
        }
    }

    pub(super) fn has_running_opencode_session(&self) -> bool {
        let now = (self.clock)();
        self.opencode
            .iter()
            .flat_map(|part| part.store.sessions())
            .any(|session| session.running_since(now).is_some())
    }

    pub(super) fn opencode_unchanged(&self) -> bool {
        self.opencode.as_ref().is_some_and(|part| {
            let current = change_stamp(&part.db);
            current.is_some() && part.stamp == current
        })
    }
}

fn warn_once(part: &mut OpenCodePart, error: &str) {
    if !part.warned {
        log_line!("opencode: {error}");
        part.warned = true;
    }
}

pub(super) fn remember_opencode(seen: &mut bool, event: &DataEvent) {
    if matches!(event, DataEvent::OpenCodeChanged) {
        *seen = true;
    }
}

pub(super) fn poll_opencode<Tz: TimeZone>(
    source: &mut DataSource<Tz>,
    timings: LoopTimings,
) -> bool {
    let opencode_changed = !source.opencode_unchanged();
    let fresh = if opencode_changed {
        let known = source.session_keys();
        source.read_opencode(OpencodeRead::New);
        source.sessions_beyond(&known)
    } else {
        Vec::new()
    };
    let relink = source.awaits_links(fresh, Instant::now(), timings.link_wait);
    if relink {
        source.read_t3();
    }
    opencode_changed || relink
}

pub(super) fn attach_opencode_watcher(
    db: &Path,
    events: Sender<DataEvent>,
) -> Option<notify::RecommendedWatcher> {
    let folder = db.parent()?;
    let watch = db.to_path_buf();
    let outcome = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result
            && is_opencode_change(&event, &watch)
        {
            let _ = events.send(DataEvent::OpenCodeChanged);
        }
    })
    .and_then(|mut watcher| {
        watcher
            .watch(folder, notify::RecursiveMode::NonRecursive)
            .map(|()| watcher)
    });
    match outcome {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            log_line!("watching opencode db failed: {}: {error}", db.display());
            None
        }
    }
}
