use super::*;
fn command_points(commands: &str) -> Vec<(f64, f64)> {
    commands
        .split(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (x, y) = pair.split_once(',').expect("an x,y pair");
            (x.parse().expect("a number"), y.parse().expect("a number"))
        })
        .collect()
}

#[test]
fn the_area_closes_to_the_baseline_and_the_line_skips_the_closing() {
    let layers = chart_layers(&report(), false, view());
    let claude = &layers[0];
    assert!(claude.fill_commands.as_str().starts_with('M'));
    assert!(claude.fill_commands.as_str().ends_with('Z'));
    assert!(
        claude.fill_commands.as_str().contains("150.0"),
        "{}",
        claude.fill_commands
    );
    assert!(
        claude.stroke_commands.as_str().contains("L1000.0,20.0"),
        "{}",
        claude.stroke_commands
    );
    assert!(!claude.stroke_commands.as_str().contains('Z'));
    assert_eq!(layers.len(), 2);
}

#[test]
fn an_unknown_point_splits_the_area_into_two_closed_segments() {
    let layers = chart_layers(&report(), false, view());
    let moves = layers[0].fill_commands.as_str().matches('M').count();
    let closes = layers[0].fill_commands.as_str().matches('Z').count();
    assert_eq!(moves, 2, "two runs expected: {}", layers[0].fill_commands);
    assert_eq!(closes, 2, "two runs expected: {}", layers[0].fill_commands);
}

#[test]
fn a_point_alone_between_unknown_neighbours_is_drawn_as_a_short_plateau() {
    let mut alone = report();
    alone.points = vec![
        UsagePoint {
            start: utc("2026-11-28T00:00:00Z"),
            start_local: utc("2026-11-28T00:00:00Z").naive_utc(),
            providers: None,
        },
        UsagePoint {
            start: utc("2026-11-29T00:00:00Z"),
            start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
            providers: Some(vec![used(Provider::Claude, 3.0, 30_000)]),
        },
        UsagePoint {
            start: utc("2026-11-30T00:00:00Z"),
            start_local: utc("2026-11-30T00:00:00Z").naive_utc(),
            providers: None,
        },
    ];
    let layers = chart_layers(&alone, false, view());
    assert_eq!(layers.len(), 1, "only Claude has any point");
    assert_eq!(
        layers[0].stroke_commands.as_str(),
        "M492.0,0.0 L508.0,0.0",
        "the isolated point is not a visible plateau"
    );
}

#[test]
fn each_agent_line_starts_from_zero_instead_of_stacking() {
    let report = daily(&[
        Some((10.0, 0.0)),
        Some((20.0, 0.0)),
        Some((30.0, 0.0)),
        Some((30.0, 5.0)),
    ]);
    let view = view();
    let layers = chart_layers(&report, false, view);
    assert_eq!(layers.len(), 2);
    let opencode = command_points(layers[1].stroke_commands.as_str());
    assert_eq!(
        opencode.first().copied(),
        Some((0.0, view.height)),
        "OpenCode does not start on the baseline: {}",
        layers[1].stroke_commands
    );
    let peak = opencode.last().expect("the last OpenCode point");
    assert_eq!(
        *peak,
        (1000.0, 125.0),
        "OpenCode's last point is drawn on top of Claude: {}",
        layers[1].stroke_commands
    );
}

#[test]
fn the_curve_never_leaves_the_band_between_zero_and_the_peak() {
    let report = daily(&[
        Some((0.0, 0.0)),
        Some((90.0, 0.0)),
        Some((0.0, 0.0)),
        Some((0.0, 0.0)),
        Some((40.0, 0.0)),
        Some((90.0, 0.0)),
        Some((10.0, 0.0)),
    ]);
    let view = view();
    let axis = chart_axis(&report, false);
    let peak_y = level_y(90.0, &axis, view);
    let layers = chart_layers(&report, false, view);
    for (x, y) in command_points(layers[0].fill_commands.as_str()) {
        assert!(
            (peak_y - 0.05..=view.height).contains(&y),
            "a control point at ({x}, {y}) lets the curve leave {peak_y}..{}",
            view.height
        );
    }
}

