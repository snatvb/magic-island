use super::pixel_parity::{ReusedScreen, assert_same_pixels, full_render_scrolled};
use super::*;
use crate::{UsageLimit, UsageLimitGroup};
use magic_island_settings::{
    DEFAULT_LIMIT_COLORS, LimitColors, LimitPalette, RingStyle, limit_palette,
};
use magic_island_shared::color::Rgb;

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
        problem: None,
    }]
}

pub(super) fn strip_groups(window: &AppWindow) -> Vec<UsageLimitGroup> {
    let lines: Vec<_> = state(window).get_limit_lines().iter().collect();
    let stacks = lines.iter().flat_map(|line| line.stacks.iter());
    stacks
        .flat_map(|stack| stack.groups.iter().collect::<Vec<_>>())
        .collect()
}

fn strip_limits(window: &AppWindow, index: usize) -> ModelRc<UsageLimit> {
    strip_groups(window)[index].limits.clone()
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
    assert_eq!(five.left, "89 %");
    assert_eq!(five.remaining, 89.0);
    assert_eq!(five.time_left, 25.0);
    assert_eq!(five.tone, 3);
    assert_eq!(limits.row_data(1).expect("the week item").name, "Week");
    let model = limits.row_data(2).expect("the model week item");
    assert_eq!(model.name, "Week · Fable");
    assert_eq!(model.resets, "1d 23h");
    assert_eq!(model.left, "42 %");
}

#[test]
fn a_new_snapshot_updates_the_limits_of_the_open_window() {
    let (window, handle) = window_with_limits(&limit_groups());
    let mut drained = limit_groups();
    drained[0].bars[0] = bar(LimitKind::FiveHour, 7.5, 20.0, "2026-12-04T14:05:00Z");
    push_limits(&handle, &drained, clock());
    let five = strip_limits(&window, 0).row_data(0).expect("the 5 h item");
    assert_eq!(five.resets, "1h 5m");
    assert_eq!(five.left, "8 %");
    assert_eq!(five.tone, 2, "8 % left must read as danger");
}

