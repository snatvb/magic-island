use super::*;

#[test]
fn a_linked_machine_hears_the_wish_and_every_change_of_our_update() {
    for way in Way::both(mac) {
        let mut pc = Wire::greets(way.stream(), HELLO_OF_AN_OLDER_PC);
        assert_eq!(pc.hears().as_deref(), Some(HELLO_OF_MAC));
        eventually("the link", || is_connected(&way.island, way.host));

        assert_eq!(way.wants("0.14.1"), Ok(()));
        assert_eq!(pc.hears().as_deref(), Some(WISH));
        let failed = UpdateStep::Failed(UpdateFailure::Signature);
        for (own, line) in [
            (
                progress("0.14.2", UpdateStep::Downloading),
                r#"{"update_state":{"step":"downloading","version":"0.14.2"}}"#,
            ),
            (
                progress("0.14.2", failed),
                r#"{"update_state":{"failure":"signature","step":"failed","version":"0.14.2"}}"#,
            ),
            (None, r#"{"update_state":null}"#),
        ] {
            way.island.hub.own_update(own);
            assert_eq!(pc.hears().as_deref(), Some(line));
            way.island.hub.own_update(own);
            way.island.hub.ask_usage(UsagePeriod::Days7);
            let next = pc.hears().unwrap();
            assert!(next.starts_with(r#"{"usage_wanted":"#), "{next}");
        }

        pc.says(WISH_FOR_US);
        way.island.events.wait_for(&asks("pc", "0.14.2"));
        pc.says(r#"{"update_state":{"version":"0.14.1","step":"installing"}}"#);
        let installing = progress("0.14.1", UpdateStep::Installing);
        let told = || build_of(&way.island, way.host).unwrap().progress;
        eventually("the step", || told() == installing);
        pc.says(r#"{"update_state":{"version":"0.14.1","step":"dancing"}}"#);
        eventually("an unknown step", || told().is_none());
        assert!(is_connected(&way.island, way.host));
    }
}

#[test]
fn a_machine_from_before_this_change_hears_nothing_about_updates() {
    for way in Way::both(mac) {
        let mut pc = Wire::greets(way.stream(), HELLO_OF_0_13_0);
        assert_eq!(pc.hears().as_deref(), Some(HELLO_OF_MAC));
        eventually("the link", || is_connected(&way.island, way.host));

        assert_eq!(build_of(&way.island, way.host), None);
        assert_eq!(way.wants("0.14.1"), Err(WishRefusal::NotReachable));
        let own = progress("0.14.2", UpdateStep::Downloading);
        way.island.hub.own_update(own);
        way.island.hub.ask_usage(UsagePeriod::Days7);
        let next = pc.hears().unwrap();
        assert!(next.starts_with(r#"{"usage_wanted":"#), "{next}");
    }
}

#[test]
fn an_update_that_began_between_the_greeting_and_the_link_is_told() {
    for way in Way::both(mac) {
        let stream = way.stream();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut hello = String::new();
        reader.read_line(&mut hello).unwrap();
        assert_eq!(hello.trim_end(), HELLO_OF_MAC);
        let own = progress("0.14.2", UpdateStep::Installing);
        way.island.hub.own_update(own);
        let mut pc = Wire { reader, stream };
        pc.says(HELLO_OF_AN_OLDER_PC);
        let expected = r#"{"update_state":{"step":"installing","version":"0.14.2"}}"#;
        assert_eq!(pc.hears().as_deref(), Some(expected));
    }
}

#[test]
fn two_islands_update_each_other_and_a_later_one_learns_the_state_from_the_hello() {
    for the_dialler_asks in [true, false] {
        let relay = Relay::start();
        let start = |name, version: &str| {
            let mut setup = Setup::new(name);
            setup.version = v(version);
            setup.takes_update = true;
            setup
        };
        let (dialler, listener) = if the_dialler_asks {
            ("0.14.1", "0.14.0")
        } else {
            ("0.14.0", "0.14.1")
        };
        let dials = |version| {
            start("mac", version)
                .dials("pc-host", relay.address)
                .start()
        };
        let listens = |version| start("pc", version).listens_behind(&relay).start();
        let (mac, pc) = (dials(dialler), listens(listener));
        let (asker, asked, host) = if the_dialler_asks {
            (&mac, &pc, "pc-host")
        } else {
            (&pc, &mac, "any")
        };
        eventually("the link", || is_connected(asker, host));
        let shown = || {
            let build = build_of(asker, host);
            machine_update(&asker.link_of(host), build.as_ref(), v("0.14.1"))
        };
        let running = |step| {
            let version = v("0.14.1");
            Some(MachineUpdate::Running { version, step })
        };
        assert_eq!(shown(), Some(MachineUpdate::Offered(v("0.14.1"))));
        assert_eq!(asker.hub.want(host, update_to("0.14.1")), Ok(()));
        let name = if the_dialler_asks { "mac" } else { "pc" };
        asked.events.wait_for(&asks(name, "0.14.1"));
        assert_eq!(shown(), running(None));
        let installing = progress("0.14.1", UpdateStep::Installing);
        asked.hub.own_update(installing);
        eventually("the step", || {
            shown() == running(Some(UpdateStep::Installing))
        });

        asked.hub.stop();
        eventually("the end of the link", || !is_connected(asker, host));
        assert_eq!(shown(), running(Some(UpdateStep::Installing)));
        let updated = if the_dialler_asks {
            listens("0.14.1")
        } else {
            dials("0.14.1")
        };
        eventually("the new version", || {
            is_connected(asker, host) && shown().is_none()
        });
        assert_eq!(build_of(asker, host).unwrap().asked, None);
        updated.hub.stop();
    }
}

#[test]
fn a_later_machine_learns_the_present_state_from_the_hello() {
    for way in Way::both(mac) {
        let own = progress("0.14.2", UpdateStep::Downloading);
        drop(way.stream());
        way.island.hub.own_update(own);
        let in_hello = r#""update":{"step":"downloading","version":"0.14.2"}}}"#;
        eventually("a hello with the state", || {
            let mut pc = Wire::greets(way.stream(), HELLO_OF_AN_OLDER_PC);
            pc.hears().is_some_and(|hello| hello.ends_with(in_hello))
        });
    }
}

#[test]
fn three_machines_of_three_versions_have_rows_of_their_own() {
    let (pc, pc_address) = peer_host();
    let nas = listener_on(Ipv6Addr::LOCALHOST);
    nas.set_nonblocking(true).unwrap();
    let mut setup = mac()
        .dials("pc-host", pc_address)
        .dials("nas-host", nas.local_addr().unwrap());
    setup.timings.refused = LONG;
    let island = setup.start();
    let mut pc = Wire::greets(dialled(&pc), HELLO_OF_AN_OLDER_PC);
    let newer = r#"{"hello":{"version":77,"name":"nas","app":"0.15.0","takes_update":true}}"#;
    let mut nas = Wire::greets(dialled(&nas), newer);
    assert_eq!(nas.hears_until_the_end(), [HELLO_OF_MAC]);
    eventually("both", || {
        is_connected(&island, "pc-host") && build_of(&island, "nas-host").is_some()
    });
    let nas_row = build_of(&island, "nas-host");
    pc.says(r#"{"update_state":{"version":"0.14.1","step":"downloading"}}"#);
    let downloading = progress("0.14.1", UpdateStep::Downloading);
    eventually("the step", || {
        build_of(&island, "pc-host").unwrap().progress == downloading
    });
    assert_eq!(build_of(&island, "nas-host"), nas_row);
    let nas_row = nas_row.unwrap();
    assert_eq!(nas_row.version, v("0.15.0"));
    assert!(nas_row.speaks_other_protocol && nas_row.progress.is_none());
    let refused = island.hub.want("nas-host", update_to("0.14.1"));
    assert_eq!(refused, Err(WishRefusal::NotReachable));
    assert_eq!(build_of(&island, "pc-host").unwrap().version, v("0.14.0"));
}

#[test]
fn refused_wishes_are_not_told_and_leave_one_line_per_link() {
    let log = LogFile::open();
    for (name, takes_update, own, reason) in [
        ("equal-pc", true, "0.14.2", "it already has 0.14.2"),
        ("deaf-pc", false, "0.14.1", "it takes no updates"),
    ] {
        let ways = Way::both(|| {
            let mut setup = mac();
            setup.version = v(own);
            setup.takes_update = takes_update;
            setup
        });
        for (links, way) in ways.into_iter().enumerate() {
            let mut pc = Peer::greet(way.stream(), name);
            for line in [WISH_FOR_US, WISH, WISH_FOR_US] {
                writeln!(pc.stream, "{line}").unwrap();
            }
            pc.stream
                .write_all(br#"{"update_wanted":{"version":"1.x"}}"#)
                .unwrap();
            pc.stream.write_all(b"\n").unwrap();
            pc.send_view(Default::default());
            let seen = view(name, Default::default());
            way.island.events.wait_for(&seen);
            assert_eq!(way.island.events.all(), [seen]);
            let line = format!("{name} asks this machine to update to 0.14.2: ignored, {reason}");
            assert_eq!(log.lines_with(&line), links + 1);
            assert_eq!(log.lines_with(&format!("{name} asks")), links + 1);
        }
    }
}
