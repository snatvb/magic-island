use super::*;
use magic_island_domain::session::Provider;

#[test]
fn the_outer_ring_choice_swaps_the_island_at_once() {
    use magic_island_domain::limits::LimitKind;
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("k10-outer-redraw");
    let path = scratch.file("session_filters = []\n");
    let mut snapshot = snapshot_with(&[]);
    snapshot.rings = LimitRings {
        five_hour: Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 96.0,
            time_left_percent: 100.0,
        }),
        week: Some(LimitRing {
            kind: LimitKind::SevenDay,
            used_percent: 30.0,
            time_left_percent: 100.0,
        }),
        fuller: Some(LimitRing {
            kind: LimitKind::FiveHour,
            used_percent: 96.0,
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
    let five_outside = (island.get_ring_left(), island.get_ring_tone());
    panel.choose_index("outer_ring", OuterRing::Week.index().into());
    let week_outside = (
        island.get_ring_left(),
        island.get_ring_tone(),
        island.get_ring_inner_left(),
        island.get_ring_inner_tone(),
    );
    assert_eq!(five_outside, (4.0, 2));
    assert_eq!(week_outside, (70.0, 0, 4.0, 2));
}

#[test]
fn the_speed_control_starts_at_the_saved_choice() {
    magic_island_ui_kit::test_platform::install();
    for (text, chosen) in [
        ("", 0),
        ("show_speed = true\n", 1),
        ("show_speed = \"on\"\n", 0),
    ] {
        let scratch = Scratch::new("k10-speed-start");
        let path = scratch.file(text);
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = AppWindow::new().expect("settings window on the software platform");
        window.set_page(Page::Settings);
        panel.attach(&window);
        assert_eq!(state(&window).get_show_speed(), chosen, "{text:?}");
    }
}

#[test]
fn a_speed_choice_reaches_the_island_the_rows_and_the_file_at_once() {
    use magic_island_island::SessionRow;
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("k10-speed-redraw");
    let path = scratch.file("session_filters = []\n");
    let mut snapshot = snapshot_with(&[]);
    snapshot.collapsed = Collapsed::Running {
        providers: vec![Provider::Claude],
        total_usd: 2.0,
        count: 1,
    };
    snapshot.live_tokens_per_second = Some(240.0);
    snapshot.rows = vec![SessionRow {
        model: "qwen3.8-flash-next".to_string(),
        cost_usd: 2.0,
        tokens_per_second: Some(240.0),
        running_since: Some(fixed_clock()()),
        last_activity: Some(fixed_clock()()),
        ..SessionRow::new(Provider::Claude, "magic-island")
    }];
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
        Some(path.clone()),
        events,
        Arc::new(Mutex::new(Some(snapshot))),
    );
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    state(&window).invoke_show_speed_changed(1);
    assert!(panel.settings.borrow().show_speed);
    assert!(panel.speed.shown());
    assert_eq!(island.get_speed().to_string(), "240 t/s");
    assert_eq!(
        island.get_rows().row_data(0).unwrap().speed.to_string(),
        "240 t/s"
    );
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("show_speed = true"), "{saved}");
    assert!(saved.contains("session_filters = []"), "{saved}");
    state(&window).invoke_show_speed_changed(0);
    assert_eq!(island.get_speed().to_string(), "");
    assert_eq!(island.get_rows().row_data(0).unwrap().speed.to_string(), "");
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("show_speed = false"), "{saved}");
    assert_eq!(saved.matches("show_speed").count(), 1, "{saved}");
}

#[test]
fn a_rings_choice_redraws_the_open_panel_at_once() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new("rings-redraw");
    let path = scratch.file("session_filters = []\n");
    let mut snapshot = snapshot_with(&[]);
    snapshot.week_usd = 5.0;
    snapshot.week_models = vec![magic_island_island::Share {
        label: "opus".to_string(),
        provider: Provider::Claude,
        usd: 5.0,
        tokens: 0,
    }];
    snapshot.week_agents = vec![magic_island_island::Share {
        label: "Claude".to_string(),
        provider: Provider::Claude,
        usd: 5.0,
        tokens: 0,
    }];
    let latest = Arc::new(Mutex::new(Some(snapshot)));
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
        latest.clone(),
    );
    panel.choose_index("share_rings", ShareRings::Money.index().into());
    assert!(island.get_shares_visible());
    panel.choose_index("share_rings", ShareRings::Off.index().into());
    assert!(
        !island.get_shares_visible(),
        "Off did not hide the open panel's rings"
    );
    panel.choose_index("share_rings", ShareRings::Money.index().into());
    panel.choose_index("share_period", SharePeriod::Month.index().into());
    assert!(
        !island.get_shares_visible(),
        "a month the ledger has not filled must not draw rings"
    );
    {
        let mut held = latest.lock().expect("the latest snapshot");
        let month = held.as_mut().expect("a snapshot to fill the month of");
        month.month_usd = Some(7.0);
        month.month_models = vec![magic_island_island::Share {
            label: "opus".to_string(),
            provider: Provider::Claude,
            usd: 7.0,
            tokens: 0,
        }];
        month.month_agents = vec![magic_island_island::Share {
            label: "Claude".to_string(),
            provider: Provider::Claude,
            usd: 7.0,
            tokens: 0,
        }];
    }
    panel.choose_index("share_period", SharePeriod::Month.index().into());
    assert!(
        island.get_shares_visible(),
        "a filled month must draw rings on the open panel"
    );
    assert_eq!(
        island
            .get_agent_legend()
            .row_data(0)
            .expect("an agent legend row")
            .label
            .to_string(),
        "Claude"
    );
    assert_eq!(panel.status.borrow().0, "✓ Saved");
}

fn pointer_cursor() -> MouseCursorInner {
    MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
}

fn arrow_cursor() -> MouseCursorInner {
    MouseCursorInner::BuiltIn(BuiltInMouseCursor::Default)
}

#[test]
fn an_active_segment_shows_the_pointer_and_a_dimmed_one_the_arrow() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("active-segment-cursor");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(window.get_period_segment_cursor(), pointer_cursor());
    set_choice_dimmed(&window, "share_period", true);
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(880, 2600);
    assert_eq!(window.get_period_segment_cursor(), arrow_cursor());
}

#[test]
fn the_add_action_shows_the_pointer_cursor() {
    magic_island_ui_kit::test_platform::install();
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Prices);
    assert_eq!(window.get_add_cursor(), pointer_cursor());
}

#[test]
fn the_reset_action_shows_the_pointer_cursor() {
    magic_island_ui_kit::test_platform::install();
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    assert_eq!(window.get_reset_cursor(), pointer_cursor());
}
