use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::params;

use magic_island_domain::session::Provider;
use magic_island_island::SessionLink;

use magic_island_agent_opencode::open_read_only;

fn t3_names(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::Claude => &["claudeAgent", "claudeQwen"],
        Provider::OpenCode => &["opencode"],
        Provider::Codex => &["codex"],
        Provider::Antigravity => &[],
        Provider::Grok => &[],
    }
}

fn known_names() -> impl Iterator<Item = &'static str> {
    Provider::ALL.into_iter().flat_map(t3_names).copied()
}

fn native_id(thread: &str) -> String {
    format!(
        "nullif(case when json_valid({thread}.payload_json) then cast(json_extract({thread}.payload_json, '$.nativeThreadRef.nativeId') as text) end, '')"
    )
}

fn links_since_sql() -> String {
    let known = known_names()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "select s.provider, {child_id}, parent.provider, {parent_id} from orchestration_v2_projection_subagents s join orchestration_v2_projection_provider_threads child on child.thread_id = s.child_thread_id join orchestration_v2_projection_provider_threads parent on parent.thread_id = s.thread_id where s.updated_at >= ?1 and s.child_thread_id is not null and s.provider in ({known}) and parent.provider in ({known}) order by s.updated_at, s.thread_id",
        child_id = native_id("child"),
        parent_id = native_id("parent"),
    )
}

type RawLink = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub fn read_links(
    path: &Path,
    since: DateTime<Utc>,
    busy_timeout: Duration,
) -> rusqlite::Result<Vec<SessionLink>> {
    let connection = open_read_only(path, busy_timeout)?;
    let mut statement = connection.prepare(&links_since_sql())?;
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
    Provider::ALL
        .into_iter()
        .find(|provider| t3_names(*provider).contains(&name))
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
    use magic_island_agent_opencode::BUSY_TIMEOUT;
    use std::fs;
    use std::path::PathBuf;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path = std::env::temp_dir().join(format!(
                "magic-island-t3-source-{name}-{}",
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
        let mut links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).unwrap();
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
        insert_link(&db, &parent, &thread("t-gemini", "gemini", Some("x")), at);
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
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).unwrap();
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
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).unwrap();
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
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).unwrap();
        assert!(links.is_empty());
    }

    const AT: &str = "2026-12-02T10:00:00.000Z";

    fn read_beside_an_odd_gemini_thread(name: &str, payload: &str) -> Vec<SessionLink> {
        read_beside_an_odd_thread(name, "gemini", payload)
    }

    fn read_beside_an_odd_thread(name: &str, provider: &str, payload: &str) -> Vec<SessionLink> {
        let dir = TempDir::new(name);
        let db = create_t3_db(&dir.db());
        insert_link(
            &db,
            &thread("t-parent", "claudeAgent", Some("parent")),
            &thread("t-qwen", "opencode", Some("ses_qwen")),
            AT,
        );
        db.execute(
            "insert into orchestration_v2_projection_provider_threads values ('t-odd', ?1, ?1, ?2)",
            params![provider, payload],
        )
        .unwrap();
        db.execute(
            "insert into orchestration_v2_projection_subagents values ('t-parent', 't-odd', ?1, 'app_owned', ?2)",
            params![provider, AT],
        )
        .unwrap();
        drop(db);
        read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT)
            .expect("one odd thread costs no link")
    }

    fn only_the_good_link() -> Vec<SessionLink> {
        vec![link(
            (Provider::OpenCode, "ses_qwen"),
            (Provider::Claude, "parent"),
        )]
    }

    #[test]
    fn a_numeric_id_of_an_ignored_provider_keeps_the_good_links() {
        assert_eq!(
            read_beside_an_odd_gemini_thread(
                "numeric-id",
                r#"{"nativeThreadRef":{"nativeId":12345}}"#
            ),
            only_the_good_link()
        );
    }

    #[test]
    fn malformed_json_in_an_ignored_thread_keeps_the_good_links() {
        assert_eq!(
            read_beside_an_odd_gemini_thread("malformed", "not json"),
            only_the_good_link()
        );
    }

    #[test]
    fn a_numeric_id_of_a_known_provider_keeps_the_good_link() {
        let links = read_beside_an_odd_thread(
            "known-numeric-id",
            "opencode",
            r#"{"nativeThreadRef":{"nativeId":12345}}"#,
        );
        assert!(links.contains(&only_the_good_link()[0]), "{links:?}");
    }

    #[test]
    fn malformed_json_in_a_known_thread_keeps_the_good_link() {
        let links = read_beside_an_odd_thread("known-malformed", "claudeAgent", "not json");
        assert_eq!(links, only_the_good_link());
    }

    #[test]
    fn an_empty_native_id_is_not_a_link() {
        let dir = TempDir::new("empty-id");
        let db = create_t3_db(&dir.db());
        insert_link(
            &db,
            &thread("t-parent", "claudeAgent", Some("")),
            &thread("t-qwen", "opencode", Some("ses_qwen")),
            AT,
        );
        insert_link(
            &db,
            &thread("t-other", "claudeAgent", Some("other")),
            &thread("t-blank", "opencode", Some("")),
            AT,
        );
        drop(db);
        let links = read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).unwrap();
        assert!(links.is_empty(), "{links:?}");
    }

    fn two_parents(name: &str, newer_first: bool) -> Vec<SessionLink> {
        let dir = TempDir::new(name);
        let db = create_t3_db(&dir.db());
        let child = thread("t-child", "opencode", Some("ses_child"));
        let older = (thread("t-zz-old", "claudeAgent", Some("old")), AT);
        let newer = (
            thread("t-aa-new", "claudeAgent", Some("new")),
            "2026-12-02T11:00:00.000Z",
        );
        let order = if newer_first {
            [newer, older]
        } else {
            [older, newer]
        };
        for (parent, at) in &order {
            insert_link(&db, parent, &child, at);
        }
        drop(db);
        read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).unwrap()
    }

    #[test]
    fn a_child_under_two_parents_lists_the_latest_updated_parent_last() {
        let expected = vec![
            link((Provider::OpenCode, "ses_child"), (Provider::Claude, "old")),
            link((Provider::OpenCode, "ses_child"), (Provider::Claude, "new")),
        ];
        assert_eq!(two_parents("order-a", true), expected);
        assert_eq!(two_parents("order-b", false), expected);
    }

    #[test]
    fn read_links_on_a_missing_file_is_an_error() {
        let dir = TempDir::new("missing");
        assert!(read_links(&dir.db(), utc("2026-11-30T00:00:00Z"), BUSY_TIMEOUT).is_err());
        assert!(!dir.db().exists());
    }
}
