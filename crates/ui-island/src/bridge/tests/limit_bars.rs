use super::*;
use crate::BarView;
use magic_island_island::LimitGroup;

pub(super) fn claude_groups(bars: Vec<LimitBar>) -> Vec<LimitGroup> {
    if bars.is_empty() {
        return Vec::new();
    }
    vec![LimitGroup::new(Provider::Claude, bars)]
}

fn panel_bars(bars: Vec<LimitBar>) -> Vec<BarView> {
    expanded(Vec::new(), bars).limits.groups.remove(0).bars
}

fn panel_of(groups: Vec<LimitGroup>) -> PanelLimits {
    let snapshot = IslandSnapshot {
        limit_groups: groups,
        ..snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default())
    };
    panel_limits(&snapshot, utc("2026-11-25T06:20:00Z"))
}

fn group(provider: Provider, kind: LimitKind) -> LimitGroup {
    LimitGroup::new(
        provider,
        vec![limit_bar(kind, 50.0, 50.0, "2026-11-30T00:00:00Z")],
    )
}

#[test]
fn bars_under_their_agent_header_name_only_the_window() {
    let one = panel_of(vec![group(Provider::Claude, LimitKind::FiveHour)]);
    assert_eq!(one.groups.len(), 1);
    assert_eq!(one.groups[0].bars[0].label, "5h");
    let two = panel_of(vec![
        group(Provider::Claude, LimitKind::FiveHour),
        group(Provider::Codex, LimitKind::Month),
    ]);
    let headers: Vec<(Provider, SharedString)> = two
        .groups
        .iter()
        .map(|group| (group.provider, group.bars[0].label.clone()))
        .collect();
    assert_eq!(
        headers,
        [
            (Provider::Claude, "5h".into()),
            (Provider::Codex, "30d".into()),
        ]
    );
}

#[test]
fn a_failed_read_keeps_its_agent_with_the_reason_and_no_bars() {
    let mut failing = LimitGroup::new(Provider::Codex, Vec::new());
    failing.problem = Some("codex gave no usage answer in time".to_string());
    let panel = panel_of(vec![failing]);
    assert!(panel.reported);
    assert_eq!(
        panel.groups,
        [PanelGroup {
            provider: Provider::Codex,
            machine: None,
            bars: Vec::new(),
            problem: Some("codex gave no usage answer in time".to_string()),
        }]
    );
}

#[test]
fn cached_bars_and_a_failed_read_show_both() {
    let mut cached = group(Provider::Codex, LimitKind::Month);
    cached.problem = Some("codex gave no usage answer in time".to_string());
    let panel = panel_of(vec![cached]);
    assert_eq!(panel.groups.len(), 1);
    assert_eq!(panel.groups[0].bars[0].label, "30d");
    assert_eq!(
        panel.groups[0].problem.as_deref(),
        Some("codex gave no usage answer in time")
    );
}

#[test]
fn a_model_window_follows_the_plan_bars_named_by_its_model() {
    let panel = panel_of(vec![LimitGroup::new(
        Provider::Claude,
        vec![
            limit_bar(LimitKind::FiveHour, 50.0, 50.0, "2026-11-30T00:00:00Z"),
            limit_bar(LimitKind::SevenDay, 50.0, 50.0, "2026-11-30T00:00:00Z"),
            limit_bar(
                LimitKind::SevenDayModel("fable".to_string()),
                50.0,
                50.0,
                "2026-11-30T00:00:00Z",
            ),
        ],
    )]);
    let labels: Vec<SharedString> = panel.groups[0]
        .bars
        .iter()
        .map(|bar| bar.label.clone())
        .collect();
    assert_eq!(labels, ["5h", "7d", "Fable 7d"]);
}

#[test]
fn a_group_of_model_windows_only_stays_out_of_the_panel() {
    let panel = panel_of(vec![
        group(
            Provider::Claude,
            LimitKind::SevenDayModel("opus".to_string()),
        ),
        group(Provider::Codex, LimitKind::Month),
    ]);
    assert_eq!(panel.groups.len(), 1);
    assert_eq!(panel.groups[0].provider, Provider::Codex);
}

#[test]
fn a_bar_names_its_window_and_when_it_resets() {
    let bars = panel_bars(vec![limit_bar(
        LimitKind::FiveHour,
        38.0,
        55.0,
        "2026-11-25T09:05:00Z",
    )]);
    assert_eq!(
        bars,
        vec![BarView {
            label: "5h".into(),
            left: "38% left".into(),
            kind: 0,
            tone: 4,
            remaining: 38.0,
            time_left: 55.0,
            resets: "2h 45m".into(),
        }]
    );
}

