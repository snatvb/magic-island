use super::*;

const LAST_WORDS: Duration = Duration::from_secs(2);

#[test]
fn without_wishes_two_protocols_part_after_one_round_trip_and_no_sooner_dial_follows() {
    for hello in [
        HELLO_WITH_ANOTHER_PROTOCOL,
        r#"{"hello":{"version":2,"name":"pc","icon":"desktop"}}"#,
    ] {
        for way in Way::both(|| {
            let mut setup = mac();
            setup.timings.refused = LONG;
            setup
        }) {
            let mut pc = Wire::greets(way.stream(), hello);
            let greeted = Instant::now();
            assert_eq!(pc.hears_until_the_end(), [HELLO_OF_MAC]);
            pc.stream.shutdown(Shutdown::Write).unwrap();
            way.island.wait_for_link(way.host, &failed(OLDER_THERE));
            assert!(greeted.elapsed() < LAST_WORDS);
            assert_stays(|| way.island.lookups());
            assert_eq!(way.island.events.all(), []);
        }
    }
}

#[test]
fn a_wish_made_after_a_meeting_is_sent_at_the_next_one_only() {
    for way in Way::both(mac) {
        let meet = || Wire::greets(way.stream(), HELLO_WITH_ANOTHER_PROTOCOL);
        let mut first = meet();
        assert_eq!(first.hears_until_the_end(), [HELLO_OF_MAC]);
        assert_eq!(way.wants("0.14.1"), Ok(()));
        drop(first);
        assert_eq!(meet().hears_until_the_end(), [HELLO_OF_MAC, WISH]);
        assert_eq!(meet().hears_until_the_end(), [HELLO_OF_MAC]);
        let asked = build_of(&way.island, way.host).unwrap().asked.unwrap();
        assert_eq!(asked.version, v("0.14.1"));
        way.island.wait_for_link(way.host, &failed(OLDER_THERE));
    }
}

#[test]
fn both_sides_can_want_an_update_at_one_meeting() {
    for way in Way::both(mac) {
        let mut first = Wire::greets(way.stream(), HELLO_WITH_ANOTHER_PROTOCOL);
        assert_eq!(first.hears_until_the_end(), [HELLO_OF_MAC]);
        assert_eq!(way.wants("0.14.1"), Ok(()));
        drop(first);

        let mut pc = Wire::greets(way.stream(), HELLO_WITH_ANOTHER_PROTOCOL);
        pc.says(WISH_FOR_US);
        assert_eq!(pc.hears_until_the_end(), [HELLO_OF_MAC, WISH]);
        let wish = asks("pc", "0.14.2");
        way.island.events.wait_for(&wish);
        assert_eq!(way.island.events.all(), [wish]);
        way.island.wait_for_link(way.host, &failed(OLDER_THERE));
    }
}

#[test]
fn of_endless_wishes_at_a_parting_only_the_first_is_told() {
    for way in Way::both(|| {
        let mut setup = mac();
        setup.timings.refused = LONG;
        setup
    }) {
        let mut pc = Wire::greets(way.stream(), HELLO_WITH_ANOTHER_PROTOCOL);
        while writeln!(pc.stream, "{WISH_FOR_US}").is_ok() {}
        way.island.wait_for_link(way.host, &failed(OLDER_THERE));
        assert_eq!(way.island.events.all(), [asks("pc", "0.14.2")]);
    }
}

#[test]
fn only_a_newer_version_in_a_wish_is_told_whatever_else_comes_at_a_parting() {
    let log = LogFile::open();
    let long = format!(
        r#"{{"update_wanted":{{"version":"{}"}}}}"#,
        "9".repeat(9_999)
    );
    let greets = HELLO_WITH_ANOTHER_PROTOCOL.replace("pc", "rude-pc");
    for way in Way::both(mac) {
        for line in [
            WISH,
            r#"{"update_wanted":{"version":"0.14.0"}}"#,
            WISH,
            r#"{"update_wanted":{"version":"0.14.2-rc1"}}"#,
            r#"{"update_wanted":{}}"#,
            r#"{"update_wanted":7}"#,
            r#"{"dance":{}}"#,
            "",
            &long,
        ] {
            let mut pc = Wire::greets(way.stream(), &greets);
            pc.says(line);
            assert_eq!(pc.hears_until_the_end(), [HELLO_OF_MAC], "{line}");
        }
        let mut pc = Wire::greets(way.stream(), &greets);
        pc.says(r#"{"update_wanted":{"version":"99.0.0","why":"a word of a later version"}}"#);
        let wish = asks("rude-pc", "99.0.0");
        way.island.events.wait_for(&wish);
        assert_eq!(way.island.events.all(), [wish]);
    }
    let refused = "rude-pc asks this machine to update to";
    assert_eq!(log.lines_with(refused), 2, "one for each island");
}

#[test]
fn a_silent_machine_is_left_after_two_seconds_and_holds_up_nobody() {
    for way in Way::both(mac) {
        let mut silent = Wire::greets(way.stream(), HELLO_WITH_ANOTHER_PROTOCOL);
        let greeted = Instant::now();
        assert_eq!(silent.hears_until_the_end(), [HELLO_OF_MAC]);
        if way.dialled.is_none() {
            let mut other = Peer::greet(way.incoming(), "tv");
            other.send_view(Default::default());
            way.island.events.wait_for(&view("tv", Default::default()));
            assert!(greeted.elapsed() < LAST_WORDS);
        }
        eventually("the end of the silent connection", || {
            silent.stream.write_all(b" ").is_err()
        });
        assert!(greeted.elapsed() >= LAST_WORDS - Duration::from_millis(100));
        assert!(greeted.elapsed() < LAST_WORDS * 3);
    }
}

#[test]
fn a_stop_cuts_a_parting_and_no_wish_is_told_after_it() {
    for way in Way::both(mac) {
        let mut silent = Wire::greets(way.stream(), HELLO_WITH_ANOTHER_PROTOCOL);
        assert_eq!(silent.hears_until_the_end(), [HELLO_OF_MAC]);
        way.island.hub.stop();
        let _ = writeln!(silent.stream, "{WISH_FOR_US}");
        way.island.wait_until_threads_end();
        assert_eq!(way.island.events.all(), []);
    }
}

#[test]
fn a_stop_waits_for_a_wish_that_is_being_told_at_a_parting() {
    let (release, released) = mpsc::channel::<()>();
    let (entered, entering) = mpsc::channel();
    let released = Mutex::new(released);
    let hold = move |_: &Hub, _: &Event| {
        entered.send(()).unwrap();
        let _ = released.lock().unwrap().recv_timeout(PATIENCE);
    };
    let port = local_listener().local_addr().unwrap();
    let island = mac().listens_on(port).reacts(hold).start();
    island.wait_until_it_listens();
    let mut pc = Wire::greets(
        TcpStream::connect(port).unwrap(),
        HELLO_WITH_ANOTHER_PROTOCOL,
    );
    pc.says(WISH_FOR_US);
    entering.recv_timeout(PATIENCE).unwrap();
    thread::scope(|scope| {
        let stopping = scope.spawn(|| island.hub.stop());
        thread::sleep(QUIET);
        assert!(!stopping.is_finished());
        release.send(()).unwrap();
        stopping.join().unwrap();
    });
    assert_eq!(island.events.all(), [asks("pc", "0.14.2")]);
}
