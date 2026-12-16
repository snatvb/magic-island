use super::*;
use chrono::TimeDelta;

fn child_row(
    name: &str,
    cost_usd: f64,
    running_since: Option<&str>,
    last_activity: &str,
) -> SessionRow {
    SessionRow {
        provider: Provider::OpenCode,
        ..session_row(
            name,
            "qwen3.8-flash-next",
            cost_usd,
            running_since.map(utc),
            Some(utc(last_activity)),
        )
    }
}

#[test]
fn provider_key_names_claude() {
    assert_eq!(Provider::Claude.key(), "claude");
}

#[test]
fn a_turn_at_or_before_now_shows_zeroed_minutes_and_seconds() {
    assert_eq!(format_turn(TimeDelta::seconds(-5)), "00:00");
    assert_eq!(format_turn(TimeDelta::zero()), "00:00");
}

#[test]
fn a_turn_under_an_hour_shows_padded_minutes_and_seconds() {
    assert_eq!(format_turn(TimeDelta::seconds(59)), "00:59");
    assert_eq!(format_turn(TimeDelta::seconds(61)), "01:01");
    let almost = TimeDelta::minutes(59) + TimeDelta::seconds(59);
    assert_eq!(format_turn(almost), "59:59");
}

#[test]
fn a_turn_from_an_hour_shows_hours_without_padding() {
    assert_eq!(format_turn(TimeDelta::hours(1)), "1:00:00");
    let offset = TimeDelta::hours(1) + TimeDelta::minutes(2) + TimeDelta::seconds(3);
    assert_eq!(format_turn(offset), "1:02:03");
    let long = TimeDelta::hours(12) + TimeDelta::seconds(5);
    assert_eq!(format_turn(long), "12:00:05");
}

#[test]
fn a_running_row_shows_name_model_dollars_and_the_turn_timer() {
    let running = session_row(
        "magic-island",
        "opus",
        29.994,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    );
    assert_eq!(
        expanded(vec![running], Vec::new()).rows,
        vec![RowView {
            id: "magic-island".into(),
            name: "magic-island".into(),
            model: "opus".into(),
            cost: "$29.99".into(),
            speed: "".into(),
            timer: "03:41".into(),
            running: true,
            provider: "claude".into(),
            sub: false,
            ..Default::default()
        }]
    );
}

#[test]
fn a_row_that_stopped_earlier_shows_no_timer_and_no_running_mark() {
    let idle = session_row(
        "old",
        "sonnet",
        1.0,
        None,
        Some(utc("2026-11-25T05:00:00Z")),
    );
    assert_eq!(
        expanded(vec![idle], Vec::new()).rows,
        vec![RowView {
            id: "old".into(),
            name: "old".into(),
            model: "sonnet".into(),
            cost: "$1.00".into(),
            speed: "".into(),
            timer: "".into(),
            running: false,
            provider: "claude".into(),
            sub: false,
            ..Default::default()
        }]
    );
}

#[test]
fn a_row_view_carries_the_provider_key_of_its_session() {
    let mut opencode = session_row(
        "oc",
        "qwen3.8-flash-next",
        1.0,
        None,
        Some(utc("2026-11-25T05:00:00Z")),
    );
    opencode.provider = Provider::OpenCode;
    let rows = expanded(vec![opencode], Vec::new()).rows;
    assert_eq!(rows[0].provider, "opencode");
    let claude = session_row("cl", "opus", 1.0, None, Some(utc("2026-11-25T05:00:00Z")));
    let rows = expanded(vec![claude], Vec::new()).rows;
    assert_eq!(rows[0].provider, "claude");
}

#[test]
fn a_row_with_running_children_emits_sub_rows_after_it() {
    let mut thread = session_row(
        "thread",
        "opus",
        5.0,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    );
    thread.children = vec![
        child_row(
            "qwen one",
            2.0,
            Some("2026-11-25T06:18:19Z"),
            "2026-11-25T06:19:00Z",
        ),
        child_row(
            "qwen two",
            1.0,
            Some("2026-11-25T06:19:19Z"),
            "2026-11-25T06:19:58Z",
        ),
    ];
    assert_eq!(
        expanded(vec![thread], Vec::new()).rows,
        vec![
            RowView {
                id: "thread".into(),
                name: "thread".into(),
                model: "opus".into(),
                cost: "$5.00".into(),
                speed: "".into(),
                timer: "03:41".into(),
                running: true,
                provider: "claude".into(),
                sub: false,
                ..Default::default()
            },
            RowView {
                id: "qwen one".into(),
                name: "qwen one".into(),
                model: "qwen3.8-flash-next".into(),
                cost: "$2.00".into(),
                speed: "".into(),
                timer: "01:41".into(),
                running: true,
                provider: "opencode".into(),
                sub: true,
                ..Default::default()
            },
            RowView {
                id: "qwen two".into(),
                name: "qwen two".into(),
                model: "qwen3.8-flash-next".into(),
                cost: "$1.00".into(),
                speed: "".into(),
                timer: "00:41".into(),
                running: true,
                provider: "opencode".into(),
                sub: true,
                ..Default::default()
            },
        ]
    );
}

