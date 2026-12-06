use super::*;
use crate::IslandWindow;
use crate::Theme;
use crate::app_window::Page;
use crate::bridge;
use chrono::{DateTime, Utc};
use magic_island_core::island::{Collapsed, IslandSnapshot, LimitBar, LimitRings};
use magic_island_core::limits::{LimitKind, PaceVerdict};
use magic_island_core::settings::{SharePeriod, ShareRings};
use magic_island_core::usage::{CostByType, ModelShare, ProviderShare, TimeShare, TokenTotals};
use slint::platform::WindowEvent;
use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::mpsc;

const SIDEBAR: usize = 160;

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn used(provider: Provider, usd: f64, processed_tokens: u64) -> ProviderUsage {
    ProviderUsage {
        provider,
        usd,
        processed_tokens,
    }
}

fn report() -> UsageReport {
    UsageReport {
        period: UsagePeriod::Days7,
        points: vec![
            UsagePoint {
                start: utc("2026-11-27T00:00:00Z"),
                start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                providers: Some(vec![used(Provider::Claude, 410.20, 30_000_000)]),
            },
            UsagePoint {
                start: utc("2026-11-28T00:00:00Z"),
                start_local: utc("2026-11-28T00:00:00Z").naive_utc(),
                providers: None,
            },
            UsagePoint {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                providers: Some(vec![
                    used(Provider::Claude, 5200.00, 300_000_000),
                    used(Provider::OpenCode, 0.31, 12_345),
                ]),
            },
        ],
        complete: false,
        recounting: false,
        usd: 5610.51,
        processed_tokens: 330_012_345,
        providers: vec![
            ProviderShare {
                provider: Provider::Claude,
                usd: 5610.20,
                processed_tokens: 330_000_000,
                share_percent: 99.995,
            },
            ProviderShare {
                provider: Provider::OpenCode,
                usd: 0.31,
                processed_tokens: 12_345,
                share_percent: 0.0055,
            },
        ],
        tokens: TokenTotals {
            input: 4_203_000,
            output: 310_900,
            cache_write: 180_000,
            cache_read: 5_000_000,
        },
        cost_by_type: CostByType {
            input: 9.1,
            output: 2.425,
            cache_write: 0.31,
            cache_read: 1.15,
            agent_reported: 1.53,
        },
        cache_savings_usd: 52_971.36,
        models: vec![
            ModelShare {
                label: "opus".to_string(),
                provider: Provider::Claude,
                usd: 5610.20,
                processed_tokens: 330_000_000,
                share_percent: 99.995,
            },
            ModelShare {
                label: "qwen".to_string(),
                provider: Provider::OpenCode,
                usd: 0.31,
                processed_tokens: 12_345,
                share_percent: 0.0055,
            },
        ],
        breakdown: vec![
            TimeShare {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                usd: 5200.31,
                processed_tokens: 300_012_345,
            },
            TimeShare {
                start: utc("2026-11-27T00:00:00Z"),
                start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                usd: 410.20,
                processed_tokens: 30_000_000,
            },
        ],
    }
}

fn fresh_window() -> AppWindow {
    crate::test_platform::install();
    let window = new_usage_window().expect("usage window on the software platform");
    window.set_page(Page::Usage);
    window
}

fn open_window() -> AppWindow {
    let window = fresh_window();
    window
        .show()
        .expect("the window shows on the software platform");
    window
}

fn shown(report: UsageReport) -> AppWindow {
    let window = fresh_window();
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    window
}

fn colours() -> Palette {
    palette(&fresh_window())
}

fn view() -> ChartView {
    chart_view(&fresh_window())
}

fn tokens_for(usd: f64) -> u64 {
    (usd * 50_000.0).round() as u64
}

fn daily(values: &[Option<(f64, f64)>]) -> UsageReport {
    let points = values
        .iter()
        .enumerate()
        .map(|(day, known)| {
            let start = utc("2026-11-20T00:00:00Z") + chrono::Duration::days(day as i64);
            UsagePoint {
                start,
                start_local: start.naive_utc(),
                providers: known.map(|(claude, opencode)| {
                    let mut providers = vec![used(Provider::Claude, claude, tokens_for(claude))];
                    if opencode > 0.0 {
                        providers.push(used(Provider::OpenCode, opencode, tokens_for(opencode)));
                    }
                    providers
                }),
            }
        })
        .collect();
    UsageReport { points, ..report() }
}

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
    let layers = chart_layers(&report(), false, &colours(), view());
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
    let layers = chart_layers(&report(), false, &colours(), view());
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
    let layers = chart_layers(&alone, false, &colours(), view());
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
    let layers = chart_layers(&report, false, &colours(), view);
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
    let layers = chart_layers(&report, false, &colours(), view);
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
    for layer in chart_layers(&report, false, &colours(), view()) {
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
fn every_colour_comes_from_the_theme() {
    let window = fresh_window();
    let theme = window.global::<Theme>();
    assert_eq!(
        theme.get_claude(),
        slint::Color::from_rgb_u8(0xd9, 0x77, 0x57),
        "the Theme drifted off the reviewed Claude colour"
    );
    let colours = palette(&window);
    let layers = chart_layers(&report(), false, &colours, chart_view(&window));
    assert_eq!(layers[0].colour, theme.get_claude(), "the Claude layer");
    assert_eq!(layers[1].colour, theme.get_blue(), "the OpenCode layer");
    let agents = agent_rows(&report(), false, &colours);
    assert_eq!(agents[0].colour, theme.get_claude(), "the Claude dot");
    assert_eq!(agents[1].colour, theme.get_blue(), "the OpenCode dot");
    let types = type_rows(&report(), false, &colours);
    assert_eq!(types[0].colour, theme.get_speed(), "input");
    assert_eq!(types[1].colour, theme.get_green(), "cache read");
    assert_eq!(types[2].colour, theme.get_purple(), "cache write");
    assert_eq!(types[3].colour, theme.get_orange(), "output");
    assert_eq!(types[4].colour, theme.get_secondary(), "priced by agent");
}

#[test]
fn the_lower_bound_note_appears_only_for_day_periods() {
    let hourly = shown(UsageReport {
        period: UsagePeriod::Hours24,
        ..report()
    });
    assert_eq!(
        state(&hourly).get_note().to_string(),
        "",
        "an hours window must not warn about unstored days"
    );
    assert_eq!(
        state(&shown(report())).get_note().to_string(),
        "Some days are not stored yet, so this is a lower bound."
    );
}

#[test]
fn recounting_old_days_replaces_the_lower_bound_note_with_a_spinner() {
    let recounting = shown(UsageReport {
        recounting: true,
        ..report()
    });
    assert_eq!(
        state(&recounting).get_note().to_string(),
        "Recounting older days…"
    );
    assert!(state(&recounting).get_recounting());
    render(&recounting, &report());
    assert_eq!(
        state(&recounting).get_note().to_string(),
        "Some days are not stored yet, so this is a lower bound."
    );
    assert!(!state(&recounting).get_recounting());
    let fresh = UsageReport {
        complete: true,
        ..report()
    };
    render(&recounting, &fresh);
    assert_eq!(state(&recounting).get_note().to_string(), "");
}

#[test]
fn the_redelivered_month_and_a_later_refresh_both_reach_the_window() {
    let window = open_window();
    state(&window).set_period(period_index(UsagePeriod::Days30));
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle.clone());
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    panel.refresh();
    assert_eq!(seen.try_recv(), Ok(DataEvent::Refresh));
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::UsageRequested(UsagePeriod::Days30))
    );
    let recounting = UsageReport {
        period: UsagePeriod::Days30,
        recounting: true,
        ..report()
    };
    deliver(&handle, recounting);
    assert_eq!(
        state(&window).get_note().to_string(),
        "Recounting older days…"
    );
    let landed = UsageReport {
        period: UsagePeriod::Days30,
        complete: true,
        ..report()
    };
    deliver(&handle, landed.clone());
    assert_eq!(state(&window).get_note().to_string(), "");
    assert!(!state(&window).get_total().to_string().starts_with('≥'));
    panel.refresh();
    assert!(state(&window).get_loading());
    deliver(&handle, landed);
    assert!(!state(&window).get_loading());
    assert_eq!(state(&window).get_note().to_string(), "");
}

