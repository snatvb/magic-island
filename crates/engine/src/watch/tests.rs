use std::fs;
use std::sync::mpsc;
use std::sync::mpsc::Sender;
use std::time::UNIX_EPOCH;

use super::*;
use crate::tests::{
    TempRoot, movable_clock, null_attach, opencode_db_in, opencode_source, opus_line, prompt, utc,
    within,
};

fn claude_spec(root: &TempRoot) -> WatchSpec {
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    root.source(clock).watch_specs().remove(0).1
}

fn claude_watch(root: &TempRoot) -> (Watch, Sender<DataEvent>) {
    let (events, _) = mpsc::channel();
    let watch = Watch::attached(
        Provider::Claude,
        claude_spec(root),
        events.clone(),
        null_attach,
    );
    (watch, events)
}

fn opencode_watch(root: &TempRoot) -> (Watch, Sender<DataEvent>) {
    let db = opencode_db_in(root);
    let (events, _) = mpsc::channel();
    let (_, spec) = opencode_source(root, &db, "2026-11-25T10:05:00Z")
        .watch_specs()
        .into_iter()
        .find(|(provider, _)| *provider == Provider::OpenCode)
        .expect("the opencode watch is listed");
    let watch = Watch::attached(Provider::OpenCode, spec, events.clone(), null_attach);
    (watch, events)
}

fn answered_session(message_id: &str) -> String {
    format!(
        "{}\n{}",
        prompt("2026-11-25T10:03:00.000Z"),
        opus_line("2026-11-25T10:04:00.000Z", message_id, "end_turn")
    )
}

#[test]
fn a_folder_missing_at_start_is_attached_by_refresh_once_it_exists() {
    let root = TempRoot::missing("watch-attach-later");
    let (mut watch, events) = claude_watch(&root);
    assert!(watch.watcher.is_none());

    fs::create_dir_all(&root.path).unwrap();
    assert!(watch.refresh(&events));
    assert!(watch.watcher.is_some());
    assert!(!watch.refresh(&events));
}

#[test]
fn a_deleted_folder_is_detached_and_attached_again_when_it_returns() {
    let root = TempRoot::new("watch-delete-return");
    let (mut watch, events) = claude_watch(&root);
    assert!(watch.watcher.is_some());

    fs::remove_dir_all(&root.path).unwrap();
    assert!(watch.gone());
    assert!(!watch.refresh(&events));
    assert!(watch.watcher.is_none());

    fs::create_dir_all(&root.path).unwrap();
    assert!(watch.refresh(&events));
    assert!(watch.watcher.is_some());
}

#[test]
fn a_folder_with_another_birth_time_is_gone_and_attached_again() {
    let root = TempRoot::new("watch-other-birth");
    let (mut watch, events) = claude_watch(&root);
    assert!(!watch.gone());

    watch.birth = Some(UNIX_EPOCH);
    assert!(watch.gone());
    assert!(watch.refresh(&events));
    assert!(watch.watcher.is_some());
    assert_ne!(watch.birth, Some(UNIX_EPOCH));
}

#[test]
fn a_logs_folder_created_after_start_is_scanned_by_refresh() {
    let root = TempRoot::missing("watches-appear");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    let (events, _) = mpsc::channel();
    let mut watches = Watches::with_attach(source.watch_specs(), events, null_attach);

    root.write("p/s1.jsonl", &answered_session("msg_w1"), None);
    assert!(within(source.snapshot().today_usd, 0.0));

    watches.refresh(&mut source);
    assert!(
        within(source.snapshot().today_usd, 4.0),
        "{:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn a_recreated_logs_folder_is_detached_then_scanned_with_its_new_files() {
    let root = TempRoot::new("watches-recreate");
    root.write("p/s1.jsonl", &answered_session("msg_d1"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, _) = mpsc::channel();
    let mut watches = Watches::with_attach(source.watch_specs(), events, null_attach);
    assert!(within(source.snapshot().today_usd, 4.0));

    fs::remove_dir_all(&root.path).unwrap();
    watches.refresh(&mut source);

    fs::create_dir_all(&root.path).unwrap();
    root.write("p/s2.jsonl", &answered_session("msg_d2"), None);
    watches.refresh(&mut source);
    assert!(
        within(source.snapshot().today_usd, 8.0),
        "{:?}",
        source.snapshot().today_usd
    );
}

#[test]
fn an_opencode_watch_stays_attached_when_its_folder_goes() {
    let root = TempRoot::new("watch-opencode-gone");
    let (mut watch, events) = opencode_watch(&root);
    assert!(watch.watcher.is_some());

    fs::remove_dir_all(&root.path).unwrap();
    assert!(!watch.refresh(&events));
    assert!(
        watch.watcher.is_some(),
        "a folder-less opencode watch was detached"
    );
}

#[test]
fn an_opencode_watch_attached_later_asks_for_no_cold_scan() {
    let root = TempRoot::missing("watch-opencode-later");
    let (mut watch, events) = opencode_watch(&root);
    assert!(watch.watcher.is_none());

    fs::create_dir_all(&root.path).unwrap();
    assert!(
        !watch.refresh(&events),
        "the opencode watch asked for a cold scan"
    );
    assert!(watch.watcher.is_some());
}
