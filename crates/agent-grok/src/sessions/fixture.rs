use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use chrono::{DateTime, TimeDelta, TimeZone, Utc};

pub(crate) const SESSION: &str = "2025c0de-0000-4000-8000-000000000001";
pub(crate) const OTHER_SESSION: &str = "2025c0de-0000-4000-8000-000000000002";

pub(crate) const META: &str = r#"{"schemaVersion":1,"sessionId":"2025c0de-0000-4000-8000-000000000001","origin":"host-native","createdAtMs":1798027425629,"updatedAtMs":1798027438219,"title":"Run sleep echo then reply done","isArchived":false,"workspacePaths":["/private/tmp/work"],"latestRootBlobIdHex":"66e4"}"#;

pub(crate) const USAGE: &str = r#"{"sessionId":"2025c0de-0000-4000-8000-000000000001","updatedAt":"2026-12-23T12:03:58.038268+00:00","session":{},"turns":[{"turnNumber":1,"endedAt":"2026-12-23T12:03:58.038268+00:00","turnId":"655b02f6-e2f0-4e4c-8e11-59e4e4208808","inputTokens":35368,"outputTokens":150,"cachedReadTokens":20096,"cacheCreationTokens":0,"reasoningTokens":101,"totalTokens":35518,"modelCalls":2,"turnCount":1,"primaryModelId":"grok-4.7","modelUsage":{"grok-4.7":{"inputTokens":35368,"outputTokens":150,"cachedReadTokens":20096,"cacheCreationTokens":0,"reasoningTokens":101,"totalTokens":35518,"modelCalls":2}}}]}"#;

pub(crate) fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap() + TimeDelta::minutes(minutes)
}

pub(crate) struct TempHome {
    pub(crate) path: PathBuf,
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

impl TempHome {
    pub(crate) fn new(name: &str) -> TempHome {
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "magic-island-grok-{name}-{}-{unique}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempHome { path }
    }

    pub(crate) fn sessions(&self) -> PathBuf {
        self.path.join("agent-host").join("sessions")
    }

    pub(crate) fn folder(&self, id: &str) -> PathBuf {
        self.sessions().join(id)
    }

    pub(crate) fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub(crate) fn session_file(&self, id: &str, name: &str, content: &str) -> PathBuf {
        self.write(&format!("agent-host/sessions/{id}/{name}"), content)
    }

    pub(crate) fn write_active(&self, content: &str) {
        self.write("active_sessions.json", content);
    }

    pub(crate) fn session(&self, id: &str) -> PathBuf {
        self.session_file(id, "meta.json", META);
        self.folder(id)
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn set_modified(path: &Path, when: DateTime<Utc>) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::from(when))
        .unwrap();
}