#[test]
fn the_breakdown_shares_use_the_one_decimal_percent_format() {
    let window = shown(report());
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(opus.share.to_string(), "100.0 %");
    let qwen = state(&window)
        .get_breakdown()
        .row_data(1)
        .expect("the qwen row");
    assert_eq!(qwen.share.to_string(), "<0.1 %");
    state(&window).set_tab(1);
    render(&window, &report());
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(
        opus.share.to_string(),
        "100.0 %",
        "token shares must read like money shares"
    );
}

#[test]
fn the_axis_labels_and_tooltip_follow_the_local_start_of_a_point() {
    let local_midnight = chrono::NaiveDate::from_ymd_opt(2026, 12, 4)
        .expect("a day")
        .and_hms_opt(0, 0, 0)
        .expect("midnight");
    let mut report = report();
    report.points = vec![UsagePoint {
        start: utc("2026-12-03T21:00:00Z"),
        start_local: local_midnight,
        providers: Some(vec![used(Provider::Claude, 1.0, 1_000)]),
    }];
    let window = shown(report.clone());
    assert_eq!(state(&window).get_x_left().to_string(), "Dec 4");
    assert_eq!(state(&window).get_x_right().to_string(), "Dec 4");
    let tip = chart_tip(&report, 0, false).expect("a card for the point");
    assert_eq!(
        tip.title, "Dec 4",
        "the card must name the local day, not the UTC one"
    );
    assert_eq!(tip.rows[0].amount, "$1.00");
}

#[test]
fn the_chart_fills_its_column_and_the_last_point_is_drawn_at_its_edge() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let chart_x = window.get_chart_x();
    let chart_width = window.get_chart_width();
    assert!(
        chart_x + chart_width >= 674.0,
        "the chart ends at {} instead of the column edge before the scroll bar",
        chart_x + chart_width
    );
    let chart_x = chart_x.round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let right = (chart_x + chart_width.round() as usize) - 2;
    let drawn_at_the_edge = ((chart_y + 2)..(chart_y + 148)).any(|y| {
        let pixel = &buffer[y * (712 + SIDEBAR) + right];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    });
    assert!(
        drawn_at_the_edge,
        "nothing is drawn at the right edge of the widened chart"
    );
}

#[test]
fn the_hover_index_picks_the_nearest_point() {
    assert_eq!(hover_index(0.0, 3), 0);
    assert_eq!(hover_index(-0.2, 3), 0);
    assert_eq!(hover_index(0.5, 3), 1);
    assert_eq!(hover_index(1.0, 3), 2);
    assert_eq!(hover_index(1.8, 3), 2);
    assert_eq!(hover_index(0.4, 1), 0);
    assert_eq!(hover_index(0.4, 0), -1);
}

fn card_rows(tip: &ChartTip) -> Vec<(String, String, String)> {
    tip.rows
        .iter()
        .map(|row| {
            (
                row.provider.to_string(),
                row.name.to_string(),
                row.amount.to_string(),
            )
        })
        .collect()
}

fn row(provider: &str, name: &str, amount: &str) -> (String, String, String) {
    (provider.to_string(), name.to_string(), amount.to_string())
}

#[test]
fn the_card_lists_each_agent_of_the_point_and_their_total() {
    let money = chart_tip(&report(), 2, false).expect("a card for Nov 29");
    assert_eq!(money.title, "Nov 29");
    assert_eq!(
        card_rows(&money),
        [
            row("claude", "Claude", "$5,200.00"),
            row("opencode", "OpenCode", "$0.31")
        ]
    );
    assert_eq!(money.total, "$5,200.31");
    let tokens = chart_tip(&report(), 2, true).expect("a card for Nov 29");
    assert_eq!(
        card_rows(&tokens),
        [
            row("claude", "Claude", "300M"),
            row("opencode", "OpenCode", "12.3k")
        ]
    );
    assert_eq!(tokens.total, "300M");
    let claude_only = chart_tip(&report(), 0, false).expect("a card for Nov 27");
    assert_eq!(
        card_rows(&claude_only),
        [
            row("claude", "Claude", "$410.20"),
            row("opencode", "OpenCode", "$0.00")
        ],
        "an agent that spent nothing on a known day reads as zero, in the legend's order"
    );
    assert!(chart_tip(&report(), -1, false).is_none());
    assert!(chart_tip(&report(), 3, false).is_none());
}

#[test]
fn an_unknown_point_shows_a_dash_for_every_agent_and_the_total() {
    let tip = chart_tip(&report(), 1, false).expect("a card for Nov 28");
    assert_eq!(tip.title, "Nov 28");
    assert_eq!(
        card_rows(&tip),
        [
            row("claude", "Claude", "—"),
            row("opencode", "OpenCode", "—")
        ]
    );
    assert_eq!(tip.total, "—");
}

#[test]
fn the_total_agents_and_totals_come_from_the_report() {
    let window = shown(report());
    assert_eq!(state(&window).get_total().to_string(), "≥$5,610.51");
    assert_eq!(
        state(&window).get_period_caption().to_string(),
        "Last 7 days"
    );
    assert_eq!(state(&window).get_chart_title().to_string(), "Daily cost");
    assert_eq!(state(&window).get_agents().row_count(), 2);
    let first = state(&window)
        .get_agents()
        .row_data(0)
        .expect("the Claude row");
    assert_eq!(first.name.to_string(), "Claude");
    assert_eq!(first.amount.to_string(), "$5,610.20");
    assert_eq!(first.secondary.to_string(), "100.0 % · 330M tokens");
    let second = state(&window)
        .get_agents()
        .row_data(1)
        .expect("the OpenCode row");
    assert_eq!(second.amount.to_string(), "$0.31");
    assert_eq!(second.secondary.to_string(), "<0.1 % · 12.3k tokens");
    let amounts: Vec<String> = (0..state(&window).get_totals().row_count())
        .map(|row| {
            state(&window)
                .get_totals()
                .row_data(row)
                .expect("a total")
                .amount
                .to_string()
        })
        .collect();
    assert_eq!(
        amounts,
        ["9.7M", "5M", "4.2M", "180k", "311k", "$52,971.36"].map(String::from)
    );
    let labels: Vec<String> = (0..state(&window).get_totals().row_count())
        .map(|row| {
            state(&window)
                .get_totals()
                .row_data(row)
                .expect("a total")
                .leading
                .to_string()
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Processed tokens",
            "Cached input",
            "Uncached input",
            "Cache write",
            "Output",
            "Cache savings"
        ]
        .map(String::from)
    );
    assert_eq!(state(&window).get_x_right().to_string(), "Nov 29");
    state(&window).set_tab(1);
    render(&window, &report());
    let token_tab_amounts: Vec<String> = (0..state(&window).get_totals().row_count())
        .map(|row| {
            state(&window)
                .get_totals()
                .row_data(row)
                .expect("a total")
                .amount
                .to_string()
        })
        .collect();
    assert_eq!(
        token_tab_amounts, amounts,
        "the Tokens tab must show the same Totals row"
    );
}

#[test]
fn usd_groups_thousands_and_keeps_cents() {
    assert_eq!(usd(52_971.36), "$52,971.36");
    assert_eq!(usd(0.0), "$0.00");
    assert_eq!(usd(-0.004), "$0.00");
    assert_eq!(usd(1.5), "$1.50");
    assert_eq!(usd(999.0), "$999.00");
    assert_eq!(usd(999.999), "$1,000.00");
    assert_eq!(usd(1_234_567.8), "$1,234,567.80");
    assert_eq!(usd(-52_971.36), "-$52,971.36");
}

#[test]
fn the_tokens_chart_is_titled_as_processed_tokens() {
    assert_eq!(
        chart_title(UsagePeriod::Hours24, true),
        "Hourly processed tokens"
    );
    assert_eq!(
        chart_title(UsagePeriod::Days7, true),
        "Daily processed tokens"
    );
    assert_eq!(chart_title(UsagePeriod::Days30, false), "Daily cost");
}

