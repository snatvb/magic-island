use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, Utc};
use magic_island_domain::session::{Provider, Session};
use serde::de::DeserializeOwned;

use super::events::{Snapshot, events};
use super::record::{Meta, Usage};

pub(crate) const META_FILE: &str = "meta.json";
pub(crate) const USAGE_FILE: &str = "usage.json";
pub(crate) const STARTED_FILE: &str = "grok-started-run";
pub(crate) const WAL_FILE: &str = "session.sqlite-wal";
pub(crate) const MODEL_FILE: &str = "grok-session-model";

const KNOWN_FILES: [&str; 5] = [META_FILE, USAGE_FILE, STARTED_FILE, WAL_FILE, MODEL_FILE];

pub(crate) struct Folder {
    pub(crate) id: String,
    pub(crate) modified: DateTime<Utc>,
}

pub(crate) fn read_session(
    folder: &Path,
    active: Option<&[String]>,
) -> io::Result<Option<Session>> {
    let id = folder
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let Some(meta) = read_json::<Meta>(&folder.join(META_FILE))? else {
        return Ok(None);
    };
    let usage = read_json::<Usage>(&folder.join(USAGE_FILE))?;
    let model_file = read_text(&folder.join(MODEL_FILE))?;
    let snapshot = Snapshot {
        id: &id,
        meta: &meta,
        usage: usage.as_ref(),
        started: modified(&folder.join(STARTED_FILE))?,
        wal: modified(&folder.join(WAL_FILE))?,
        model_file: model_file.as_deref(),
        active,
    };
    let mut session = Session::new(Provider::Grok, id.clone());
    session.apply_events(events(&snapshot));
    Ok(Some(session))
}

pub(crate) fn newest_modified(folder: &Path) -> io::Result<Option<DateTime<Utc>>> {
    let mut newest = None;
    for name in KNOWN_FILES {
        newest = newest.max(modified(&folder.join(name))?);
    }
    Ok(newest)
}

fn modified(path: &Path) -> io::Result<Option<DateTime<Utc>>> {
    match fs::metadata(path).and_then(|meta| meta.modified()) {
        Ok(at) => Ok(Some(DateTime::<Utc>::from(at))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_text(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let Some(text) = read_text(path)? else {
        return Ok(None);
    };
    serde_json::from_str(&text).map(Some).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {error}", path.display()),
        )
    })
}

#[cfg(test)]
mod tests;
