use super::*;

#[test]
fn a_limit_ring_choice_redraws_the_island_at_once() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("limit-ring-redraw");
    let path = scratch.file("session_filters = []\n");
    let mut snapshot = snapshot_with(&[]);
    snapshot.rings = LimitRings {
        five_hour: Some(LimitRing {
            kind: magic_island_domain::limits::LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        }),
        week: Some(LimitRing {
            kind: magic_island_domain::limits::LimitKind::SevenDay,
            used_percent: 20.0,
            time_left_percent: 100.0,
        }),
        fuller: Some(LimitRing {
            kind: magic_island_domain::limits::LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 100.0,
        }),
    };
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&Settings {
                share_rings: ShareRings::Money,
                share_period: SharePeriod::Week,
                limit_ring: LimitRingMode::Both,
                outer_ring: OuterRing::FiveHour,
                time_mark: TimeMark::On,
                ..Settings::default()
            })),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(Settings::default())),
        Some(path),
        events,
        Arc::new(Mutex::new(Some(snapshot))),
    );
    panel.choose_index("limit_ring", LimitRingMode::Both.index().into());
    assert!(island.get_ring_visible(), "Both did not show the ring slot");
    assert!(
        island.get_ring_has_inner(),
        "Both did not ask for the inner ring"
    );
    assert!(island.get_ring_known(), "Both hid the known five-hour side");
    panel.choose_index("limit_ring", LimitRingMode::Off.index().into());
    assert!(
        !island.get_ring_visible(),
        "Off left the ring in the island"
    );
    panel.choose_index("limit_ring", LimitRingMode::Week.index().into());
    assert!(island.get_ring_visible(), "Week hid the ring slot");
    assert!(
        !island.get_ring_has_inner(),
        "a single ring still draws the inner track"
    );
}

#[test]
fn a_time_mark_choice_redraws_the_island_at_once() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("time-mark-redraw");
    let path = scratch.file("session_filters = []\n");
    let mut snapshot = snapshot_with(&[]);
    snapshot.rings = LimitRings {
        five_hour: Some(LimitRing {
            kind: magic_island_domain::limits::LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 25.0,
        }),
        week: None,
        fuller: Some(LimitRing {
            kind: magic_island_domain::limits::LimitKind::FiveHour,
            used_percent: 60.0,
            time_left_percent: 25.0,
        }),
    };
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&Settings {
                share_rings: ShareRings::Money,
                share_period: SharePeriod::Week,
                limit_ring: LimitRingMode::Both,
                outer_ring: OuterRing::FiveHour,
                time_mark: TimeMark::On,
                ..Settings::default()
            })),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(Settings::default())),
        Some(path),
        events,
        Arc::new(Mutex::new(Some(snapshot))),
    );
    panel.choose_index("time_mark", TimeMark::On.index().into());
    assert!(island.get_ring_mark_known(), "On hid the time mark");
    assert_eq!(island.get_ring_mark(), 25.0);
    assert!(island.get_ring_mark_line(), "On hid the mark line");
    panel.choose_index("time_mark", TimeMark::Tint.index().into());
    assert!(
        island.get_ring_mark_known(),
        "Tint dropped the overrun mark"
    );
    assert!(!island.get_ring_mark_line(), "Tint left the mark line");
    panel.choose_index("time_mark", TimeMark::Off.index().into());
    assert!(
        !island.get_ring_mark_known(),
        "Off left the time mark in the island"
    );
}

#[test]
fn the_time_mark_control_starts_at_the_saved_choice_and_saves_each_click() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("time-mark-segments");
    let path = scratch.file("session_filters = []\ntime_mark = \"off\"\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "time_mark"),
        TimeMark::Off.index() as i32,
        "the file says Off and the control starts elsewhere"
    );
    state(&window).invoke_choice_changed("time_mark".into(), TimeMark::On.index() as i32);
    assert_eq!(panel.settings.borrow().time_mark, TimeMark::On);
    assert_eq!(
        panel.speed.choices().get(&TIME_MARK).index(),
        TimeMark::On.index()
    );
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("time_mark = \"on\""), "{saved}");
    state(&window).invoke_choice_changed("time_mark".into(), TimeMark::Off.index() as i32);
    assert_eq!(panel.settings.borrow().time_mark, TimeMark::Off);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("time_mark = \"off\""), "{saved}");
    assert!(
        events.try_recv().is_err(),
        "a render switch must not wake the data loop"
    );
}

#[test]
fn an_island_speed_choice_redraws_the_open_island_at_once() {
    use magic_island_domain::session::Provider;
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("speed-mode-island-redraw");
    let path = scratch.file("session_filters = []\n");
    let mut snapshot = snapshot_with(&[]);
    snapshot.collapsed = Collapsed::Running {
        providers: vec![Provider::Claude],
        total_usd: 2.0,
        count: 1,
    };
    snapshot.live_tokens_per_second = Some(240.0);
    snapshot.combined = Some(98.4);
    let (events, _received) = mpsc::channel();
    let chosen = Settings {
        show_speed: true,
        ..Settings::default()
    };
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&chosen)),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(chosen.clone())),
        Some(path),
        events,
        Arc::new(Mutex::new(Some(snapshot))),
    );
    panel.choose_index(
        "island_speed_mode",
        IslandSpeedMode::Throughput.index().into(),
    );
    assert_eq!(island.get_speed().to_string(), "240 t/s");
    panel.choose_index(
        "island_speed_mode",
        IslandSpeedMode::Combined.index().into(),
    );
    assert_eq!(
        island.get_speed().to_string(),
        "98 t/s",
        "the open island kept the throughput number after the click chose Combined"
    );
}

#[test]
fn a_settings_click_keeps_the_held_island_speed() {
    use magic_island_domain::session::Provider;
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("held-speed-click");
    let path = scratch.file("session_filters = []\n");
    let mut measured = snapshot_with(&[]);
    measured.collapsed = Collapsed::Running {
        providers: vec![Provider::Claude],
        total_usd: 2.0,
        count: 1,
    };
    measured.live_tokens_per_second = Some(240.0);
    let (events, _received) = mpsc::channel();
    let latest = Arc::new(Mutex::new(Some(measured.clone())));
    let chosen = Settings {
        show_speed: true,
        island_speed_mode: IslandSpeedMode::Throughput,
        ..Settings::default()
    };
    let data_loop = bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&chosen));
    let odometers = Rc::new(bridge::IslandOdometers::default());
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: data_loop.clone(),
            clock: fixed_clock(),
            odometers: Rc::clone(&odometers),
        },
        Rc::new(RefCell::new(chosen.clone())),
        Some(path),
        events,
        latest.clone(),
    );
    odometers.show_collapsed(&island, &data_loop.collapsed(&measured));
    assert_eq!(island.get_speed().to_string(), "240 t/s");
    let mut gap = measured.clone();
    gap.live_tokens_per_second = None;
    assert_eq!(
        data_loop.collapsed(&gap).speed,
        "240 t/s",
        "the data loop itself lost the number while the running session went quiet"
    );
    odometers.show_collapsed(&island, &data_loop.collapsed(&gap));
    *latest.lock().expect("the latest snapshot") = Some(gap.clone());
    panel.choose_index("limit_ring", LimitRingMode::Off.index().into());
    assert_eq!(
        island.get_speed().to_string(),
        "240 t/s",
        "clicking a ring setting blanked the number the island still holds"
    );
}