#[test]
fn token_counts_keep_one_decimal_only_under_a_hundred_units() {
    for (tokens, shown) in [
        (999, "999"),
        (1_000, "1k"),
        (16_000, "16k"),
        (16_440, "16.4k"),
        (99_949, "99.9k"),
        (99_950, "100k"),
        (999_000, "999k"),
        (999_499, "999k"),
        (999_950, "1M"),
        (9_700_000, "9.7M"),
        (9_949_999, "9.9M"),
        (9_950_000, "10M"),
        (37_600_000, "37.6M"),
        (99_949_999, "99.9M"),
        (99_950_000, "100M"),
        (321_000_000, "321M"),
        (999_500_000, "1B"),
        (15_700_000_000, "15.7B"),
        (1_570_000_000_000, "1570B"),
    ] {
        assert_eq!(token_count(tokens), shown, "{tokens}");
    }
}

#[test]
fn the_window_and_the_island_round_half_cents_alike() {
    for dollars in [1000.005, 2.675, 5610.205, 0.005, -0.005, 999.995, 1.005] {
        assert_eq!(
            usd(dollars).replace(',', ""),
            magic_island_core::money::format_usd(dollars),
            "{dollars}"
        );
    }
    assert_eq!(usd(5610.205), "$5,610.21");
}

#[test]
fn every_dollar_amount_in_the_window_groups_thousands() {
    let window = shown(report());
    let tick = state(&window)
        .get_ticks()
        .row_data(1)
        .expect("the $2,000 tick");
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    let claude = state(&window)
        .get_agents()
        .row_data(0)
        .expect("the Claude row");
    assert_eq!(
        [
            state(&window).get_total().to_string(),
            claude.amount.to_string(),
            tick.label.to_string(),
            opus.amount.to_string(),
        ],
        ["≥$5,610.51", "$5,610.20", "$2,000", "$5,610.20"].map(String::from)
    );
    render(&window, &month_report());
    let output = state(&window)
        .get_types()
        .row_data(3)
        .expect("the output type");
    assert_eq!(output.label, "Output");
    assert_eq!(output.amount, "$1,040.88");
    state(&window).set_breakdown_choice(1);
    render(&window, &report());
    let day = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the newest day");
    assert_eq!(day.amount, "$5,200.31");
}

#[test]
fn the_totals_row_is_six_even_columns_in_one_line_at_the_wide_size() {
    let (window, buffer) = window_at(&report(), 712 + SIDEBAR, 760);
    let x0 = window.get_totals_x().round() as usize;
    let y0 = window.get_totals_y().round() as usize;
    let width = window.get_totals_width().round() as usize;
    let height = window.get_totals_height().round() as usize;
    assert!(
        height < 60,
        "the totals row wraps at 712 px: {height} px tall"
    );
    let lit = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let column = width / 6;
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for part in 0..6 {
        let to = if part == 5 {
            width
        } else {
            (part + 1) * column
        };
        let lit_columns: Vec<usize> = (part * column..to)
            .filter(|&x| (y0..y0 + height).any(|y| lit(x0 + x, y)))
            .collect();
        assert!(
            lit_columns.len() >= 20,
            "column {part} of the totals row has only {} lit columns of text",
            lit_columns.len()
        );
        edges.push((lit_columns[0], lit_columns[lit_columns.len() - 1]));
    }
    for pair in edges.windows(2) {
        assert!(
            pair[1].0 > pair[0].1,
            "totals columns overlap at 712 px: {edges:?}"
        );
    }
}

#[test]
fn the_totals_row_wraps_into_two_rows_of_three_at_the_minimum_width() {
    let (window, buffer) = window_at(&report(), 560 + SIDEBAR, 760);
    let x0 = window.get_totals_x().round() as usize;
    let y0 = window.get_totals_y().round() as usize;
    let width = window.get_totals_width().round() as usize;
    let height = window.get_totals_height().round() as usize;
    assert!(
        (66..=90).contains(&height),
        "the totals row is not two rows of three at 560 px: {height} px tall"
    );
    let lit = |x: usize, y: usize| {
        let pixel = &buffer[y * (560 + SIDEBAR) + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let column = width / 3;
    let half = height / 2;
    for line in 0..2 {
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for part in 0..3 {
            let to = if part == 2 {
                width
            } else {
                (part + 1) * column
            };
            let top = y0 + line * half;
            let lit_columns: Vec<usize> = (part * column..to)
                .filter(|&x| (top..top + half).any(|y| lit(x0 + x, y)))
                .collect();
            assert!(
                lit_columns.len() >= 20,
                "row {line} column {part} of the totals has only {} lit columns of text",
                lit_columns.len()
            );
            edges.push((lit_columns[0], lit_columns[lit_columns.len() - 1]));
        }
        for pair in edges.windows(2) {
            assert!(
                pair[1].0 > pair[0].1,
                "totals columns overlap in row {line} at 560 px: {edges:?}"
            );
        }
    }
    let rightmost = (0..width)
        .rev()
        .find(|&x| (y0..y0 + height).any(|y| lit(x0 + x, y)))
        .unwrap_or(0);
    assert!(
        rightmost >= column * 2 + column * 2 / 5,
        "the last totals value stops at x={rightmost}, so it is cut off"
    );
}

#[test]
fn the_tokens_tab_shows_processed_tokens_instead_of_money() {
    let window = shown(report());
    state(&window).set_tab(1);
    render(&window, &report());
    assert_eq!(state(&window).get_total().to_string(), "≥330M");
    render(
        &window,
        &UsageReport {
            complete: true,
            ..report()
        },
    );
    assert_eq!(state(&window).get_total().to_string(), "330M");
    assert_eq!(
        state(&window).get_chart_title().to_string(),
        "Daily processed tokens"
    );
    assert_eq!(
        state(&window).get_types_title().to_string(),
        "Tokens by type"
    );
    assert_eq!(
        state(&window)
            .get_agents()
            .row_data(0)
            .expect("a row")
            .amount
            .to_string(),
        "330M"
    );
    assert_eq!(
        state(&window)
            .get_agents()
            .row_data(0)
            .expect("a row")
            .secondary
            .to_string(),
        "100.0 % · $5,610.20"
    );
}

#[test]
fn the_breakdown_switches_between_models_and_days() {
    let window = shown(report());
    let labels: Vec<String> = (0..state(&window).get_breakdown().row_count())
        .map(|row| {
            state(&window)
                .get_breakdown()
                .row_data(row)
                .expect("a row")
                .leading
                .to_string()
        })
        .collect();
    assert_eq!(labels, ["opus", "qwen"].map(String::from));
    let first = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the first model");
    assert_eq!(first.amount.to_string(), "$5,610.20");
    assert_eq!(first.tokens.to_string(), "330M");
    state(&window).set_breakdown_choice(1);
    render(&window, &report());
    let days: Vec<String> = (0..state(&window).get_breakdown().row_count())
        .map(|row| {
            state(&window)
                .get_breakdown()
                .row_data(row)
                .expect("a row")
                .leading
                .to_string()
        })
        .collect();
    assert_eq!(days, ["Nov 29", "Nov 27"].map(String::from));
    assert_eq!(
        state(&window)
            .get_breakdown()
            .row_data(0)
            .expect("the newest day")
            .amount
            .to_string(),
        "$5,200.31"
    );
}

fn lit_bands(
    buffer: &[slint::Rgb8Pixel],
    width: usize,
    height: usize,
    x0: usize,
    x1: usize,
) -> Vec<(usize, usize)> {
    let mut bands: Vec<(usize, usize)> = Vec::new();
    for y in 0..height {
        if !(x0..x1).any(|x| {
            let pixel = &buffer[y * width + x];
            pixel.r.max(pixel.g).max(pixel.b) > 60
        }) {
            continue;
        }
        match bands.last_mut() {
            Some(band) if y <= band.1 + 1 => band.1 = y,
            _ => bands.push((y, y)),
        }
    }
    bands
}

fn runs(
    y0: usize,
    y1: usize,
    x0: usize,
    x1: usize,
    lit: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for x in x0..x1 {
        if !(y0..=y1).any(|y| lit(x, y)) {
            continue;
        }
        match out.last_mut() {
            Some(run) if x <= run.1 + 2 => run.1 = x,
            _ => out.push((x, x)),
        }
    }
    out
}

#[test]
fn the_total_is_drawn_whole_inside_the_scroll_area() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let white = |x: usize, y: usize| {
        let p = &buffer[y * (712 + SIDEBAR) + x];
        p.r > 200 && p.g > 200 && p.b > 200
    };
    let stray = (185..212).any(|y| (SIDEBAR..SIDEBAR + 20).any(|x| white(x, y)));
    assert!(!stray, "text is painted inside the left padding");
    let first = runs(185, 212, SIDEBAR + 20, SIDEBAR + 260, white)
        .into_iter()
        .next()
        .expect("nothing is drawn in the total row");
    assert!(
        first.1 - first.0 >= 10,
        "the first glyph of the total is only {} px wide, so the dollar sign is cut off",
        first.1 - first.0
    );
}

#[test]
fn the_agent_rows_carry_a_dot_in_their_colour() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let orange = |x: usize, y: usize| {
        let p = &buffer[y * (712 + SIDEBAR) + x];
        p.r > 150 && p.g > 60 && p.g < 180 && p.b < 140
    };
    let stray = (220..310).any(|y| (SIDEBAR..SIDEBAR + 20).any(|x| orange(x, y)));
    assert!(!stray, "the dot is painted inside the left padding");
    let dot = runs(220, 310, SIDEBAR + 20, SIDEBAR + 36, orange);
    assert!(
        !dot.is_empty(),
        "no orange dot left of the agent name in rows 220..310"
    );
    let report_with_models = report();
    state(&window).set_breakdown_choice(1);
    render(&window, &report_with_models);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let has_dot = (420..620).any(|y| {
        (SIDEBAR + 20..SIDEBAR + 30).any(|x| {
            let p = &buffer[y * (712 + SIDEBAR) + x];
            (p.r > 150 && p.g > 60 && p.g < 180 && p.b < 140)
                || (p.b > 150 && p.b as i16 - p.r as i16 > 100)
        })
    });
    assert!(has_dot, "no agent-coloured dot left of the model names");
}

