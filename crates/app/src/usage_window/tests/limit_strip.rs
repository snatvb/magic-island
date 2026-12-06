use super::*;
use crate::UsageLimit;

pub(super) fn limit_groups() -> Vec<LimitGroup> {
    vec![LimitGroup {
        provider: Provider::Claude,
        bars: vec![
            bar(LimitKind::FiveHour, 89.0, 25.0, "2026-12-04T13:26:00Z"),
            bar(LimitKind::SevenDay, 64.0, 60.0, "2026-12-08T12:00:00Z"),
            bar(
                LimitKind::SevenDayModel("fable".to_string()),
                42.0,
                40.0,
                "2026-12-06T12:30:00Z",
            ),
        ],
    }]
}

fn strip_limits(window: &AppWindow, index: usize) -> ModelRc<UsageLimit> {
    let groups = state(window).get_limit_groups();
    groups.row_data(index).expect("a limit group").limits
}

fn window_with_limits(groups: &[LimitGroup]) -> (AppWindow, UsageHandle) {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, groups, clock());
    (window, handle)
}

#[test]
fn the_strip_shows_one_compact_item_per_limit_bar() {
    let (window, _) = window_with_limits(&limit_groups());
    let limits = strip_limits(&window, 0);
    assert_eq!(limits.row_count(), 3);
    let five = limits.row_data(0).expect("the 5 h item");
    assert_eq!(five.name, "5 h");
    assert_eq!(five.resets, "26m");
    assert_eq!(five.left_line, "89 % left · +11 % in 26m");
    assert_eq!(five.remaining, 89.0);
    assert_eq!(five.time_left, 25.0);
    assert!(!five.low);
    assert_eq!(limits.row_data(1).expect("the week item").name, "Week");
    let model = limits.row_data(2).expect("the model week item");
    assert_eq!(model.name, "Week · Fable");
    assert_eq!(model.resets, "1d 23h");
    assert_eq!(model.left_line, "42 % left · +58 % in 1d 23h");
}

#[test]
fn a_new_snapshot_updates_the_limits_of_the_open_window() {
    let (window, handle) = window_with_limits(&limit_groups());
    let mut drained = limit_groups();
    drained[0].bars[0] = bar(LimitKind::FiveHour, 7.5, 20.0, "2026-12-04T14:05:00Z");
    push_limits(&handle, &drained, clock());
    let five = strip_limits(&window, 0).row_data(0).expect("the 5 h item");
    assert_eq!(five.left_line, "8 % left · +92 % in 1h 5m");
    assert!(five.low, "8 % left must read as low");
}

#[test]
fn the_strip_names_the_limits_as_not_known_yet() {
    let (window, _) = window_with_limits(&[]);
    assert_eq!(state(&window).get_limit_groups().row_count(), 0);
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let ink = (130..170).any(|y| {
        (SIDEBAR + 20..SIDEBAR + 160).any(|x| {
            let pixel = &buffer[y * (712 + SIDEBAR) + x];
            pixel.r.max(pixel.g).max(pixel.b) > 60
        })
    });
    assert!(ink, "the strip shows no 'Limits not known yet' line");
}

#[test]
fn the_model_week_from_the_snapshot_fits_the_strip_at_the_minimum_width() {
    let mut snapshot = plain_snapshot();
    snapshot.limit_groups = limit_groups();
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, &snapshot.limit_groups, clock());
    assert_eq!(
        strip_limits(&window, 0)
            .row_data(2)
            .expect("the model week")
            .name,
        "Week · Fable"
    );
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((560 + SIDEBAR) as u32, 700);
    let five_hour_bar = (110..180)
        .find(|&y| {
            let pixel = &buffer[y * (560 + SIDEBAR) + SIDEBAR + 24];
            pixel.r > 200 && pixel.g > 100 && pixel.b < 90
        })
        .expect("no 5 h bar in the strip");
    let row = five_hour_bar + 2;
    let mut bars: Vec<(usize, usize)> = Vec::new();
    for x in SIDEBAR..(560 + SIDEBAR) {
        if brightness(&buffer[row * (560 + SIDEBAR) + x]) <= 30 {
            continue;
        }
        match bars.last_mut() {
            Some(bar) if x <= bar.1 + 3 => bar.1 = x,
            _ => bars.push((x, x)),
        }
    }
    assert_eq!(bars.len(), 3, "the strip row shows {bars:?}");
    let header_right = window.get_refresh_right().round() as usize;
    assert!(
        bars[2].1 < header_right,
        "the third bar ends at {} past the header edge {header_right}",
        bars[2].1
    );
}

#[test]
fn the_strip_heads_each_agent_with_its_name() {
    let (window, handle) = window_with_limits(&limit_groups());
    let mut both = limit_groups();
    both.push(LimitGroup::new(
        Provider::Codex,
        vec![bar(LimitKind::Month, 70.0, 60.0, "2026-12-20T00:00:00Z")],
    ));
    push_limits(&handle, &both, clock());
    let groups = state(&window).get_limit_groups();
    let names: Vec<(SharedString, SharedString)> = groups
        .iter()
        .map(|group| (group.provider, group.name))
        .collect();
    assert_eq!(
        names,
        [
            ("claude".into(), "Claude".into()),
            ("codex".into(), "Codex".into()),
        ]
    );
    assert_eq!(
        strip_limits(&window, 1).row_data(0).expect("month").name,
        "Month"
    );
}

#[test]
fn the_chart_matches_a_full_render_after_limits_arrive_and_change() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    for index in [3, 9, 20] {
        pointer_to(&screen.window, over_point(&screen.window, index, 30));
        screen.redraw();
    }
    screen
        .window
        .window()
        .dispatch_event(WindowEvent::PointerExited);
    screen.redraw();
    let first = limit_groups();
    push_limits(&screen.panel.handle, &first, clock());
    screen.redraw();
    crate::test_platform::finish_animations();
    screen.redraw();
    assert_same_pixels(
        &screen.pixels,
        &full_render_scrolled(&report, None, 0.0, &first),
        "after the first limits",
    );
    let mut later = limit_groups();
    later[0].bars[0] = bar(LimitKind::FiveHour, 7.5, 20.0, "2026-12-04T14:05:00Z");
    for _ in 0..3 {
        push_limits(&screen.panel.handle, &later, clock());
        screen.redraw();
    }
    assert_same_pixels(
        &screen.pixels,
        &full_render_scrolled(&report, None, 0.0, &later),
        "after later limits",
    );
}
