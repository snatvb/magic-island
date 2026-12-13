use super::*;
use magic_island_domain::session::Provider;
use magic_island_island::SessionRow;

fn running_snapshot(tokens_per_second: Option<f64>) -> IslandSnapshot {
    let mut snapshot = snapshot_with(&[]);
    snapshot.collapsed = Collapsed::Running {
        providers: vec![Provider::Claude],
        total_usd: 1.0,
        count: 1,
    };
    snapshot.live_tokens_per_second = tokens_per_second;
    snapshot
}

fn running_row_snapshot(tokens_per_second: Option<f64>) -> IslandSnapshot {
    let mut snapshot = running_snapshot(None);
    snapshot.rows = vec![SessionRow {
        tokens_per_second,
        running_since: Some(fixed_clock()()),
        ..SessionRow::new(Provider::Claude, "magic-island")
    }];
    snapshot
}

fn speed_panel(
    island: &IslandWindow,
    path: &Path,
    snapshot: IslandSnapshot,
) -> (Rc<SettingsPanel>, bridge::DisplaySwitches) {
    let settings = magic_island_store::load_settings(Some(path)).settings;
    let switches = bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&settings));
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches: switches.clone(),
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(settings)),
        Some(path.to_path_buf()),
        events,
        Arc::new(Mutex::new(Some(snapshot))),
    );
    (panel, switches)
}

fn attach(panel: &Rc<SettingsPanel>) -> AppWindow {
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    window
}

#[test]
fn a_new_island_speed_window_does_not_keep_the_old_windows_speed() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island");
    let scratch = Scratch::new("speed-hold-island");
    let path =
        scratch.file("session_filters = []\nshow_speed = true\nisland_speed_window = \"60s\"\n");
    let (panel, switches) = speed_panel(&island, &path, running_snapshot(Some(98.4)));
    let window = attach(&panel);
    let before = switches.collapsed(&running_snapshot(Some(98.4))).speed;
    state(&window)
        .invoke_choice_changed("island_speed_window".into(), SpeedWindow::S5.index().into());
    let after = switches.collapsed(&running_snapshot(None)).speed;
    assert_eq!(before, "98 t/s");
    assert_eq!(
        after, "",
        "after a switch to 5 s, an empty 5 s speed still shows the 60 s value"
    );
}

#[test]
fn a_new_row_speed_window_does_not_keep_the_old_windows_speed() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island");
    let scratch = Scratch::new("speed-hold-row");
    let path =
        scratch.file("session_filters = []\nshow_speed = true\nrow_speed_window = \"60s\"\n");
    let (panel, switches) = speed_panel(&island, &path, running_row_snapshot(Some(98.4)));
    let window = attach(&panel);
    let before = switches
        .expanded(&running_row_snapshot(Some(98.4)), fixed_clock()())
        .rows[0]
        .speed
        .to_string();
    state(&window).invoke_choice_changed("row_speed_window".into(), SpeedWindow::S5.index().into());
    let after = switches
        .expanded(&running_row_snapshot(None), fixed_clock()())
        .rows[0]
        .speed
        .to_string();
    assert_eq!(before, "98 t/s");
    assert_eq!(
        after, "",
        "after a switch to 5 s, an empty 5 s row speed still shows the 60 s value"
    );
}
