use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::params;

use agent_island_core::island::SessionLink;
use agent_island_core::session::Provider;

use crate::opencode_source::open_read_only;

const LINKS_SINCE: &str = "select s.provider, json_extract(child.payload_json, '$.nativeThreadRef.nativeId'), parent.provider, json_extract(parent.payload_json, '$.nativeThreadRef.nativeId') from orchestration_v2_projection_subagents s join orchestration_v2_projection_provider_threads child on child.thread_id = s.child_thread_id join orchestration_v2_projection_provider_threads parent on parent.thread_id = s.thread_id where s.updated_at >= ?1 and s.child_thread_id is not null";

type RawLink = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub fn read_links(path: &Path, since: DateTime<Utc>) -> rusqlite::Result<Vec<SessionLink>> {
    let connection = open_read_only(path)?;
    let mut statement = connection.prepare(LINKS_SINCE)?;
    let since = since.to_rfc3339_opts(SecondsFormat::Millis, true);
    let rows = statement.query_map(params![since], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    let mut links = Vec::new();
    for row in rows {
        if let Some(link) = link_from(row?) {
            links.push(link);
        }
    }
    Ok(links)
}

fn link_from(raw: RawLink) -> Option<SessionLink> {
    let (child_provider, child_id, parent_provider, parent_id) = raw;
    Some(SessionLink {
        child: (provider(child_provider.as_deref()?)?, child_id?),
        parent: (provider(parent_provider.as_deref()?)?, parent_id?),
    })
}

fn provider(name: &str) -> Option<Provider> {
    match name {
        "claudeAgent" | "claudeQwen" => Some(Provider::Claude),
        "opencode" => Some(Provider::OpenCode),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use rusqlite::{Connection, params};
    use std::path::Path;

    pub(crate) struct Thread<'a> {
        pub(crate) thread: &'a str,
        pub(crate) provider: &'a str,
        pub(crate) native_id: Option<&'a str>,
    }

    pub(crate) fn create_t3_db(path: &Path) -> Connection {
        let connection = Connection::open(path).expect("the fixture database opens");
        connection
            .execute_batch(
                "pragma journal_mode = wal;
                 create table orchestration_v2_projection_subagents (
                     thread_id text,
                     child_thread_id text,
                     provider text,
                     origin text,
                     updated_at text
                 );
                 create table orchestration_v2_projection_provider_threads (
                     thread_id text primary key,
                     provider text,
                     driver text,
                     payload_json text
                 );
                 create table auth_sessions (secret text);
                 insert into auth_sessions values ('a secret the reader must never read');",
            )
            .expect("the fixture tables exist");
        connection
    }

    pub(crate) fn insert_thread(db: &Connection, thread: &Thread<'_>) {
        let payload = match thread.native_id {
            Some(id) => format!(r#"{{"nativeThreadRef":{{"nativeId":"{id}"}}}}"#),
            None => r#"{"nativeThreadRef":{}}"#.to_string(),
        };
        db.execute(
            "insert or ignore into orchestration_v2_projection_provider_threads values (?1, ?2, ?2, ?3)",
            params![thread.thread, thread.provider, payload],
        )
        .expect("the thread row is inserted");
    }

    pub(crate) fn insert_link(db: &Connection, parent: &Thread<'_>, child: &Thread<'_>, at: &str) {
        insert_thread(db, parent);
        insert_thread(db, child);
        db.execute(
            "insert into orchestration_v2_projection_subagents values (?1, ?2, ?3, 'app_owned', ?4)",
            params![parent.thread, child.thread, child.provider, at],
        )
        .expect("the link row is inserted");
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{Thread, create_t3_db, insert_link};
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path = std::env::temp_dir().join(format!(
                "agent-island-t3-source-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir { path }
        }

        fn db(&self) -> PathBuf {
            self.path.join("statev2.sqlite")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn thread<'a>(thread: &'a str, provider: &'a str, native_id: Option<&'a str>) -> Thread<'a> {
        Thread {
            thread,
            provider,
            native_id,
        }
    }

    fn link(child: (Provider, &str), parent: (Provider, &str)) -> SessionLink {
        SessionLink {
            child: (child.0, child.1.to_string()),
            parent: (parent.0, parent.1.to_string()),
        }
    }

    #[test]
    fn read_links_maps_the_providers_of_this_weeks_links() {
        let dir = TempDir::new("map");
        let db = create_t3_db(&dir.db());
        let parent = thread("t-parent", "claudeAgent", Some("claude-parent"));
        insert_link(
            &db,
            &parent,
            &thread("t-qwen", "opencode", Some("ses_qwen")),
            "2026-12-02T10:00:00.000Z",
        );
        insert_link(
            &db,
            &parent,
            &thread("t-claude", "claudeQwen", Some("claude-child")),
            "2026-11-30T00:00:00.000Z",
        );
        insert_link(
            &db,
            &parent,
            &thread("t-old", "opencode", Some("ses_old")),
            "2026-11-29T23:59:59.999Z",
        );
        drop(db);
        let mut links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z")).unwrap();
        links.sort_by(|a, b| a.child.cmp(&b.child));
        assert_eq!(
            links,
            vec![
                link(
                    (Provider::Claude, "claude-child"),
                    (Provider::Claude, "claude-parent")
                ),
                link(
                    (Provider::OpenCode, "ses_qwen"),
                    (Provider::Claude, "claude-parent")
                ),
            ]
        );
    }

    #[test]
    fn read_links_ignores_unknown_providers_and_missing_ids() {
        let dir = TempDir::new("ignore");
        let db = create_t3_db(&dir.db());
        let at = "2026-12-02T10:00:00.000Z";
        let parent = thread("t-parent", "claudeAgent", Some("claude-parent"));
        insert_link(&db, &parent, &thread("t-codex", "codex", Some("x")), at);
        insert_link(&db, &parent, &thread("t-blank", "opencode", None), at);
        insert_link(
            &db,
            &thread("t-cursor", "cursor", Some("c")),
            &thread("t-under-cursor", "opencode", Some("ses_a")),
            at,
        );
        insert_link(
            &db,
            &thread("t-anonymous", "claudeAgent", None),
            &thread("t-under-anonymous", "opencode", Some("ses_b")),
            at,
        );
        drop(db);
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z")).unwrap();
        assert!(links.is_empty(), "{links:?}");
    }

    #[test]
    fn read_links_skips_a_subagent_row_without_a_child_thread() {
        let dir = TempDir::new("no-child");
        let db = create_t3_db(&dir.db());
        db.execute_batch(
            "insert into orchestration_v2_projection_subagents values ('t-parent', null, 'opencode', 'app_owned', '2026-12-02T10:00:00.000Z');",
        )
        .unwrap();
        drop(db);
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z")).unwrap();
        assert!(links.is_empty(), "{links:?}");
    }

    #[test]
    fn read_links_needs_no_other_table() {
        let dir = TempDir::new("bare");
        let db = rusqlite::Connection::open(dir.db()).unwrap();
        db.execute_batch(
            "create table orchestration_v2_projection_subagents (thread_id text, child_thread_id text, provider text, updated_at text);
             create table orchestration_v2_projection_provider_threads (thread_id text, provider text, payload_json text);",
        )
        .unwrap();
        drop(db);
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z")).unwrap();
        assert!(links.is_empty());
    }

    #[test]
    fn read_links_on_a_missing_file_is_an_error() {
        let dir = TempDir::new("missing");
        assert!(read_links(&dir.db(), utc("2026-11-30T00:00:00Z")).is_err());
        assert!(!dir.db().exists());
    }
}