#[test]
fn agent_names_are_drawn_not_elided_at_the_real_window_size() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let white = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r > 200 && pixel.g > 200 && pixel.b > 200
    };
    let longest = runs(180, 360, SIDEBAR + 38, SIDEBAR + 100, white)
        .into_iter()
        .map(|(from, to)| to - from)
        .max()
        .unwrap_or(0);
    assert!(
        longest >= 35,
        "the longest white text run in the agent name column is {longest} px, so names are elided"
    );
}

#[test]
fn the_agents_list_stays_packed_under_the_total_in_a_tall_window() {
    let mut report = report();
    report.complete = true;
    let window = fresh_window();
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 1100);
    let bands: Vec<(usize, usize)> =
        lit_bands(&buffer, 712 + SIDEBAR, 1100, SIDEBAR + 58, SIDEBAR + 78)
            .into_iter()
            .filter(|band| band.0 >= 180)
            .collect();
    assert!(
        bands.len() >= 3,
        "only {} text bands cross the agent-name column below the top bar",
        bands.len()
    );
    let total = bands[0];
    let first_agent = bands[2];
    assert!(
        first_agent.0.saturating_sub(total.1) <= 80,
        "the first agent row starts at y={} while the total ends at y={}",
        first_agent.0,
        total.1
    );
}

#[test]
fn the_dominant_layers_line_is_drawn_in_its_own_colour() {
    let mut report = report();
    report.points[1].providers = Some(vec![
        used(Provider::Claude, 60.0, 4_000_000),
        used(Provider::OpenCode, 0.31, 12_345),
    ]);
    report.points[2].providers = Some(vec![used(Provider::Claude, 5200.00, 300_000_000)]);
    let window = shown(report);
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let chart_x = window.get_chart_x().round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let chart_w = window.get_chart_width().round() as usize;
    let x = chart_x + chart_w - 4;
    let top = (chart_y + 2..chart_y + 140)
        .find(|&y| {
            let pixel = &buffer[y * (712 + SIDEBAR) + x];
            let high = pixel.r.max(pixel.g).max(pixel.b);
            let low = pixel.r.min(pixel.g).min(pixel.b);
            high > 60 && high.saturating_sub(low) > 40
        })
        .expect("the chart stays empty");
    let pixel = &buffer[top * (712 + SIDEBAR) + x];
    assert!(
        pixel.r > pixel.b,
        "the first lit pixel at x={x} is rgb({}, {}, {}), not the dominant layer's colour",
        pixel.r,
        pixel.g,
        pixel.b
    );
}

#[test]
fn the_last_breakdown_row_is_reachable_by_scrolling() {
    let mut report = report();
    report.breakdown = (0..30)
        .map(|day| {
            let start = utc("2026-11-29T00:00:00Z") - chrono::Duration::days(day);
            TimeShare {
                start_local: start.naive_utc(),
                start,
                usd: day as f64,
                processed_tokens: 1_000,
            }
        })
        .collect();
    let window = fresh_window();
    state(&window).set_breakdown_choice(1);
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    let before = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    state(&window).set_scroll_y(400.0);
    let after = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    assert_ne!(before, after, "scrolling does not move the content");
    assert!(
        state(&window).get_scroll_y() > 0.0,
        "the viewport does not scroll"
    );
}

#[test]
fn a_redelivered_report_keeps_the_scroll_and_a_requested_one_goes_to_the_top() {
    let mut report = report();
    report.period = UsagePeriod::Days30;
    report.breakdown = (0..30)
        .map(|day| {
            let start = utc("2026-11-29T00:00:00Z") - chrono::Duration::days(day);
            TimeShare {
                start_local: start.naive_utc(),
                start,
                usd: day as f64,
                processed_tokens: 1_000,
            }
        })
        .collect();
    let window = open_window();
    state(&window).set_breakdown_choice(1);
    state(&window).set_period(period_index(report.period));
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle.clone());
    panel.refresh();
    deliver(&handle, report.clone());
    crate::test_platform::render_last_window((712 + SIDEBAR) as u32, 620);
    state(&window).set_scroll_y(160.0);
    crate::test_platform::render_last_window((712 + SIDEBAR) as u32, 620);
    let scrolled = state(&window).get_scroll_y();
    assert!(scrolled > 0.0, "the fixture must scroll");

    deliver(&handle, report);
    assert_eq!(state(&window).get_scroll_y(), scrolled);

    panel.refresh();
    assert_eq!(state(&window).get_scroll_y(), 0.0);
}

#[test]
fn axis_labels_show_whole_dollars_and_compact_tokens() {
    let window = shown(report());
    let labels: Vec<String> = (0..state(&window).get_ticks().row_count())
        .map(|row| {
            state(&window)
                .get_ticks()
                .row_data(row)
                .expect("a tick")
                .label
                .to_string()
        })
        .collect();
    assert_eq!(labels, ["$0", "$2,000", "$4,000", "$6,000"]);
    assert_eq!(axis_amount(0.25, false), "$0.25");
    assert_eq!(axis_amount(1_000_000_000.0, true), "1B");
    assert_eq!(axis_amount(300_000_000.0, true), "300M");
}

#[test]
fn model_dots_take_the_colour_of_their_agent() {
    let window = shown(report());
    let claude = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(claude.colour, window.global::<Theme>().get_claude());
    let opencode = state(&window)
        .get_breakdown()
        .row_data(1)
        .expect("the qwen row");
    assert_eq!(opencode.colour, window.global::<Theme>().get_blue());
}

#[test]
fn the_agent_reported_type_appears_only_when_it_is_not_zero() {
    let window = shown(report());
    let labels: Vec<String> = (0..state(&window).get_types().row_count())
        .map(|row| {
            state(&window)
                .get_types()
                .row_data(row)
                .expect("a type")
                .label
                .to_string()
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Input",
            "Cache read",
            "Cache write",
            "Output",
            "Priced by agent"
        ]
        .map(String::from)
    );
    let mut complete = report();
    complete.cost_by_type.agent_reported = 0.0;
    render(&window, &complete);
    assert_eq!(state(&window).get_types().row_count(), 4);
}

