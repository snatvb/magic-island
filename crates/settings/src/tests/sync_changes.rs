use super::*;

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn lists(connect: &[&str], accept: &[&str]) -> SyncSettings {
    SyncSettings {
        connect: names(connect),
        accept: names(accept),
        ..SyncSettings::default()
    }
}

#[test]
fn sync_is_switched_on_unless_the_file_says_false() {
    for (written, enabled) in [
        ("", true),
        ("enabled = true", true),
        ("enabled = false", false),
        ("enabled = 0", true),
        ("enabled = \"false\"", true),
    ] {
        let sync = Settings::from_toml(&format!("[sync]\n{written}\n"))
            .unwrap()
            .sync;
        assert_eq!(sync.enabled, enabled, "{written}");
        let saved = with_sync("", &sync).unwrap();
        assert_eq!(saved.contains("enabled = false"), !enabled, "{saved}");
        assert!(!saved.contains("enabled = true"), "{saved}");
    }
}

#[test]
fn sync_is_on_when_it_is_enabled_and_has_a_machine() {
    for (sync, on) in [
        (lists(&["pc"], &[]), true),
        (lists(&[], &["pc"]), true),
        (lists(&[], &[]), false),
        (
            SyncSettings {
                enabled: false,
                ..lists(&["pc"], &["pc"])
            },
            false,
        ),
    ] {
        assert_eq!(sync.is_on(), on, "{sync:?}");
    }
}

#[test]
fn machines_are_the_dialled_ones_and_then_the_let_in_ones_each_once() {
    let sync = lists(&["Mac", "nas", "NAS"], &["laptop", "mac"]);
    assert_eq!(sync.machines(), names(&["Mac", "nas", "laptop"]));
}

#[test]
fn an_added_machine_is_dialled_and_let_in_when_others_are() {
    let mut outgoing = lists(&["pc"], &[]);
    assert_eq!(outgoing.add_machine(" Mac_1.local-net "), Ok(()));
    assert_eq!(outgoing, lists(&["pc", "Mac_1.local-net"], &[]));

    let mut both_ways = lists(&[], &["pc"]);
    assert_eq!(both_ways.add_machine("nas"), Ok(()));
    assert_eq!(both_ways, lists(&["nas"], &["pc", "nas"]));
}

#[test]
fn a_refused_machine_names_its_reason_and_changes_nothing() {
    use AddMachineError::{AlreadyListed, Empty, NotAMachineName};
    for (text, error) in [
        ("", Empty),
        ("  ", Empty),
        ("mac book", NotAMachineName),
        ("http://x", NotAMachineName),
        ("мак", NotAMachineName),
        ("a/b", NotAMachineName),
        ("MacBook-Pro", AlreadyListed),
        (" NAS ", AlreadyListed),
    ] {
        let mut sync = lists(&["macbook-pro"], &["nas"]);
        assert_eq!(sync.add_machine(text), Err(error), "{text}");
        assert_eq!(sync, lists(&["macbook-pro"], &["nas"]), "{text}");
    }
}

#[test]
fn a_removed_machine_leaves_both_lists_and_the_last_one_switches_sync_off() {
    let mut sync = SyncSettings {
        name: Some("pc".to_string()),
        ..lists(&["Mac", "nas"], &["mac"])
    };
    sync.remove_machine("MAC");
    assert_eq!((&sync.connect, &sync.accept), (&names(&["nas"]), &vec![]));
    sync.remove_machine("nas");
    assert!(!sync.is_on());
    assert_eq!(sync.name.as_deref(), Some("pc"));
}

#[test]
fn letting_machines_in_and_back_never_loses_one() {
    for (before, on, off) in [
        (
            lists(&[], &["pc"]),
            lists(&[], &["pc"]),
            lists(&["pc"], &[]),
        ),
        (
            lists(&["macbook-pro"], &[]),
            lists(&["macbook-pro"], &["macbook-pro"]),
            lists(&["macbook-pro"], &[]),
        ),
        (
            lists(&["mac"], &["nas"]),
            lists(&["mac"], &["mac", "nas"]),
            lists(&["mac", "nas"], &[]),
        ),
    ] {
        let mut sync = before.clone();
        sync.set_incoming(true);
        assert_eq!(sync, on, "on from {before:?}");
        assert!(sync.accepts_incoming());
        sync.set_incoming(false);
        assert_eq!(sync, off, "off from {on:?}");
        assert!(!sync.accepts_incoming());
        let mut straight_off = before;
        straight_off.set_incoming(false);
        assert_eq!(straight_off, off);
    }
}

#[test]
fn with_sync_writes_only_its_table_and_drops_it_when_default() {
    let base = "zebra = 1\n[agents]\nsessions_off = [\"codex\"]\nfuture = 1\n[sync]\nport = 5000\n";
    let sync = SyncSettings {
        enabled: false,
        name: Some("pc".to_string()),
        ..lists(&["mac"], &["nas"])
    };
    let written = with_sync(base, &sync).unwrap();
    assert_eq!(Settings::from_toml(&written).unwrap().sync, sync);
    for kept in ["zebra = 1", "sessions_off = [\"codex\"]", "future = 1"] {
        assert!(written.contains(kept), "{written}");
    }
    let cleared = with_sync(&written, &SyncSettings::default()).unwrap();
    assert!(!cleared.contains("[sync]"), "{cleared}");
    assert!(cleared.contains("zebra = 1"), "{cleared}");
    assert_eq!(with_sync("connect = ", &sync), None);
}

#[test]
fn an_unknown_key_of_the_table_is_dropped_on_save_like_in_agents() {
    let switches = AgentSwitches {
        sessions_off: ["codex".to_string()].into(),
        ..AgentSwitches::default()
    };
    let text = "[agents]\nfuture = 1\n[sync]\nfuture = 1\n";
    let saved = with_agent_switches(text, &switches).unwrap();
    assert_eq!(saved.matches("future").count(), 1, "{saved}");
    let saved = with_sync(&saved, &lists(&["mac"], &[])).unwrap();
    assert_eq!(saved.matches("future").count(), 0, "{saved}");
}
