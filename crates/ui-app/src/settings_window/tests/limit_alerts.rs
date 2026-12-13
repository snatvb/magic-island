use super::*;
use crate::AlertRowView;
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{LimitBar, LimitGroup};
use slint::platform::Key;

const PAGE: (usize, usize) = (880, 1100);
const SIDEBAR_WIDTH: f32 = 160.0;
const SWITCH_LEFT_EDGE: usize = 700;
const PILL_MIN_SIZE: usize = 20;
const CARD_PADDING: usize = 16;
const SIX_ALERTS: &str = "[limit_alerts]\nweek = [90, 80, 70, 60, 40, 10]\n";

struct Rig {
    window: AppWindow,
    panel: Rc<SettingsPanel>,
    _island: IslandWindow,
    path: PathBuf,
    _scratch: Scratch,
}

fn bar(kind: LimitKind) -> LimitBar {
    LimitBar {
        kind,
        remaining_percent: 50.0,
        time_left_percent: 50.0,
        verdict: PaceVerdict::OnTrack,
        resets_at: None,
    }
}

fn claude(kinds: Vec<LimitKind>) -> Vec<LimitGroup> {
    vec![LimitGroup::new(
        Provider::Claude,
        kinds.into_iter().map(bar).collect(),
    )]
}

fn five_hour_and_week() -> Vec<LimitGroup> {
    claude(vec![LimitKind::FiveHour, LimitKind::SevenDay])
}

fn rig(name: &str, file_text: Option<&str>, groups: Vec<LimitGroup>) -> Rig {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new(name);
    let path = match file_text {
        Some(text) => scratch.file(text),
        None => scratch.dir.join("settings.toml"),
    };
    let loaded = magic_island_store::load_settings(Some(&path));
    let switches = bridge::DisplaySwitches::new(SpeedWindowSwitches::default());
    *switches.hidden_limits.borrow_mut() = loaded.settings.panel_limits.clone();
    let latest = Arc::new(Mutex::new(Some(snapshot_of(groups))));
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches,
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(loaded.settings)),
        Some(path.clone()),
        events,
        latest,
    );
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    Rig {
        window,
        panel,
        _island: island,
        path,
        _scratch: scratch,
    }
}

fn snapshot_of(groups: Vec<LimitGroup>) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups: groups,
        ..snapshot_with(&[])
    }
}

fn rows(window: &AppWindow) -> Vec<AlertRowView> {
    state(window).get_limit_alert_rows().iter().collect()
}