#[test]
fn a_stale_reply_for_an_old_period_is_ignored() {
    let window = fresh_window();
    state(&window).set_period(0);
    state(&window).set_requested_period(0);
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    deliver(&handle, report());
    assert!(
        state(&window).get_loading(),
        "a stale reply must not end the spinner"
    );
    assert_eq!(state(&window).get_agents().row_count(), 0);
    assert!(handle.lock().unwrap().report.is_none());
}

#[test]
fn a_fresh_reply_ends_the_spinner_and_fills_the_chart() {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let width = 712usize + SIDEBAR;
    let lit_in = |buffer: &[slint::Rgb8Pixel], x0: usize, x1: usize, y0: usize, y1: usize| {
        (y0..y1).any(|y| {
            (x0..x1).any(|x| {
                let pixel = &buffer[y * width + x];
                pixel.r.max(pixel.g).max(pixel.b) > 60
            })
        })
    };
    let before = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    assert!(state(&window).get_loading());
    assert_eq!(state(&window).get_layers().row_count(), 0);
    assert!(
        lit_in(&before, SIDEBAR + 640, SIDEBAR + 700, 70, 110),
        "the spinner area stays dark while loading"
    );
    state(&window).set_requested_period(period_index(UsagePeriod::Days7));
    deliver(&handle, report());
    assert!(!state(&window).get_loading());
    assert_eq!(state(&window).get_layers().row_count(), 2);
    let after = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    assert!(
        !lit_in(&after, SIDEBAR + 640, SIDEBAR + 700, 70, 110),
        "the spinner still shows after the report arrived"
    );
    assert!(
        lit_in(&after, SIDEBAR + 120, SIDEBAR + 620, 240, 400),
        "the chart area stays empty after the report"
    );
}

#[test]
fn number_columns_of_the_breakdown_share_one_right_edge() {
    let mut report = report();
    report.breakdown = vec![
        TimeShare {
            start: utc("2026-11-29T00:00:00Z"),
            start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
            usd: 123.45,
            processed_tokens: 100_000,
        },
        TimeShare {
            start: utc("2026-11-27T00:00:00Z"),
            start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
            usd: 1.0,
            processed_tokens: 999,
        },
    ];
    let window = fresh_window();
    state(&window).set_breakdown_choice(1);
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 760);
    let width = 712usize + SIDEBAR;
    let height = 760usize;
    let lit = |x: usize, y: usize| {
        let pixel = &buffer[y * width + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let rows: Vec<usize> = (0..height)
        .filter(|&y| (SIDEBAR..width).any(|x| lit(x, y)))
        .collect();
    let mut bands: Vec<(usize, usize)> = Vec::new();
    for row in rows {
        match bands.last_mut() {
            Some(band) if row <= band.1 + 1 => band.1 = row,
            _ => bands.push((row, row)),
        }
    }
    assert!(bands.len() >= 3, "the window renders no text rows");
    let second_last = bands[bands.len() - 2];
    let last = bands[bands.len() - 1];
    let right_edge = |band: (usize, usize)| -> usize {
        (SIDEBAR..SIDEBAR + 676)
            .rev()
            .find(|&x| (band.0..=band.1).any(|y| lit(x, y)))
            .unwrap_or(0)
    };
    let first = right_edge(second_last);
    let second = right_edge(last);
    assert!(
        (first as i64 - second as i64).abs() <= 2,
        "the number columns of the two rows end at x={first} and x={second}"
    );
}

fn clock() -> DateTime<Utc> {
    utc("2026-12-04T13:00:00Z")
}

fn bar(
    kind: LimitKind,
    remaining_percent: f64,
    time_left_percent: f64,
    resets_at: &str,
) -> LimitBar {
    LimitBar {
        kind,
        remaining_percent,
        time_left_percent,
        verdict: PaceVerdict::OnTrack,
        resets_at: utc(resets_at),
    }
}

fn limit_bars() -> Vec<LimitBar> {
    vec![
        bar(LimitKind::FiveHour, 89.0, 25.0, "2026-12-04T13:26:00Z"),
        bar(LimitKind::SevenDay, 64.0, 60.0, "2026-12-08T12:00:00Z"),
        bar(
            LimitKind::SevenDayModel("fable".to_string()),
            42.0,
            40.0,
            "2026-12-06T12:30:00Z",
        ),
    ]
}

fn window_with_limits(bars: &[LimitBar]) -> (AppWindow, UsageHandle) {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, bars, clock());
    (window, handle)
}

#[test]
fn the_strip_shows_one_compact_item_per_limit_bar() {
    let (window, _) = window_with_limits(&limit_bars());
    let limits = state(&window).get_limits();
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
    let (window, handle) = window_with_limits(&limit_bars());
    let mut drained = limit_bars();
    drained[0] = bar(LimitKind::FiveHour, 7.5, 20.0, "2026-12-04T14:05:00Z");
    push_limits(&handle, &drained, clock());
    let five = state(&window)
        .get_limits()
        .row_data(0)
        .expect("the 5 h item");
    assert_eq!(five.left_line, "8 % left · +92 % in 1h 5m");
    assert!(five.low, "8 % left must read as low");
}

#[test]
fn the_strip_names_the_limits_as_not_known_yet() {
    let (window, _) = window_with_limits(&[]);
    assert_eq!(state(&window).get_limits().row_count(), 0);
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
fn the_strip_is_visible_above_the_content_at_the_real_size() {
    let window = shown(report());
    state(&window).set_loading(false);
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, &limit_bars(), clock());
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    let orange = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r > 200 && pixel.g > 100 && pixel.g < 200 && pixel.b < 90
    };
    let strip = (124..168).any(|y| (SIDEBAR + 20..SIDEBAR + 250).any(|x| orange(x, y)));
    assert!(strip, "the 5 h limit bar is not drawn in the strip");
    let white = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r > 200 && pixel.g > 200 && pixel.b > 200
    };
    let content = (190..230).any(|y| (SIDEBAR + 20..SIDEBAR + 200).any(|x| white(x, y)));
    assert!(content, "the report content does not start below the strip");
}

fn month_report() -> UsageReport {
    let values: Vec<Option<(f64, f64)>> = (0..30)
        .map(|day| {
            let wave = 90.0 * (day as f64 * 0.7).sin().abs();
            let spike = if day == 12 { 260.0 } else { 0.0 };
            let opencode = if day >= 25 {
                (day - 24) as f64 * 3.0
            } else {
                0.0
            };
            Some((120.0 + wave + spike, opencode))
        })
        .collect();
    let mut report = daily(&values);
    report.period = UsagePeriod::Days30;
    report.complete = true;
    report.cost_by_type = CostByType {
        input: 7.37,
        output: 1040.88,
        cache_write: 1834.71,
        cache_read: 2770.93,
        agent_reported: 0.0,
    };
    report
}

fn window_at(
    report: &UsageReport,
    width: usize,
    height: usize,
) -> (AppWindow, Vec<slint::Rgb8Pixel>) {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, &limit_bars(), clock());
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, report);
    let buffer = crate::test_platform::render_last_window_to_buffer(width as u32, height as u32);
    (window, buffer)
}

fn brightness(pixel: &slint::Rgb8Pixel) -> u8 {
    pixel.r.max(pixel.g).max(pixel.b)
}

#[test]
fn the_chart_grows_with_the_window_and_is_drawn_to_its_right_edge() {
    let mut widths = Vec::new();
    for width in [(712usize + SIDEBAR), (1060 + SIDEBAR)] {
        let (window, buffer) = window_at(&month_report(), width, 700);
        let chart_x = window.get_chart_x().round() as usize;
        let chart_y = window.get_chart_y().round() as usize;
        let chart_width = window.get_chart_width().round() as usize;
        let right = chart_x + chart_width - 2;
        let drawn = (chart_y + 2..chart_y + 148).any(|y| {
            let pixel = &buffer[y * width + right];
            pixel.r > 120 && pixel.r > pixel.b
        });
        assert!(
            drawn,
            "the Claude line does not reach x={right} at width {width}"
        );
        widths.push(chart_width);
    }
    assert!(
        widths[1] >= widths[0] + 300,
        "the chart is {} px wide at 712 and {} px at 1060",
        widths[0],
        widths[1]
    );
}

