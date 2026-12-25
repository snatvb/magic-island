use super::*;
use magic_island_settings::MachineIcon;

const HOST: &str = "macbook-pro";

fn connected(name: &str, last_change: Option<Instant>) -> LinkStatus {
    connected_taking(name, last_change, true)
}

fn connected_taking(name: &str, last_change: Option<Instant>, takes_icon: bool) -> LinkStatus {
    LinkStatus::Connected {
        name: name.to_string(),
        icon: MachineIcon::Gamepad,
        takes_icon,
        takes_name: false,
        renaming_to: None,
        last_change,
    }
}

fn failed(reason: &str) -> LinkStatus {
    LinkStatus::Failed {
        reason: reason.to_string(),
    }
}

#[test]
fn a_machine_says_how_its_link_is_doing() {
    use MachineTone::{Bad, Good, Quiet};
    for (link, we_connect, title, state, tone) in [
        (None, true, HOST, "", Quiet),
        (Some(LinkStatus::Waiting), true, HOST, "Connecting…", Quiet),
        (
            Some(LinkStatus::Waiting),
            false,
            HOST,
            "Waiting for it to connect",
            Quiet,
        ),
        (
            Some(failed("no route")),
            true,
            HOST,
            "Cannot connect · no route",
            Bad,
        ),
        (
            Some(connected("MacBook-Pro", None)),
            true,
            "MacBook-Pro",
            "Connected",
            Good,
        ),
        (
            Some(connected("mac", None)),
            false,
            "mac",
            "Connected · macbook-pro",
            Good,
        ),
    ] {
        let view = machine_view(HOST, we_connect, link.as_ref(), None, Instant::now());
        let shown = (view.title.as_str(), view.state.as_str(), view.tone);
        assert_eq!(shown, (title, state, tone), "{link:?} {we_connect}");
        assert_eq!(view.host, HOST);
        let shown_icon = if tone == Good { "gamepad" } else { "" };
        assert_eq!(view.icon, shown_icon, "{link:?}");
        assert_eq!(view.takes_icon, tone == Good, "{link:?}");
    }
    let older = connected_taking("mac", None, false);
    assert!(!machine_view(HOST, true, Some(&older), None, Instant::now()).takes_icon);
}

#[test]
fn a_machine_on_its_way_to_a_new_name_says_so_quietly_under_the_old_one() {
    for (takes_name, renaming_to, state, tone) in [
        (true, None, "Connected · macbook-pro", MachineTone::Good),
        (true, Some("mini"), "Renaming to mini…", MachineTone::Quiet),
        (false, None, "Connected · macbook-pro", MachineTone::Good),
    ] {
        let link = LinkStatus::Connected {
            name: "mac".to_string(),
            icon: MachineIcon::Gamepad,
            takes_icon: true,
            takes_name,
            renaming_to: renaming_to.map(str::to_string),
            last_change: None,
        };
        let view = machine_view(HOST, true, Some(&link), None, Instant::now());
        assert_eq!((view.state.as_str(), view.tone), (state, tone));
        assert_eq!((view.title.as_str(), view.takes_name), ("mac", takes_name));
    }
}

#[test]
fn the_last_change_is_told_in_seconds_then_minutes_then_hours() {
    let change = Instant::now();
    for (seconds, ago) in [
        (0, "0 s ago"),
        (12, "12 s ago"),
        (59, "59 s ago"),
        (60, "1 min ago"),
        (3599, "59 min ago"),
        (3600, "1 h ago"),
        (100 * 3600, "100 h ago"),
    ] {
        let now = change + Duration::from_secs(seconds);
        for (name, ending) in [(HOST, ""), ("mac", " · macbook-pro")] {
            let link = connected(name, Some(change));
            assert_eq!(
                machine_view(HOST, true, Some(&link), None, now).state,
                format!("Connected · last change {ago}{ending}"),
            );
        }
    }
}

#[test]
fn the_incoming_note_follows_the_switch_and_the_port() {
    let reason = "address in use".to_string();
    for (accepts, listener, text, failed) in [
        (false, None, INCOMING_HINT, false),
        (false, Some(ListenerStatus::Off), INCOMING_HINT, false),
        (
            true,
            None,
            "It will listen on port 5000 once sync is on",
            false,
        ),
        (
            true,
            Some(ListenerStatus::Waiting),
            "Opening port 5000",
            false,
        ),
        (true, Some(ListenerStatus::Off), "Opening port 5000", false),
        (
            true,
            Some(ListenerStatus::Listening),
            "Listening on port 5000",
            false,
        ),
        (
            true,
            Some(ListenerStatus::Failed { reason }),
            "Cannot open port 5000 · address in use",
            true,
        ),
    ] {
        let mut sync = SyncSettings {
            port: Some(5000),
            connect: vec![HOST.to_string()],
            ..SyncSettings::default()
        };
        sync.set_incoming(accepts);
        let note = incoming_note(&sync, listener.as_ref());
        assert_eq!(
            (note.text.as_str(), note.failed),
            (text, failed),
            "{accepts} {listener:?}"
        );
    }
}

#[test]
fn a_name_is_asked_for_only_when_sync_needs_it() {
    const NEEDED: &str = "Needed to connect";
    for (enabled, machines, name, warning) in [
        (true, 1, None, NEEDED),
        (true, 1, Some("a/b"), NEEDED),
        (true, 1, Some("pc"), ""),
        (true, 0, None, ""),
        (false, 1, None, ""),
    ] {
        let sync = SyncSettings {
            enabled,
            name: name.map(str::to_string),
            connect: vec![HOST.to_string(); machines],
            ..SyncSettings::default()
        };
        assert_eq!(name_warning(&sync), warning, "{sync:?}");
    }
}

#[test]
fn each_refusal_has_its_own_words() {
    use AddMachineError::{AlreadyListed, Empty, NotAMachineName};
    for (text, error, words) in [
        ("  ", Empty, "Type a name"),
        (
            " mac book ",
            NotAMachineName,
            "Not a machine name: mac book",
        ),
        ("mac", AlreadyListed, "mac is already in the list"),
    ] {
        assert_eq!(refusal_text(text, error), words);
    }
}