fn labels(window: &AppWindow) -> Vec<String> {
    rows(window)
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

fn thresholds(row: &AlertRowView) -> Vec<i32> {
    row.thresholds.iter().collect()
}

fn status(window: &AppWindow) -> (String, bool) {
    let state = state(window);
    (state.get_status().to_string(), state.get_status_ok())
}

fn press(window: &AppWindow, key: char) {
    let text = SharedString::from(key);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn type_keys(window: &AppWindow, keys: &str) {
    for key in keys.chars() {
        press(window, key);
    }
    slint::platform::update_timers_and_animations();
}

fn type_then_enter(window: &AppWindow, keys: &str) {
    type_keys(window, keys);
    press(window, char::from(Key::Return));
    slint::platform::update_timers_and_animations();
}

fn page_pixels() -> Vec<slint::Rgb8Pixel> {
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(PAGE.0 as u32, PAGE.1 as u32)
}

fn is_green(pixel: &slint::Rgb8Pixel) -> bool {
    pixel.r.abs_diff(0x30) <= 4 && pixel.g.abs_diff(0xd1) <= 4 && pixel.b.abs_diff(0x58) <= 4
}

#[derive(Clone, Copy)]
struct Blob {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

fn flood(pixels: &[slint::Rgb8Pixel], seed: usize, seen: &mut [bool]) -> Blob {
    let width = PAGE.0;
    let mut blob = Blob {
        left: usize::MAX,
        right: 0,
        top: usize::MAX,
        bottom: 0,
    };
    let mut stack = vec![seed];
    seen[seed] = true;
    while let Some(index) = stack.pop() {
        let (x, y) = (index % width, index / width);
        blob.left = blob.left.min(x);
        blob.right = blob.right.max(x);
        blob.top = blob.top.min(y);
        blob.bottom = blob.bottom.max(y);
        let neighbours = [
            (x > 0).then(|| index - 1),
            (x + 1 < width).then(|| index + 1),
            (y > 0).then(|| index - width),
            (index + width < pixels.len()).then(|| index + width),
        ];
        for next in neighbours.into_iter().flatten() {
            if !seen[next] && is_green(&pixels[next]) {
                seen[next] = true;
                stack.push(next);
            }
        }
    }
    blob
}

fn is_card(pixel: &slint::Rgb8Pixel) -> bool {
    pixel.r.abs_diff(0x1c) <= 2 && pixel.g.abs_diff(0x1c) <= 2 && pixel.b.abs_diff(0x1e) <= 2
}

fn card_inner_right(pixels: &[slint::Rgb8Pixel], y: usize) -> usize {
    let row = &pixels[y * PAGE.0..(y + 1) * PAGE.0];
    row.iter().rposition(is_card).expect("the alerts card") - CARD_PADDING
}

fn alert_pills(pixels: &[slint::Rgb8Pixel]) -> Vec<Blob> {
    let mut seen = vec![false; pixels.len()];
    let mut pills = Vec::new();
    for seed in 0..pixels.len() {
        if seen[seed] || seed % PAGE.0 >= SWITCH_LEFT_EDGE || !is_green(&pixels[seed]) {
            continue;
        }
        let blob = flood(pixels, seed, &mut seen);
        if blob.bottom - blob.top >= PILL_MIN_SIZE && blob.right - blob.left >= PILL_MIN_SIZE {
            pills.push(blob);
        }
    }
    pills.sort_by_key(|pill| (pill.top, pill.left));
    pills
}

fn pill_rows(pills: &[Blob]) -> Vec<Vec<Blob>> {
    let mut rows: Vec<Vec<Blob>> = Vec::new();
    for pill in pills {
        match rows.last_mut() {
            Some(row) if row[0].top == pill.top => row.push(*pill),
            _ => rows.push(vec![*pill]),
        }
    }
    rows
}

fn alert_rows_on_page() -> Vec<Vec<Blob>> {
    pill_rows(&alert_pills(&page_pixels()))
}

fn centre_y(pill: &Blob) -> f32 {
    (pill.top + pill.bottom) as f32 / 2.0
}

fn plus_point(row: &[Blob]) -> (f32, f32) {
    let last = row.last().expect("a row with pills");
    (last.right as f32 + 18.0, centre_y(last))
}

fn mark_point(pill: &Blob) -> (f32, f32) {
    (pill.right as f32 - 16.0, centre_y(pill))
}

fn open_input_on(window: &AppWindow, row: usize) {
    let (x, y) = plus_point(&alert_rows_on_page()[row]);
    click(window, x, y);
}

#[test]
fn five_hours_and_week_always_show_and_month_when_reported_or_set() {
    let cases: [(Vec<LimitKind>, &str, Vec<&str>); 5] = [
        (
            vec![
                LimitKind::FiveHour,
                LimitKind::SevenDay,
                LimitKind::SevenDayModel("opus".to_string()),
            ],
            "zebra = 1\n",
            vec!["5h", "7d"],
        ),
        (
            vec![LimitKind::Month],
            "zebra = 1\n",
            vec!["5h", "7d", "30d"],
        ),
        (Vec::new(), "zebra = 1\n", vec!["5h", "7d"]),
        (
            Vec::new(),
            "[limit_alerts]\nmonth = [40]\n",
            vec!["5h", "7d", "30d"],
        ),
        (
            Vec::new(),
            "[limit_alerts]\nmonth = [50, 25]\n",
            vec!["5h", "7d"],
        ),
    ];
    for (kinds, settings, expected) in cases {
        let rig = rig("alerts-rows", Some(settings), claude(kinds));
        assert_eq!(labels(&rig.window), expected, "{settings}");
    }
}

#[test]
fn the_default_rows_show_50_and_25_and_a_plus() {
    let rig = rig("alerts-default", Some("zebra = 1\n"), five_hour_and_week());
    assert_eq!(rows(&rig.window).len(), 2);
    for row in rows(&rig.window) {
        assert_eq!(thresholds(&row), [50, 25]);
        assert!(row.can_add);
        assert!(!row.input_open);
    }
}

#[test]
fn limits_that_arrive_while_the_card_is_open_add_their_rows() {
    let rig = rig("alerts-arrive", Some("zebra = 1\n"), Vec::new());
    assert_eq!(labels(&rig.window), ["5h", "7d"]);
    rig.panel.limits_arrived(&claude(vec![LimitKind::Month]));
    assert_eq!(labels(&rig.window), ["5h", "7d", "30d"]);
}

#[test]
fn a_typed_threshold_is_added_in_order_and_saved() {
    let rig = rig("alerts-add", None, five_hour_and_week());
    open_input_on(&rig.window, 1);
    type_then_enter(&rig.window, "30");
    let week = &rows(&rig.window)[1];
    assert_eq!(thresholds(week), [50, 30, 25]);
    assert!(!week.input_open);
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(text.contains("week = [50, 30, 25]"), "{text}");
    let section = text.split("[limit_alerts]").nth(1).unwrap_or_default();
    assert_eq!(section.trim(), "week = [50, 30, 25]", "{text}");
    assert_eq!(status(&rig.window), ("✓ Saved".to_string(), true));
}

#[test]
fn a_threshold_written_with_a_percent_sign_or_spaces_is_accepted() {
    for typed in ["30%", " 30 "] {
        let rig = rig("alerts-spelling", Some("zebra = 1\n"), five_hour_and_week());
        open_input_on(&rig.window, 1);
        type_then_enter(&rig.window, typed);
        assert_eq!(thresholds(&rows(&rig.window)[1]), [50, 30, 25], "{typed:?}");
    }
}

#[test]
fn a_bad_or_repeated_threshold_keeps_the_input_open_and_says_why() {
    let cases = [
        ("0", "Enter a whole number from 1 to 99"),
        ("100", "Enter a whole number from 1 to 99"),
        ("abc", "Enter a whole number from 1 to 99"),
        ("50", "Already there"),
    ];
    for (typed, reason) in cases {
        let rig = rig("alerts-reject", Some("zebra = 1\n"), five_hour_and_week());
        open_input_on(&rig.window, 1);
        type_then_enter(&rig.window, typed);
        let week = &rows(&rig.window)[1];
        assert!(week.input_open && week.input_invalid, "{typed:?}");
        assert_eq!(thresholds(week), [50, 25], "{typed:?}");
        assert_eq!(
            status(&rig.window),
            (reason.to_string(), false),
            "{typed:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&rig.path).unwrap(),
            "zebra = 1\n",
            "{typed:?}"
        );
    }
}

#[test]
fn six_thresholds_hide_the_plus() {
    let rig = rig("alerts-six", Some(SIX_ALERTS), five_hour_and_week());
    let all = rows(&rig.window);
    assert!(all[0].can_add);
    assert!(!all[1].can_add);
    assert_eq!(alert_rows_on_page()[1].len(), 6);
}

#[test]
fn removing_both_thresholds_leaves_the_row_with_only_a_plus() {
    let rig = rig("alerts-remove", None, five_hour_and_week());
    let (x, y) = mark_point(&alert_rows_on_page()[1][0]);
    click(&rig.window, x, y);
    let (x, y) = mark_point(&alert_rows_on_page()[1][0]);
    click(&rig.window, x, y);
    let week = &rows(&rig.window)[1];
    assert!(thresholds(week).is_empty());
    assert!(week.can_add);
    assert!(
        std::fs::read_to_string(&rig.path)
            .unwrap()
            .contains("week = []")
    );
}

#[test]
fn escape_closes_the_input_and_saves_nothing() {
    let rig = rig("alerts-escape", None, five_hour_and_week());
    open_input_on(&rig.window, 1);
    type_keys(&rig.window, "40");
    press(&rig.window, char::from(Key::Escape));
    slint::platform::update_timers_and_animations();
    let week = &rows(&rig.window)[1];
    assert!(!week.input_open);
    assert_eq!(thresholds(week), [50, 25]);
    assert!(!rig.path.exists());
}

#[test]
fn a_plus_on_another_row_closes_the_open_input() {
    let rig = rig(
        "alerts-one-input",
        Some("zebra = 1\n"),
        five_hour_and_week(),
    );
    open_input_on(&rig.window, 1);
    open_input_on(&rig.window, 0);
    let all = rows(&rig.window);
    assert!(all[0].input_open);
    assert!(!all[1].input_open);
}

#[test]
fn six_pills_and_the_label_stay_inside_the_card() {
    let _rig = rig("alerts-fit", Some(SIX_ALERTS), five_hour_and_week());
    let pixels = page_pixels();
    let pills = alert_pills(&pixels);
    let inner_right = card_inner_right(&pixels, centre_y(&pills[0]) as usize);
    assert_eq!(pills.len(), 8);
    let rightmost = pills.iter().map(|pill| pill.right).max().unwrap();
    assert!(rightmost <= inner_right, "{rightmost} > {inner_right}");
}

type Spot = fn(&[Blob]) -> (f32, f32);

fn card_empty_point(row: &[Blob]) -> (f32, f32) {
    let inner_right = card_inner_right(&page_pixels(), centre_y(&row[0]) as usize);
    (inner_right as f32 - 4.0, centre_y(&row[0]))
}

fn page_margin_point(row: &[Blob]) -> (f32, f32) {
    (SIDEBAR_WIDTH + 8.0, centre_y(&row[0]))
}

fn row_label_point(row: &[Blob]) -> (f32, f32) {
    (row[0].left as f32 - 40.0, centre_y(&row[0]))
}

#[test]
fn a_click_outside_the_input_closes_it_and_saves_nothing() {
    let spots: [Spot; 3] = [card_empty_point, page_margin_point, row_label_point];
    for spot in spots {
        let rig = rig("alerts-click-away", None, five_hour_and_week());
        open_input_on(&rig.window, 1);
        type_keys(&rig.window, "40");
        let (x, y) = spot(&alert_rows_on_page()[1]);
        click(&rig.window, x, y);
        let week = &rows(&rig.window)[1];
        assert!(!week.input_open, "{x} {y}");
        assert_eq!(thresholds(week), [50, 25], "{x} {y}");
        assert!(!rig.path.exists(), "{x} {y}");
    }
}

#[test]
fn a_mark_on_another_row_closes_the_open_input() {
    let rig = rig("alerts-mark-away", None, five_hour_and_week());
    open_input_on(&rig.window, 1);
    type_keys(&rig.window, "40");
    let (x, y) = mark_point(&alert_rows_on_page()[0][0]);
    click(&rig.window, x, y);
    let week = &rows(&rig.window)[1];
    assert!(!week.input_open);
    assert_eq!(thresholds(week), [50, 25]);
}

#[test]
fn limits_arriving_while_typing_keep_the_typed_text() {
    let rig = rig(
        "alerts-arrive-typing",
        Some("zebra = 1\n"),
        five_hour_and_week(),
    );
    open_input_on(&rig.window, 1);
    type_keys(&rig.window, "3");
    rig.panel.limits_arrived(&claude(vec![
        LimitKind::FiveHour,
        LimitKind::SevenDay,
        LimitKind::Month,
    ]));
    rig.panel.limits_arrived(&five_hour_and_week());
    assert!(rows(&rig.window)[1].input_open);
    type_then_enter(&rig.window, "0");
    assert_eq!(thresholds(&rows(&rig.window)[1]), [50, 30, 25]);
}

#[test]
fn leaving_the_input_clears_its_rejected_message() {
    let leaves: [fn(&AppWindow); 2] = [
        |window| press(window, char::from(Key::Escape)),
        |window| {
            let (x, y) = page_margin_point(&alert_rows_on_page()[1]);
            click(window, x, y);
        },
    ];
    for leave in leaves {
        let rig = rig("alerts-stale", Some("zebra = 1\n"), five_hour_and_week());
        open_input_on(&rig.window, 1);
        type_then_enter(&rig.window, "50");
        assert_eq!(status(&rig.window), ("Already there".to_string(), false));
        leave(&rig.window);
        assert!(!rows(&rig.window)[1].input_open);
        assert_eq!(status(&rig.window), (String::new(), true));
    }
}