#[test]
fn only_the_first_three_children_get_a_sub_row() {
    let mut thread = session_row(
        "thread",
        "opus",
        5.0,
        Some(utc("2026-11-25T06:16:19Z")),
        Some(utc("2026-11-25T06:19:58Z")),
    );
    thread.children = (0..4)
        .map(|n| {
            child_row(
                &format!("c{n}"),
                1.0,
                (n != 1).then_some("2026-11-25T06:19:19Z"),
                "2026-11-25T06:19:58Z",
            )
        })
        .collect();
    let rows = expanded(vec![thread], Vec::new()).rows;
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].name, "thread");
    assert!(!rows[0].sub);
    assert_eq!(
        rows[1..]
            .iter()
            .map(|view| view.name.to_string())
            .collect::<Vec<String>>(),
        vec!["c0".to_string(), "c1".to_string(), "c2".to_string()]
    );
    assert!(rows[1..].iter().all(|view| view.sub));
    assert_eq!(rows[2].timer, "");
    assert!(rows[2].running, "a sub row is always shown running");
}

#[test]
fn a_row_without_children_emits_one_view_that_is_not_a_sub_row() {
    let rows = expanded(vec![running_row("thread")], Vec::new()).rows;
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].sub);
}

#[test]
fn a_row_without_speed_keeps_its_cost_in_the_cost_column_when_another_row_has_a_speed() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let mut fast = running_row("fast");
    fast.tokens_per_second = Some(131.0);
    let mut quiet = running_row("quiet");
    quiet.cost_usd = 0.17;
    let view = expanded(vec![fast, quiet], Vec::new());
    assert_eq!(view.rows[1].speed, "");
    show_expanded(&island, &view);
    assert!(island.get_rows_speed_column());
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let content_right = island.get_island_x() + island.get_island_width() - 14.0;
    let band_left = (content_right - 48.0) as usize;
    let band_right = content_right as usize;
    let ink = (81..99)
        .flat_map(|y| (band_left..band_right).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let pixel = buffer[y * 640 + x];
            pixel.r > 0x60 && pixel.r.abs_diff(pixel.g) < 24 && pixel.g.abs_diff(pixel.b) < 24
        })
        .count();
    assert_eq!(
        ink, 0,
        "the second row has no speed, yet something is drawn in the speed column \
         [{band_left}, {band_right}): its cost slid right out of the cost column"
    );
}

#[test]
fn a_running_row_draws_its_speed_inside_the_panel_next_to_a_long_elided_name() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let mut row = running_row(
        "magic-island-a-project-name-long-enough-that-it-can-only-fit-by-its-elided-head",
    );
    row.model = "claude-opus-5-5".to_string();
    row.cost_usd = 1234.567;
    row.tokens_per_second = Some(98.4);
    let view = expanded(vec![row], Vec::new());
    assert_eq!(view.rows[0].speed, "98 t/s");
    show_expanded(&island, &view);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let content_right = island.get_island_x() + island.get_island_width() - 14.0;
    let band_left = (content_right - 52.0) as usize;
    let band_right = content_right as usize;
    let ink = (51..75)
        .flat_map(|y| (band_left..band_right).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let pixel = buffer[y * 640 + x];
            (0x20..0xc8).contains(&pixel.r)
                && pixel.r.abs_diff(pixel.g) < 20
                && pixel.g.abs_diff(pixel.b) < 20
        })
        .count();
    assert!(
        ink >= 8,
        "the speed column of the row drew no secondary ink in [{band_left}, {band_right}): \
         the row overflowed the {room}px panel or the speed is missing",
        room = island.get_island_width() - 28.0,
    );
}
