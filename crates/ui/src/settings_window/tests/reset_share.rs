use super::*;
use magic_island_domain::session::Provider;

#[test]
fn reset_position_writes_the_default_position_to_the_file() {
    let scratch = Scratch::new("reset-position");
    let path = scratch.file(OPUS_OWN);
    let dragged = Position {
        monitor: None,
        placement: Placement::Free { x: 5, y: 6 },
    };
    magic_island_store::save_position(&path, &dragged).unwrap();
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.reset_position();
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.position, Position::default());
    assert!(back.prices.contains_key("claude-opus-5"));
    assert_eq!(panel.settings.borrow().position, Position::default());
}

#[test]
fn a_share_rings_choice_shares_the_mode_and_keeps_the_rest_of_the_file() {
    let scratch = Scratch::new("share-rings");
    let path = scratch.file("session_filters = []\nstart_hidden = true\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.choose_index("share_rings", ShareRings::Tokens.index().into());
    assert_eq!(
        panel
            .rings
            .switches
            .speed
            .choices()
            .get(&SHARE_RINGS)
            .index(),
        ShareRings::Tokens.index()
    );
    assert_eq!(panel.settings.borrow().share_rings, ShareRings::Tokens);
    let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back.share_rings, ShareRings::Tokens);
    assert_eq!(back.share_period, SharePeriod::Week);
    assert_eq!(back.session_filters, Vec::<String>::new());
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("start_hidden = true"),
        "the unknown key was lost: {}",
        std::fs::read_to_string(&path).unwrap()
    );
}

#[test]
fn a_period_choice_shares_the_period_and_saves_both_keys() {
    let scratch = Scratch::new("share-period");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.choose_index("share_period", SharePeriod::Month.index().into());
    assert_eq!(
        panel
            .rings
            .switches
            .speed
            .choices()
            .get(&SHARE_PERIOD)
            .index(),
        SharePeriod::Month.index()
    );
    assert_eq!(panel.settings.borrow().share_period, SharePeriod::Month);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("share_period = \"month\""), "{text}");
    assert!(text.contains("share_rings = \"money\""), "{text}");
    let back = Settings::from_toml(&text).unwrap();
    assert_eq!(back.share_period, SharePeriod::Month);
    assert_eq!(back.share_rings, ShareRings::Money);
}

#[test]
fn a_broken_file_reports_that_the_share_rings_choice_was_not_saved() {
    let scratch = Scratch::new("share-rings-broken");
    let path = scratch.file("session_filters = 5\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.choose_index("share_rings", ShareRings::Off.index().into());
    assert_eq!(
        panel
            .rings
            .switches
            .speed
            .choices()
            .get(&SHARE_RINGS)
            .index(),
        ShareRings::Off.index()
    );
    assert_eq!(panel.settings.borrow().share_rings, ShareRings::Off);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "session_filters = 5\n"
    );
    let status = panel.status.borrow();
    assert!(!status.1, "{}", status.0);
    assert!(status.0.starts_with("Not saved: "), "{}", status.0);
}

#[test]
fn the_limits_from_control_starts_at_the_saved_source_and_saves_each_click() {
    crate::test_platform::install();
    let scratch = Scratch::new("limits-from-segments");
    let path = scratch.file("session_filters = []\nlimits_from = \"claude\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "limits_from"),
        LimitsFrom::Agent(Provider::Claude).index() as i32,
        "the file says Claude and the control starts elsewhere"
    );
    for (index, source, word) in [
        (0, LimitsFrom::MostSpent, "most_spent"),
        (1, LimitsFrom::Agent(Provider::Claude), "claude"),
        (2, LimitsFrom::Agent(Provider::OpenCode), "opencode"),
        (3, LimitsFrom::Agent(Provider::Codex), "codex"),
    ] {
        state(&window).invoke_choice_changed("limits_from".into(), index);
        assert_eq!(
            panel.settings.borrow().limits_from,
            source,
            "segment {index}"
        );
        assert_eq!(
            panel.rings.switches.speed.choices().get(&LIMITS_FROM),
            source,
            "segment {index}"
        );
        assert_eq!(
            choice_selected(&window, "limits_from"),
            index,
            "segment {index} did not move the highlight"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(&format!("limits_from = \"{word}\"")),
            "segment {index}: {text}"
        );
        assert_eq!(
            Settings::from_toml(&text).unwrap().limits_from,
            source,
            "segment {index}"
        );
    }
}

#[test]
fn the_limit_ring_control_starts_at_the_saved_choice_and_saves_each_click() {
    crate::test_platform::install();
    let scratch = Scratch::new("limit-ring-segments");
    let path = scratch.file("session_filters = []\nlimit_ring = \"week\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "limit_ring"),
        LimitRingMode::Week.index() as i32,
        "the file says Week and the control starts elsewhere"
    );
    for (index, mode, word) in [
        (0, LimitRingMode::Both, "both"),
        (1, LimitRingMode::FiveHour, "five_hour"),
        (2, LimitRingMode::Week, "week"),
        (3, LimitRingMode::Fuller, "fuller"),
        (4, LimitRingMode::Off, "off"),
    ] {
        state(&window).invoke_choice_changed("limit_ring".into(), index);
        assert_eq!(panel.settings.borrow().limit_ring, mode, "segment {index}");
        assert_eq!(
            panel.rings.switches.speed.choices().get(&LIMIT_RING),
            mode,
            "segment {index}"
        );
        assert_eq!(
            choice_selected(&window, "limit_ring"),
            index,
            "segment {index} did not move the highlight"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(&format!("limit_ring = \"{word}\"")),
            "segment {index}: {text}"
        );
        assert_eq!(
            Settings::from_toml(&text).unwrap().limit_ring,
            mode,
            "segment {index}"
        );
    }
}

#[test]
fn the_outer_ring_control_starts_at_the_saved_choice_and_saves_its_click() {
    crate::test_platform::install();
    let scratch = Scratch::new("outer-ring");
    let path = scratch.file("outer_ring = \"week\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "outer_ring"),
        OuterRing::Week.index() as i32,
        "the file says Week and the control starts elsewhere"
    );
    state(&window).invoke_choice_changed("outer_ring".into(), 0);
    assert_eq!(panel.settings.borrow().outer_ring, OuterRing::FiveHour);
    assert_eq!(
        panel.rings.switches.speed.choices().get(&OUTER_RING),
        OuterRing::FiveHour
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("outer_ring = \"five_hour\""), "{text}");
    assert!(
        !text.contains("limit_ring"),
        "one control wrote the other key: {text}"
    );
    assert_eq!(
        choice_selected(&window, "outer_ring"),
        0,
        "the control did not move the highlight"
    );
}

#[test]
fn the_outer_ring_control_goes_dim_while_the_island_shows_one_ring() {
    crate::test_platform::install();
    let scratch = Scratch::new("outer-ring-dimmed");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert!(
        !choice_dimmed(&window, "outer_ring"),
        "Outer ring starts dim although the island shows both"
    );
    state(&window).invoke_choice_changed("limit_ring".into(), 3);
    assert!(
        choice_dimmed(&window, "outer_ring"),
        "Outer ring stayed live while the island shows one ring"
    );
    state(&window).invoke_choice_changed("limit_ring".into(), 0);
    assert!(
        !choice_dimmed(&window, "outer_ring"),
        "Outer ring stayed dim after the island went back to both"
    );
}