#[test]
fn the_strip_names_the_limits_as_not_known_yet() {
    let (window, _) = window_with_limits(&[]);
    assert_eq!(state(&window).get_limit_lines().row_count(), 0);
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let ink = (130..170).any(|y| {
        (SIDEBAR + 20..SIDEBAR + 160).any(|x| {
            let pixel = &buffer[y * (712 + SIDEBAR) + x];
            pixel.r.max(pixel.g).max(pixel.b) > 60
        })
    });
    assert!(ink, "the strip shows no empty limits note");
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
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (560 + SIDEBAR) as u32,
        700,
    );
    let five_hour_bar = (110..180)
        .find(|&y| {
            let pixel = &buffer[y * (560 + SIDEBAR) + SIDEBAR + 24];
            pixel.r < 90 && pixel.g > 150 && pixel.b < 120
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
fn a_failed_read_shows_its_reason_under_the_agent() {
    let mut failing = LimitGroup::new(Provider::Codex, Vec::new());
    failing.problem = Some("codex gave no usage answer in time".to_string());
    let (window, _) = window_with_limits(&[failing]);
    let group = strip_groups(&window).remove(0);
    assert_eq!(group.limits.row_count(), 0);
    assert!(group.has_problem);
    assert_eq!(group.problem, "codex gave no usage answer in time");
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
    let names: Vec<(SharedString, SharedString)> = strip_groups(&window)
        .into_iter()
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
    magic_island_ui_kit::test_platform::finish_animations();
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

fn bar_runs(buffer: &[slint::Rgb8Pixel], width: usize, y: usize) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for x in SIDEBAR..width {
        if brightness(&buffer[y * width + x]) <= 30 {
            continue;
        }
        match runs.last_mut() {
            Some(run) if x <= run.1 + 3 => run.1 = x,
            _ => runs.push((x, x)),
        }
    }
    runs.retain(|run| run.1 - run.0 >= 60);
    runs
}

fn month_of(provider: Provider) -> LimitGroup {
    let month = bar(LimitKind::Month, 70.0, 60.0, "2026-12-20T00:00:00Z");
    LimitGroup::new(provider, vec![month])
}

fn strip_bar_rows(groups: &[LimitGroup]) -> Vec<Vec<(usize, usize)>> {
    let width = 712 + SIDEBAR;
    let rows = bar_rows(&strip_drawn(groups, width), width);
    rows.into_iter().map(|(_, bars)| bars).collect()
}

fn strip_drawn(groups: &[LimitGroup], width: usize) -> Vec<slint::Rgb8Pixel> {
    let (window, _) = window_with_limits(groups);
    state(&window).set_loading(false);
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(width as u32, 700)
}

fn bar_rows(buffer: &[slint::Rgb8Pixel], width: usize) -> Vec<(usize, Vec<(usize, usize)>)> {
    let mut rows: Vec<(usize, Vec<(usize, usize)>)> = Vec::new();
    let mut previous_had_bars = false;
    for y in 100..400 {
        let has_bars = !bar_runs(buffer, width, y).is_empty();
        let below = bar_runs(buffer, width, y + 2);
        if has_bars && !previous_had_bars && !below.is_empty() {
            rows.push((y, below));
        }
        previous_had_bars = has_bars;
    }
    rows
}

fn assert_in_columns_of_the_first_row(rows: &[Vec<(usize, usize)>], lengths: &[usize]) {
    let found: Vec<usize> = rows.iter().map(Vec::len).collect();
    assert_eq!(found, lengths, "bar rows found: {rows:?}");
    for row in rows {
        for (bar, column) in row.iter().zip(&rows[0]) {
            let is_in_column = bar.0.abs_diff(column.0) <= 1 && bar.1.abs_diff(column.1) <= 1;
            assert!(is_in_column, "bars are out of the columns: {rows:?}");
        }
    }
}

#[test]
fn agents_with_few_limits_share_a_line_in_the_same_three_columns() {
    let claude = limit_groups().remove(0);
    let mut two_weeks = claude.clone();
    two_weeks.provider = Provider::Grok;
    two_weeks.bars.truncate(2);
    for (others, lengths) in [
        (vec![month_of(Provider::Codex)], vec![3, 1]),
        (
            vec![
                month_of(Provider::Codex),
                month_of(Provider::Antigravity),
                month_of(Provider::Grok),
            ],
            vec![3, 3],
        ),
        (vec![two_weeks, month_of(Provider::Codex)], vec![3, 3]),
    ] {
        let groups = [vec![claude.clone()], others].concat();
        assert_in_columns_of_the_first_row(&strip_bar_rows(&groups), &lengths);
    }
}

#[test]
fn an_agent_with_a_problem_keeps_its_line_for_itself() {
    let mut stale = month_of(Provider::Codex);
    stale.problem = Some("codex gave no usage answer in time".to_string());
    let (window, _) = window_with_limits(&[stale, month_of(Provider::Grok)]);
    let lines = state(&window).get_limit_lines();
    let stacks_in_lines: Vec<usize> = lines.iter().map(|line| line.stacks.row_count()).collect();
    assert_eq!(stacks_in_lines, [1, 1]);
}

fn four_limits_with_long_names() -> LimitGroup {
    let resets = "2026-12-06T12:30:00Z";
    let models = || "claude and GPT".to_string();
    let kinds = [
        LimitKind::FiveHour,
        LimitKind::SevenDay,
        LimitKind::FiveHourModel(models()),
        LimitKind::SevenDayModel(models()),
    ];
    let bars = kinds.map(|kind| bar(kind, 75.0, 40.0, resets));
    LimitGroup::new(Provider::Antigravity, bars.into())
}

#[test]
fn four_limits_of_one_agent_stand_two_by_two_level_with_the_smaller_agents() {
    let square = four_limits_with_long_names;
    let codex = || month_of(Provider::Codex);
    let grok = || month_of(Provider::Grok);
    for (groups, lengths) in [
        (vec![square(), codex()], [3, 2]),
        (vec![square(), codex(), grok()], [3, 3]),
        (vec![codex(), square(), grok()], [3, 3]),
    ] {
        assert_in_columns_of_the_first_row(&strip_bar_rows(&groups), &lengths);
    }
}

#[test]
fn a_long_limit_name_never_pushes_the_percent_out_of_its_column() {
    let groups = [four_limits_with_long_names(), month_of(Provider::Codex)];
    let width = 560 + SIDEBAR;
    let buffer = strip_drawn(&groups, width);
    let rows = bar_rows(&buffer, width);
    assert_eq!(rows.len(), 2);
    for (top, bars) in rows {
        for (_, right) in bars {
            let is_spilled = (top - 16..top - 4)
                .flat_map(|y| (right + 2..right + 11).map(move |x| (y, x)))
                .any(|(y, x)| brightness(&buffer[y * width + x]) > 30);
            assert!(
                !is_spilled,
                "a text goes past {right} above the bar at {top}"
            );
        }
    }
}

fn strip_rows(buffer: &[slint::Rgb8Pixel], width: usize) -> Vec<(usize, usize, usize)> {
    let mut rows: Vec<(usize, usize, usize)> = Vec::new();
    let mut previous_had_bars = false;
    for y in 100..400 {
        let has_bars = !bar_runs(buffer, width, y).is_empty();
        if has_bars && !previous_had_bars {
            let below = bar_runs(buffer, width, y + 2).first().copied();
            rows.extend(below.map(|(first, last)| (y + 2, first, last)));
        }
        previous_had_bars = has_bars;
    }
    rows
}

fn hue_close(pixel: &slint::Rgb8Pixel, (r, g, b): (u8, u8, u8)) -> bool {
    pixel.r.abs_diff(r) <= 8 && pixel.g.abs_diff(g) <= 8 && pixel.b.abs_diff(b) <= 8
}

#[test]
fn a_bar_spent_ahead_of_time_hatches_the_overrun_in_the_overrun_colour() {
    let red = (0xFF, 0x45, 0x3A);
    let purple = (0xBF, 0x5A, 0xF2);
    for (overrun, stripes) in [(None, red), (Some("#BF5AF2"), purple)] {
        let limits = vec![LimitGroup::new(
            Provider::Claude,
            vec![bar(LimitKind::SevenDay, 40.0, 90.0, "2026-12-08T12:00:00Z")],
        )];
        let (window, _) = window_with_limits(&limits);
        if let Some(hex) = overrun {
            let palette = LimitPalette {
                overrun: Rgb::from_hex(hex).expect("a valid hex color"),
                ..limit_palette(RingStyle::Default, None)
            };
            crate::ring_palette::apply_to_app(&window, &palette);
        }
        state(&window).set_loading(false);
        let width = 712 + SIDEBAR;
        let buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(width as u32, 700);
        let rows = strip_rows(&buffer, width);
        let (row, left, right) = *rows.first().expect("a bar in the strip");
        let span = right - left;
        let deep_orange = (0xAD, 0x6C, 0x07);
        let fill: usize = (row..row + 6)
            .flat_map(|y| (left + 5..left + span * 3 / 10).map(move |x| (y, x)))
            .filter(|(y, x)| hue_close(&buffer[y * width + x], deep_orange))
            .count();
        assert!(
            fill > 20,
            "the 7 d fill is not drawn in its deep orange {deep_orange:?}"
        );
        let band: usize = (row..row + 6)
            .flat_map(|y| (left + span / 2..left + span * 85 / 100).map(move |x| (y, x)))
            .filter(|(y, x)| hue_close(&buffer[y * width + x], stripes))
            .count();
        assert!(
            band > 10,
            "the overrun between 40 % and 90 % shows no stripes in {stripes:?}"
        );
    }
}

#[test]
fn a_custom_over_pace_color_deepens_to_its_own_shade_in_the_week_bar() {
    let overrun = vec![LimitGroup::new(
        Provider::Claude,
        vec![bar(LimitKind::SevenDay, 40.0, 90.0, "2026-12-08T12:00:00Z")],
    )];
    let (window, _) = window_with_limits(&overrun);
    let colors = LimitColors {
        over_pace: Rgb::from_hex("#0A84FF").expect("a valid hex color"),
        ..DEFAULT_LIMIT_COLORS
    };
    crate::ring_palette::apply_to_app(&window, &limit_palette(RingStyle::Custom, Some(&colors)));
    state(&window).set_loading(false);
    let width = 712 + SIDEBAR;
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(width as u32, 700);
    let rows = strip_rows(&buffer, width);
    let (row, left, right) = *rows.first().expect("a bar in the strip");
    let span = right - left;
    let deepened = (0x07, 0x5A, 0xAD);
    let fill: usize = (row..row + 6)
        .flat_map(|y| (left + 5..left + span * 3 / 10).map(move |x| (y, x)))
        .filter(|(y, x)| hue_close(&buffer[y * width + x], deepened))
        .count();
    assert!(
        fill > 20,
        "the over-pace 7 d fill is not the custom blue deepened to {deepened:?}"
    );
}

#[test]
fn the_strip_shades_the_longer_windows_below_the_five_hour_one() {
    let (window, _) = window_with_limits(&limit_groups());
    state(&window).set_loading(false);
    let width = 712 + SIDEBAR;
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(width as u32, 700);
    let count = |colour: (u8, u8, u8)| {
        (100..200)
            .flat_map(|y| (SIDEBAR..width).map(move |x| (y, x)))
            .filter(|(y, x)| hue_close(&buffer[y * width + x], colour))
            .count()
    };
    assert!(
        count((0x30, 0xD1, 0x58)) > 20,
        "the 5 h fill does not carry the plain on-pace green"
    );
    assert!(
        count((0x21, 0x8E, 0x3C)) > 20,
        "the 7 d fill is not the deepened on-pace green"
    );
    assert!(
        count((0x28, 0xB0, 0x4A)) > 20,
        "the model week fill is not the halfway shade"
    );
}
#[test]
fn the_strip_is_visible_above_the_content_at_the_real_size() {
    let window = shown(report());
    state(&window).set_loading(false);
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, &limit_groups(), clock());
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let green = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r < 90 && pixel.g > 150 && pixel.g < 230 && pixel.b < 120
    };
    let strip = (124..168).any(|y| (SIDEBAR + 20..SIDEBAR + 250).any(|x| green(x, y)));
    assert!(strip, "the 5 h limit bar is not drawn in the strip");
    let white = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r > 200 && pixel.g > 200 && pixel.b > 200
    };
    let content = (190..230).any(|y| (SIDEBAR + 20..SIDEBAR + 200).any(|x| white(x, y)));
    assert!(content, "the report content does not start below the strip");
}

#[test]
fn the_spent_part_of_a_healthy_limit_is_a_plain_dim_track() {
    let (_, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let five_hour_bar = (110..180)
        .find(|&y| {
            let pixel = &buffer[y * (712 + SIDEBAR) + SIDEBAR + 24];
            pixel.g > 150 && pixel.r < 90 && pixel.b < 120
        })
        .expect("no 5 h bar in the strip");
    let row = five_hour_bar + 2;
    let at = |x: usize| &buffer[row * (712 + SIDEBAR) + x];
    let fill_end = (SIDEBAR + 24..712 + SIDEBAR)
        .rev()
        .find(|&x| (at(x).r, at(x).g, at(x).b) == (0x30, 0xd1, 0x58))
        .expect("no 5 h fill");
    let spent: Vec<&slint::Rgb8Pixel> = (fill_end + 1..fill_end + 15).map(at).collect();
    assert!(
        spent
            .iter()
            .all(|pixel| (pixel.r, pixel.g, pixel.b) == (0x2c, 0x2c, 0x2e)),
        "the spent part of the 5 h bar is not the plain track: {spent:?}"
    );
}