#[test]
fn the_area_is_the_line_closed_down_to_zero() {
    let report = daily(&[Some((10.0, 0.0)), Some((40.0, 2.0)), Some((25.0, 0.0))]);
    for layer in chart_layers(&report, false, view()) {
        let fill = layer.fill_commands.to_string();
        let stroke = layer.stroke_commands.to_string();
        assert!(
            fill.starts_with(&stroke),
            "the area does not follow the line: {fill} vs {stroke}"
        );
        assert!(fill.ends_with("L1000.0,150.0 L0.0,150.0 Z"), "{fill}");
    }
}

#[test]
fn the_axis_has_three_or_four_round_grid_lines() {
    let tokens = daily(&[Some((0.0, 0.0))]);
    let ticks = |report: &UsageReport, tokens: bool| -> Vec<String> {
        chart_ticks(&chart_axis(report, tokens), tokens)
            .into_iter()
            .map(|tick| tick.label.to_string())
            .collect()
    };
    let mut billions = tokens.clone();
    billions.points[0].providers = Some(vec![used(Provider::Claude, 1.0, 1_070_000_000)]);
    assert_eq!(ticks(&billions, true), ["0", "500M", "1B", "1.5B"]);
    let mut dollars = tokens.clone();
    dollars.points[0].providers = Some(vec![used(Provider::Claude, 480.0, 1)]);
    assert_eq!(ticks(&dollars, false), ["$0", "$200", "$400", "$600"]);
    dollars.points[0].providers = Some(vec![used(Provider::Claude, 1000.0, 1)]);
    assert_eq!(ticks(&dollars, false), ["$0", "$500", "$1,000"]);
    let shares: Vec<f32> = chart_ticks(&chart_axis(&billions, true), true)
        .into_iter()
        .map(|tick| tick.share)
        .collect();
    for (share, expected) in shares.iter().zip([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]) {
        assert!((share - expected).abs() < 1e-6, "{shares:?}");
    }
}

#[test]
fn agent_colours_come_from_the_agent_table_and_type_colours_from_the_theme() {
    let window = fresh_window();
    let theme = window.global::<Theme>();
    let claude = magic_island_ui_kit::agent_colour::of(Provider::Claude);
    let opencode = magic_island_ui_kit::agent_colour::of(Provider::OpenCode);
    let colours = palette(&window);
    let layers = chart_layers(&report(), false, chart_view(&window));
    assert_eq!(layers[0].colour, claude, "the Claude layer");
    assert_eq!(layers[1].colour, opencode, "the OpenCode layer");
    let agents = agent_rows(&report(), false);
    assert_eq!(agents[0].colour, claude, "the Claude dot");
    assert_eq!(agents[1].colour, opencode, "the OpenCode dot");
    let types = type_rows(&report(), false, &colours);
    assert_eq!(types[0].colour, theme.get_speed(), "input");
    assert_eq!(types[1].colour, theme.get_green(), "cache read");
    assert_eq!(types[2].colour, theme.get_purple(), "cache write");
    assert_eq!(types[3].colour, theme.get_orange(), "output");
    assert_eq!(types[4].colour, theme.get_secondary(), "priced by agent");
}

#[test]
fn the_tokens_chart_scales_each_line_to_its_own_daily_tokens() {
    let mut report = month_report();
    for (day, point) in report.points.iter_mut().enumerate() {
        let mut providers = vec![used(Provider::Claude, 200.0, 11_000_000)];
        if day >= 27 {
            providers.push(used(Provider::OpenCode, 0.1, 4_000));
        }
        point.providers = Some(providers);
    }
    let axis = chart_axis(&report, true);
    assert!(
        axis.top >= 11_000_000.0,
        "the tokens axis tops at {} below the largest day",
        axis.top
    );
    let view = view();
    let layers = chart_layers(&report, true, view);
    assert_eq!(layers.len(), 2);
    let claude_y = level_y(11_000_000.0, &axis, view);
    for (x, y) in command_points(layers[0].stroke_commands.as_str()) {
        assert!(
            (y - claude_y).abs() <= 0.05,
            "Claude's flat 11M line is at ({x}, {y}) instead of y={claude_y}"
        );
    }
    for (x, y) in command_points(layers[1].stroke_commands.as_str()) {
        assert!(
            y >= view.height - 0.1,
            "OpenCode's 4k a day is drawn at ({x}, {y}) instead of near zero"
        );
    }
}
