use std::fs;
use std::path::Path;

use serde::Deserialize;

const ACTIVE_FILE: &str = "active_sessions.json";

#[derive(Deserialize)]
struct ActiveEntry {
    session_id: String,
}

pub(crate) fn read_active(home: &Path) -> Option<Vec<String>> {
    let text = fs::read_to_string(home.join(ACTIVE_FILE)).ok()?;
    let entries: Vec<ActiveEntry> = serde_json::from_str(&text).ok()?;
    Some(entries.into_iter().map(|entry| entry.session_id).collect())
}