#[test]
fn a_seven_day_bar_names_its_window_and_when_it_resets() {
    let bars = panel_bars(vec![limit_bar(
        LimitKind::SevenDay,
        77.0,
        67.3,
        "2026-11-30T00:59:59Z",
    )]);
    assert_eq!(
        bars,
        vec![BarView {
            label: "7d".into(),
            left: "77% left".into(),
            kind: 1,
            tone: 3,
            remaining: 77.0,
            time_left: 67.3,
            resets: "4d 18h".into(),
        }]
    );
}

fn bar_with_remaining(remaining: f64) -> BarView {
    panel_bars(vec![limit_bar(
        LimitKind::FiveHour,
        remaining,
        50.0,
        "2026-11-25T09:05:00Z",
    )])
    .remove(0)
}

fn bar_with(remaining: f64, time_left: f64) -> BarView {
    panel_bars(vec![limit_bar(
        LimitKind::FiveHour,
        remaining,
        time_left,
        "2026-11-25T09:05:00Z",
    )])
    .remove(0)
}

#[test]
fn a_bar_names_what_is_left_in_whole_percent() {
    assert_eq!(bar_with_remaining(62.6).left, "63% left");
    assert_eq!(bar_with_remaining(0.0).left, "0% left");
}

#[test]
fn an_overrun_bar_still_says_zero_percent_left() {
    assert_eq!(bar_with_remaining(-0.4).left, "0% left");
    assert_eq!(bar_with_remaining(-30.0).left, "0% left");
}

#[test]
fn a_bar_turns_red_from_ten_percent_left() {
    assert_eq!(bar_with(10.6, 5.0).tone, 1);
    assert_eq!(bar_with(10.0, 5.0).tone, 2);
    assert_eq!(bar_with(0.0, 5.0).tone, 2);
}

#[test]
fn the_bar_label_and_its_colour_agree_on_the_rounded_value() {
    let almost = bar_with(10.4, 5.0);
    assert_eq!(almost.left, "10% left");
    assert_eq!(almost.tone, 2);
    let past = bar_with(10.6, 5.0);
    assert_eq!(past.left, "11% left");
    assert_eq!(past.tone, 1);
}

#[test]
fn every_bar_tone_follows_the_risk_ladder() {
    let cases = [
        (89.0, 25.0, 3),
        (40.0, 90.0, 4),
        (25.0, 60.0, 4),
        (10.0, 5.0, 2),
        (10.4, 5.0, 2),
        (10.5, 5.0, 1),
        (25.0, 20.0, 1),
        (30.6, 20.0, 3),
        (60.0, 100.0, 0),
        (60.0, -1.0, 0),
        (60.0, 0.0, 3),
        (0.0, -1.0, 2),
    ];
    for (remaining, time_left, tone) in cases {
        assert_eq!(
            bar_with(remaining, time_left).tone,
            tone,
            "{remaining} % left of the time left {time_left} %",
        );
    }
}

#[test]
fn each_limit_window_has_its_own_colour_slot() {
    assert_eq!(bar_kind(&LimitKind::FiveHour), 0);
    assert_eq!(bar_kind(&LimitKind::SevenDay), 1);
    assert_eq!(bar_kind(&LimitKind::SevenDayModel("opus".to_string())), 2);
    assert_eq!(bar_kind(&LimitKind::FiveHourModel("opus".to_string())), 0);
    assert_eq!(bar_kind(&LimitKind::Month), 3);
}

#[test]
fn a_snapshot_without_rows_or_bars_expands_to_nothing() {
    let view = expanded(Vec::new(), Vec::new());
    assert_eq!(view.rows, Vec::new());
    assert_eq!(view.limits.groups, Vec::new());
}

fn island_bar_pixels(time_left: f64, (r, g, b): (u8, u8, u8)) -> usize {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = expanded(
        Vec::new(),
        vec![limit_bar(
            LimitKind::FiveHour,
            40.0,
            time_left,
            "2026-11-25T09:05:00Z",
        )],
    );
    show_expanded(&island, &view);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let close = |pixel: &slint::Rgb8Pixel| {
        pixel.r.abs_diff(r) <= 8 && pixel.g.abs_diff(g) <= 8 && pixel.b.abs_diff(b) <= 8
    };
    buffer.iter().filter(|pixel| close(pixel)).count()
}

#[test]
fn the_island_bar_hatches_the_overrun_in_red() {
    let orange = (0xFF, 0x9F, 0x0A);
    let red = (0xFF, 0x45, 0x3A);
    let orange_fill = island_bar_pixels(41.0, orange);
    let barely_behind = island_bar_pixels(41.0, red);
    let far_behind = island_bar_pixels(90.0, red);
    assert!(
        orange_fill > 100,
        "the over-pace 5 h fill is not orange: {orange_fill} orange pixels"
    );
    assert!(
        far_behind > barely_behind + 50,
        "the overrun from 40 % to 90 % shows no red stripes: {far_behind} against {barely_behind}"
    );
}