#[test]
fn opencode_lies_on_the_baseline_where_it_spent_nothing() {
    let (window, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let chart_x = window.get_chart_x().round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let chart_width = window.get_chart_width().round() as usize;
    let blue = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.b as i16 - pixel.r as i16 > 100;
    let columns = (chart_x + 10..chart_x + chart_width / 2)
        .filter(|&x| (chart_y + 140..chart_y + 150).any(|y| blue(&buffer[y * (712 + SIDEBAR) + x])))
        .count();
    assert!(
        columns >= chart_width / 2 - 20,
        "the OpenCode line is on the baseline in only {columns} columns of the left half"
    );
}

#[test]
fn the_type_strip_is_one_bar_without_gaps_and_with_round_ends() {
    let (window, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let x0 = window.get_types_x().round() as usize;
    let y0 = window.get_types_y().round() as usize;
    let width = window.get_types_width().round() as usize;
    let middle = y0 + 5;
    let dark: Vec<usize> = (x0 + 6..x0 + width - 6)
        .filter(|&x| brightness(&buffer[middle * (712 + SIDEBAR) + x]) <= 60)
        .collect();
    assert!(dark.is_empty(), "the bar has dark gaps at x={dark:?}");
    assert!(
        brightness(&buffer[y0 * (712 + SIDEBAR) + x0]) <= 40,
        "the left end of the bar is square"
    );
    assert!(
        brightness(&buffer[y0 * (712 + SIDEBAR) + x0 + width - 1]) <= 40,
        "the right end of the bar is square"
    );
}

#[test]
fn each_legend_amount_sits_next_to_its_label() {
    let (window, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let x0 = window.get_types_x().round() as usize;
    let y0 = window.get_legend_y().round() as usize;
    let lit: Vec<usize> = (x0..x0 + 160)
        .filter(|&x| (y0..y0 + 20).any(|y| brightness(&buffer[y * (712 + SIDEBAR) + x]) > 60))
        .collect();
    let mut groups: Vec<(usize, usize)> = Vec::new();
    for x in lit {
        match groups.last_mut() {
            Some(group) if x <= group.1 + 4 => group.1 = x,
            _ => groups.push((x, x)),
        }
    }
    assert!(
        groups.len() >= 3,
        "the first legend item shows no swatch, label and amount: {groups:?}"
    );
    let gap = groups[2].0 - groups[1].1;
    assert!(
        gap <= 12,
        "the amount starts {gap} px after its label: {groups:?}"
    );
}

#[test]
fn nothing_is_drawn_under_the_scroll_bar_at_any_width() {
    let fluent_scroll_bar = 14.0;
    for width in [(560usize + SIDEBAR), 712 + SIDEBAR, (1060 + SIDEBAR)] {
        let (window, buffer) = window_at(&month_report(), width, 700);
        let bar_left = window.get_scroll_right() - fluent_scroll_bar;
        for (part, right) in [
            ("the content", window.get_content_right()),
            ("the period switch", window.get_period_switch_right()),
        ] {
            assert!(
                right <= bar_left,
                "{part} ends at {right} under the scroll bar from {bar_left} at width {width}"
            );
        }
        let strip_under_bar = (110..180).any(|y| {
            (bar_left.floor() as usize..width).any(|x| brightness(&buffer[y * width + x]) > 30)
        });
        assert!(
            !strip_under_bar,
            "the limits strip reaches under the scroll bar at width {width}"
        );
    }
}

#[test]
fn the_tab_switch_offers_only_cost_and_tokens() {
    let (_, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let lit: Vec<(usize, usize)> = (70..102)
        .flat_map(|y| (SIDEBAR + 205..SIDEBAR + 320).map(move |x| (x, y)))
        .filter(|(x, y)| brightness(&buffer[y * (712 + SIDEBAR) + x]) > 60)
        .collect();
    assert!(
        lit.is_empty(),
        "something is drawn right of the Cost · Tokens switch: {:?}",
        &lit[..lit.len().min(5)]
    );
}

#[test]
fn the_model_week_from_the_snapshot_fits_the_strip_at_the_minimum_width() {
    let mut snapshot = plain_snapshot();
    let mut bars = limit_bars();
    snapshot.model_bars = bars.split_off(2);
    snapshot.bars = bars;
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, &snapshot.usage_window_bars(), clock());
    assert_eq!(
        state(&window)
            .get_limits()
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
fn a_lone_point_is_drawn_in_its_own_agents_colour_whole_at_the_edge() {
    let mut values: Vec<Option<(f64, f64)>> = vec![None; 29];
    values.push(Some((40.0, 0.0)));
    let lone = daily(&values);
    let layers = chart_layers(&lone, false, &colours(), view());
    assert_eq!(
        layers.len(),
        1,
        "a Claude-only point grows an OpenCode layer"
    );
    assert_eq!(
        layers[0].stroke_commands.as_str(),
        "M984.0,0.0 L1000.0,0.0",
        "the lone point at the right edge is cut in half"
    );
    let (window, buffer) = window_at(&lone, 712 + SIDEBAR, 700);
    let chart_x = window.get_chart_x().round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let chart_width = window.get_chart_width().round() as usize;
    let orange = |pixel: &slint::Rgb8Pixel| pixel.r > 150 && pixel.r > pixel.b + 60;
    let blue = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.b > pixel.r + 60;
    let right = chart_x + chart_width;
    let near_top: Vec<&slint::Rgb8Pixel> = (chart_y..chart_y + 4)
        .flat_map(|y| (right - 10..right).map(move |x| (x, y)))
        .map(|(x, y)| &buffer[y * (712 + SIDEBAR) + x])
        .collect();
    let orange_columns = (right - 10..right)
        .filter(|&x| (chart_y..chart_y + 4).any(|y| orange(&buffer[y * (712 + SIDEBAR) + x])))
        .count();
    assert!(
        orange_columns >= 5,
        "the lone Claude point is only {orange_columns} px wide in orange"
    );
    assert!(
        !near_top.iter().any(|pixel| blue(pixel)),
        "the lone Claude point carries a blue OpenCode mark"
    );
}

#[test]
fn a_tiny_share_reads_as_under_a_tenth_not_zero() {
    assert_eq!(percent(0.0055), "<0.1 %");
    assert_eq!(percent(0.0), "0.0 %");
    assert_eq!(percent(0.06), "0.1 %");
    assert_eq!(percent(99.995), "100.0 %");
}

#[test]
fn the_breakdown_headers_follow_the_tab() {
    let window = shown(report());
    assert_eq!(state(&window).get_amount_header(), "Cost");
    assert_eq!(state(&window).get_last_header(), "Tokens");
    state(&window).set_tab(1);
    render(&window, &report());
    assert_eq!(state(&window).get_amount_header(), "Tokens");
    assert_eq!(state(&window).get_last_header(), "Cost");
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(
        opus.amount, "330M",
        "the column under 'Tokens' holds tokens"
    );
    assert_eq!(
        opus.tokens, "$5,610.20",
        "the column under 'Cost' holds money"
    );
}

#[test]
fn the_spent_part_of_a_healthy_limit_is_a_plain_dim_track() {
    let (_, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let five_hour_bar = (110..180)
        .find(|&y| {
            let pixel = &buffer[y * (712 + SIDEBAR) + SIDEBAR + 24];
            pixel.r > 200 && pixel.g > 100 && pixel.b < 90
        })
        .expect("no 5 h bar in the strip");
    let row = five_hour_bar + 2;
    let spent: Vec<&slint::Rgb8Pixel> = (SIDEBAR + 210..SIDEBAR + 224)
        .map(|x| &buffer[row * (712 + SIDEBAR) + x])
        .collect();
    assert!(
        spent
            .iter()
            .all(|pixel| (pixel.r, pixel.g, pixel.b) == (0x2c, 0x2c, 0x2e)),
        "the spent part of the 5 h bar is not the plain track: {spent:?}"
    );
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
    let layers = chart_layers(&report, true, &colours(), view);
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

const SCREEN_WIDTH: u32 = (712 + SIDEBAR) as u32;
const SCREEN_HEIGHT: u32 = 620;
const CHART_HEIGHT: f32 = 150.0;

fn attached(report: &UsageReport, tab: i32) -> (AppWindow, Rc<UsagePanel>) {
    let window = open_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle.clone());
    panel.attach(&window);
    state(&window).set_tab(tab);
    state(&window).set_period(period_index(report.period));
    state(&window).set_requested_period(period_index(report.period));
    deliver(&handle, report.clone());
    (window, panel)
}

fn pointer_to(window: &AppWindow, (x, y): (f32, f32)) {
    let position = slint::LogicalPosition::new(x, y);
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
}

fn over_point(window: &AppWindow, index: usize, count: usize) -> (f32, f32) {
    let share = index as f32 / (count - 1) as f32;
    let width = window.get_chart_width();
    (
        window.get_chart_x() + (share * width).clamp(2.0, width - 2.0),
        window.get_chart_y() + CHART_HEIGHT / 2.0,
    )
}

fn ridge_report() -> UsageReport {
    let values: Vec<Option<(f64, f64)>> = (0..30)
        .map(|day| Some((560.0 + 40.0 * (day as f64 * 0.5).sin(), 20.0)))
        .collect();
    let mut report = daily(&values);
    report.period = UsagePeriod::Days30;
    report
}

fn full_render(report: &UsageReport, hovered: Option<usize>) -> Vec<slint::Rgb8Pixel> {
    full_render_scrolled(report, hovered, 0.0, &[])
}

fn full_render_scrolled(
    report: &UsageReport,
    hovered: Option<usize>,
    scroll: f32,
    limits: &[LimitBar],
) -> Vec<slint::Rgb8Pixel> {
    let (window, panel) = attached(report, 1);
    push_limits(&panel.handle, limits, clock());
    state(&window).set_scroll_y(scroll);
    crate::test_platform::render_last_window(SCREEN_WIDTH, SCREEN_HEIGHT);
    if let Some(index) = hovered {
        pointer_to(&window, over_point(&window, index, report.points.len()));
    }
    crate::test_platform::render_last_window_to_buffer(SCREEN_WIDTH, SCREEN_HEIGHT)
}

struct ReusedScreen {
    window: AppWindow,
    panel: Rc<UsagePanel>,
    screen: Rc<slint::platform::software_renderer::MinimalSoftwareWindow>,
    pixels: Vec<slint::Rgb8Pixel>,
}

impl ReusedScreen {
    fn open(report: &UsageReport) -> ReusedScreen {
        crate::test_platform::install();
        crate::test_platform::reuse_the_buffer_of_the_next_window();
        let (window, panel) = attached(report, 1);
        let screen = crate::test_platform::last_window().expect("the reused-buffer window");
        let mut shown = ReusedScreen {
            window,
            panel,
            screen,
            pixels: vec![slint::Rgb8Pixel::default(); (SCREEN_WIDTH * SCREEN_HEIGHT) as usize],
        };
        shown.redraw();
        shown
    }

    fn redraw(&mut self) {
        crate::test_platform::redraw_into(
            &self.screen,
            &mut self.pixels,
            SCREEN_WIDTH,
            SCREEN_HEIGHT,
        );
    }

    fn wheel(&mut self, delta_y: f32) {
        let (x, y) = (
            self.window.get_chart_x() - 200.0,
            self.window.get_chart_y() + 20.0,
        );
        self.window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(x, y),
                delta_x: 0.0,
                delta_y,
            });
        self.redraw();
    }
}

#[test]
fn a_scrolled_chart_matches_a_full_render() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    for scroll in [37.0, 13.0, 160.0, 90.0, 0.0] {
        state(&screen.window).set_scroll_y(scroll);
        screen.redraw();
        assert_same_pixels(
            &screen.pixels,
            &full_render_scrolled(&report, None, scroll, &[]),
            &format!("scrolled to {scroll}"),
        );
    }
}

#[test]
fn a_chart_scrolled_by_the_wheel_matches_a_full_render() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    for delta in [-40.0, -40.0, 25.0] {
        screen.wheel(delta);
        let scroll = screen.window.get_scrolled_by();
        assert_same_pixels(
            &screen.pixels,
            &full_render_scrolled(&report, None, scroll, &[]),
            &format!("after a wheel step of {delta} to {scroll}"),
        );
    }
    assert!(
        screen.window.get_scrolled_by() > 0.0,
        "the wheel does not scroll"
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
    let first = limit_bars();
    push_limits(&screen.panel.handle, &first, clock());
    screen.redraw();
    assert_same_pixels(
        &screen.pixels,
        &full_render_scrolled(&report, None, 0.0, &first),
        "after the first limits",
    );
    let mut later = limit_bars();
    later[0] = bar(LimitKind::FiveHour, 7.5, 20.0, "2026-12-04T14:05:00Z");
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

#[test]
fn the_chart_matches_a_full_render_after_a_refresh() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    state(&screen.window).set_scroll_y(37.0);
    screen.redraw();
    screen.panel.refresh();
    screen.redraw();
    deliver(&screen.panel.handle, report.clone());
    screen.redraw();
    assert_same_pixels(
        &screen.pixels,
        &full_render(&report, None),
        "after a refresh",
    );
}

fn assert_same_pixels(partial: &[slint::Rgb8Pixel], full: &[slint::Rgb8Pixel], when: &str) {
    let width = SCREEN_WIDTH as usize;
    let differing: Vec<(usize, usize)> = (0..partial.len())
        .filter(|&at| partial[at] != full[at])
        .map(|at| (at % width, at / width))
        .collect();
    let Some(&(x, y)) = differing.first() else {
        return;
    };
    let right = differing.iter().map(|pixel| pixel.0).max().unwrap_or(x);
    let bottom = differing.iter().map(|pixel| pixel.1).max().unwrap_or(y);
    panic!(
        "{when}: {} pixels differ from a full render, first at ({x}, {y}) {:?} vs {:?}, up to ({right}, {bottom})",
        differing.len(),
        partial[y * width + x],
        full[y * width + x]
    );
}

#[test]
fn a_partly_repainted_chart_matches_a_full_render() {
    let report = ridge_report();
    let count = report.points.len();
    crate::test_platform::install();
    crate::test_platform::reuse_the_buffer_of_the_next_window();
    let (window, _panel) = attached(&report, 1);
    let screen = crate::test_platform::last_window().expect("the reused-buffer window");
    let mut pixels = vec![slint::Rgb8Pixel::default(); (SCREEN_WIDTH * SCREEN_HEIGHT) as usize];
    let redraw = |pixels: &mut Vec<slint::Rgb8Pixel>| {
        crate::test_platform::redraw_into(&screen, pixels, SCREEN_WIDTH, SCREEN_HEIGHT);
    };
    redraw(&mut pixels);
    for index in [3, 4, 9, 10, 20, 21, 12] {
        pointer_to(&window, over_point(&window, index, count));
        redraw(&mut pixels);
    }
    assert_same_pixels(&pixels, &full_render(&report, Some(12)), "while hovered");
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerExited);
    redraw(&mut pixels);
    assert_same_pixels(
        &pixels,
        &full_render(&report, None),
        "after the pointer left",
    );
    state(&window).invoke_tab_chosen(0);
    redraw(&mut pixels);
    state(&window).invoke_tab_chosen(1);
    redraw(&mut pixels);
    assert_same_pixels(&pixels, &full_render(&report, None), "after a tab switch");
}

#[test]
fn hovering_without_a_press_shows_the_card() {
    let report = report();
    let (window, _panel) = attached(&report, 0);
    crate::test_platform::render_last_window(SCREEN_WIDTH, SCREEN_HEIGHT);
    pointer_to(&window, over_point(&window, 2, report.points.len()));
    assert!(state(&window).get_hovered(), "a plain hover shows no card");
    assert_eq!(state(&window).get_tip_title(), "Nov 29");
    assert_eq!(state(&window).get_tip_rows().row_count(), 2);
    assert_eq!(state(&window).get_tip_total(), "$5,200.31");
}

#[test]
fn the_card_stays_inside_the_chart_at_both_edges() {
    let report = month_report();
    let last = report.points.len() - 1;
    for width in [560u32, 712, 1060].map(|page| page + SIDEBAR as u32) {
        let (window, _panel) = attached(&report, 1);
        crate::test_platform::render_last_window(width, 700);
        let chart_width = window.get_chart_width();
        for index in [0, last] {
            pointer_to(&window, over_point(&window, index, report.points.len()));
            assert!(
                state(&window).get_hovered(),
                "no card at point {index}, width {width}"
            );
            let left = window.get_card_x();
            let right = left + window.get_card_width();
            let top = window.get_card_y();
            let bottom = top + window.get_card_height();
            let at = format!(
                "point {index}, window {width}: card {left}..{right} x {top}..{bottom} in {chart_width} x {CHART_HEIGHT}"
            );
            assert!(left >= 0.0 && right <= chart_width, "{at}");
            assert!(top >= 0.0 && bottom <= CHART_HEIGHT, "{at}");
            if index == 0 {
                assert!(
                    left >= 8.0,
                    "the card covers the line at the left edge: {at}"
                );
            } else {
                assert!(
                    right <= chart_width - 8.0,
                    "the card covers the line at the right edge: {at}"
                );
            }
        }
    }
}

#[test]
fn the_card_never_covers_the_hover_line_and_stays_in_the_content() {
    let report = month_report();
    let count = report.points.len();
    for width in [560u32, 712, 1060].map(|page| page + SIDEBAR as u32) {
        let (window, _panel) = attached(&report, 1);
        crate::test_platform::render_last_window(width, 700);
        for index in 0..count {
            pointer_to(&window, over_point(&window, index, count));
            assert!(
                state(&window).get_hovered(),
                "no card at point {index}, width {width}"
            );
            let line = window.get_line_x();
            let left = window.get_card_x();
            let right = left + window.get_card_width();
            let at = format!("point {index}, window {width}: line {line}, card {left}..{right}");
            assert!(
                right <= line || left >= line + 1.0,
                "the card covers the line: {at}"
            );
            assert!(
                window.get_chart_x() + left >= window.get_content_x(),
                "the card leaves the content on the left: {at}"
            );
            assert!(right <= window.get_chart_width(), "{at}");
        }
    }
}

fn plain_snapshot() -> IslandSnapshot {
    IslandSnapshot {
        period: magic_island_core::period::Period::default(),
        collapsed: Collapsed::Idle { usd: Some(0.0) },
        live_tokens_per_second: None,
        combined: None,
        rows: Vec::new(),
        bars: Vec::new(),
        model_bars: Vec::new(),
        rings: LimitRings::default(),
        today_usd: 12.5,
        week_usd: 120.0,
        month_usd: Some(1200.0),
        today_models: Vec::new(),
        today_agents: Vec::new(),
        week_models: Vec::new(),
        week_agents: Vec::new(),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models: BTreeSet::new(),
        models_seen: BTreeSet::new(),
        reported_models: BTreeSet::new(),
    }
}

fn expanded_island() -> IslandWindow {
    crate::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_expansion(1.0);
    let view = bridge::expanded_view(
        &plain_snapshot(),
        clock(),
        ShareRings::Off,
        SharePeriod::Today,
        false,
    );
    bridge::IslandOdometers::default().show_expanded(&island, &view);
    island
}

#[test]
fn the_island_footer_shows_a_blue_details_link() {
    let _island = expanded_island();
    let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
    let blue = |x: usize, y: usize| {
        let pixel = &buffer[y * 640 + x];
        pixel.b > 150
            && pixel.b.saturating_sub(pixel.r) > 90
            && pixel.b.saturating_sub(pixel.g) > 50
    };
    let count = (40..200)
        .flat_map(|y| (300..520).map(move |x| (x, y)))
        .filter(|(x, y)| blue(*x, *y))
        .count();
    assert!(
        count >= 40,
        "the footer shows no blue 'Details ›' link ({count} blue pixels)"
    );
}

#[test]
fn refresh_wakes_the_limits_once_and_requests_data_and_the_open_period() {
    let window = open_window();
    state(&window).set_period(0);
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle);
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    let (wake, woken) = mpsc::channel();
    panel.attach_wake(wake);
    panel.refresh();
    assert_eq!(woken.try_recv(), Ok(()), "the limits thread was not woken");
    assert!(
        woken.try_recv().is_err(),
        "the limits thread was woken twice"
    );
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::Refresh),
        "the data thread was not told to reload"
    );
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::UsageRequested(UsagePeriod::Hours24)),
        "the open window's period was not re-requested"
    );
    assert!(
        seen.try_recv().is_err(),
        "the data thread got more than the two events"
    );
}

