use super::*;

fn stored(name: &str, connect: &[&str], accept: &[&str]) -> SyncSettings {
    let list = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    SyncSettings {
        name: (!name.is_empty()).then(|| name.to_string()),
        connect: list(connect),
        accept: list(accept),
        ..SyncSettings::default()
    }
}

fn merged(before: &SyncSettings, request: &InstallRequest) -> Result<SyncSettings, String> {
    with_request(before, request, Some("mini-pc\n".to_string()))
}

#[test]
fn the_name_is_the_asked_one_else_the_stored_one_else_the_host_name() {
    for (asked_name, before, name) in [
        (Some(" new "), "old", "new"),
        (None, "old", "old"),
        (None, "", "mini-pc"),
        (None, "bad/name", "mini-pc"),
    ] {
        let request = asked(asked_name, &["mac"]);
        let after = merged(&stored(before, &[], &[]), &request).unwrap();
        assert_eq!(after.name.as_deref(), Some(name));
    }
}

#[test]
fn a_name_that_cannot_be_used_is_refused_even_if_the_host_name_could() {
    let too_long = "n".repeat(65);
    for name in ["", " ", "a/b", too_long.as_str()] {
        let request = asked(Some(name), &["mac"]);
        let error = merged(&SyncSettings::default(), &request).unwrap_err();
        assert_eq!(error, NO_NAME, "{name}");
    }
    let nameless = with_request(&SyncSettings::default(), &accept_mac(), None);
    assert_eq!(nameless.unwrap_err(), NO_NAME);
}

#[test]
fn new_machines_are_added_to_accept_and_nothing_is_removed() {
    for (before, machines, connect, accept) in [
        (
            stored("", &[], &[]),
            vec!["mac", "pc"],
            vec![],
            vec!["mac", "pc"],
        ),
        (stored("", &[], &["mac"]), vec![], vec![], vec!["mac"]),
        (
            stored("", &[], &["mac"]),
            vec!["MAC", "pc"],
            vec![],
            vec!["mac", "pc"],
        ),
        (
            stored("", &["mac"], &[]),
            vec!["mac"],
            vec!["mac"],
            vec!["mac"],
        ),
        (
            stored("", &["pc"], &["mac"]),
            vec!["tab"],
            vec!["pc"],
            vec!["mac", "tab"],
        ),
    ] {
        let after = merged(&before, &asked(None, &machines)).unwrap();
        assert_eq!(after.connect, connect, "{machines:?}");
        assert_eq!(after.accept, accept, "{machines:?}");
    }
}

#[test]
fn the_first_install_needs_a_machine_that_may_connect() {
    let before = stored("", &[], &[]);
    assert_eq!(merged(&before, &asked(None, &[])), Err(NO_MACHINES.into()));
}

#[test]
fn a_server_that_only_connects_can_be_installed_again() {
    let after = merged(&stored("", &["mac"], &[]), &asked(None, &[])).unwrap();
    assert_eq!(after.connect, ["mac"]);
    assert!(after.accept.is_empty());
}

#[test]
fn a_text_that_is_not_a_machine_name_is_refused() {
    for machine in ["", "mac book", "mac,pc", "мак"] {
        let error = merged(&SyncSettings::default(), &asked(None, &["pc", machine])).unwrap_err();
        assert!(
            error.starts_with(&format!("not a machine name: \"{machine}\"")),
            "{error}"
        );
    }
}

#[test]
fn a_machine_cannot_accept_itself() {
    for machine in ["mini", "Mini-PC"] {
        let request = asked(Some("Mini"), &["mac", machine]);
        assert_eq!(
            merged(&SyncSettings::default(), &request).unwrap_err(),
            format!("{machine} is this machine; accept needs the names of your other machines")
        );
    }
}

#[test]
fn install_switches_sharing_on() {
    let off = SyncSettings {
        enabled: false,
        ..stored("mini", &[], &["mac"])
    };
    assert!(merged(&off, &asked(None, &[])).unwrap().enabled);
}
