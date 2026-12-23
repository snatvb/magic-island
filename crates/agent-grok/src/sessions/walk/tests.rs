use super::*;
use crate::sessions::GrokSpec;
use crate::sessions::fixture::{META, SESSION, TempHome, USAGE, at, set_modified};
use crate::sessions::folder::{META_FILE, USAGE_FILE};
use magic_island_domain::agent::{AgentSpec, HistoryRequest};

const LATER: &str = "2025c0de-0000-4000-8000-000000000003";

fn history_ids(home: &TempHome, since: DateTime<Utc>) -> (bool, Vec<String>) {
    let history = GrokSpec::new(home.path.clone())
        .history(HistoryRequest { since, cover: None })
        .unwrap();
    let mut walk = history.walk;
    let mut ids = Vec::new();
    walk.visit_all(&mut |session| ids.push(session.id().to_string()))
        .unwrap();
    (history.absent, ids)
}

#[test]
fn history_is_absent_without_a_sessions_folder() {
    let home = TempHome::new("grok-walk-absent");
    let (absent, ids) = history_ids(&home, at(-60));
    assert!(absent);
    assert!(ids.is_empty());
}

#[test]
fn history_visits_the_newest_folder_first_and_skips_the_old_ones() {
    let home = TempHome::new("grok-walk-order");
    let older = home.session_file(SESSION, META_FILE, META);
    set_modified(&older, at(0));
    let usage = home.session_file(SESSION, USAGE_FILE, USAGE);
    set_modified(&usage, at(0));
    let newer = home.session_file(LATER, META_FILE, META);
    set_modified(&newer, at(30));
    let ancient = home.session_file("2025c0de-0000-4000-8000-000000000004", META_FILE, META);
    set_modified(&ancient, at(-600));
    let (absent, ids) = history_ids(&home, at(-60));
    assert!(!absent);
    assert_eq!(ids, vec![LATER, SESSION]);
}

#[test]
fn history_skips_a_half_written_folder_and_keeps_walking() {
    let home = TempHome::new("grok-walk-broken");
    let healthy = home.session_file(SESSION, META_FILE, META);
    set_modified(&healthy, at(0));
    let broken = home.session_file(LATER, META_FILE, META);
    set_modified(&broken, at(30));
    home.session_file(LATER, USAGE_FILE, r#"{"turns":["#);
    let (_, ids) = history_ids(&home, at(-60));
    assert_eq!(ids, vec![SESSION]);
}