#[test]
fn refresh_with_the_window_closed_reloads_data_but_requests_no_usage() {
    let panel = UsagePanel::new(usage_handle());
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    let (wake, woken) = mpsc::channel();
    panel.attach_wake(wake);
    panel.refresh();
    assert_eq!(woken.try_recv(), Ok(()), "the limits thread was not woken");
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::Refresh),
        "a closed window must still reload the data"
    );
    assert!(
        seen.try_recv().is_err(),
        "a closed window must not request usage"
    );
}

#[test]
fn refresh_after_the_window_was_closed_requests_no_usage() {
    crate::test_platform::install();
    let panel = UsagePanel::new(usage_handle());
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    let window = new_usage_window().expect("usage window on the software platform");
    panel.attach(&window);
    panel.open(&window);
    window.hide().expect("the window hides");
    while seen.try_recv().is_ok() {}
    panel.refresh();
    assert_eq!(seen.try_recv(), Ok(DataEvent::Refresh));
    assert!(
        seen.try_recv().is_err(),
        "a closed window must not request usage"
    );
}

#[test]
fn refresh_without_a_running_limits_thread_only_skips_the_wake() {
    let window = open_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle);
    let (events, seen) = mpsc::channel();
    panel.attach_sender(events);
    panel.refresh();
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::Refresh),
        "the data thread was not told to reload"
    );
    assert_eq!(
        seen.try_recv(),
        Ok(DataEvent::UsageRequested(UsagePeriod::Days30)),
        "the open window's period was not re-requested"
    );
    assert!(
        seen.try_recv().is_err(),
        "the data thread got more than the two events"
    );
}

#[test]
fn the_refresh_button_is_drawn_right_of_the_period_switch() {
    let window = fresh_window();
    state(&window).set_loading(false);
    let buffer = crate::test_platform::render_last_window_to_buffer((712 + SIDEBAR) as u32, 620);
    assert!(
        window.get_refresh_x() >= window.get_period_switch_right(),
        "the refresh button starts at {} while the period switch ends at {}",
        window.get_refresh_x(),
        window.get_period_switch_right()
    );
    assert!(
        (window.get_refresh_height() - 32.0).abs() < 0.01,
        "the button is {} px tall while the switch is 32 px",
        window.get_refresh_height()
    );
    assert_eq!(
        window.get_refresh_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
    );
    let x0 = window.get_refresh_x().round() as usize;
    let x1 = window.get_refresh_right().round() as usize;
    let y0 = window.get_refresh_y().round() as usize;
    let y1 = (window.get_refresh_y() + window.get_refresh_height()).round() as usize;
    let glyph_ink = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let glyph = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|(x, y)| glyph_ink(*x, *y))
        .count();
    assert!(
        glyph >= 20,
        "the button box holds only {glyph} lit pixels, so the ↻ is not drawn"
    );
}

#[test]
fn a_pointer_click_on_the_usage_refresh_button_refreshes() {
    let window = fresh_window();
    state(&window).set_loading(false);
    crate::test_platform::render_last_window((712 + SIDEBAR) as u32, 620);
    let refreshed = Rc::new(Cell::new(0));
    let counter = Rc::clone(&refreshed);
    state(&window).on_refresh(move || counter.set(counter.get() + 1));
    let position = slint::LogicalPosition::new(
        window.get_refresh_x() + window.get_refresh_width() / 2.0,
        window.get_refresh_y() + window.get_refresh_height() / 2.0,
    );
    let button = slint::platform::PointerEventButton::Left;
    let screen = window.window();
    screen.dispatch_event(WindowEvent::PointerMoved { position });
    screen.dispatch_event(WindowEvent::PointerPressed { position, button });
    screen.dispatch_event(WindowEvent::PointerReleased { position, button });
    screen.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(
        refreshed.get(),
        1,
        "a click on the refresh button at ({}, {}) did not reach it",
        position.x,
        position.y
    );
}
