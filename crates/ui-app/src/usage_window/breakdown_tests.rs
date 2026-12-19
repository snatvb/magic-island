use super::{new_usage_window, period_index, render, state};
use crate::AppWindow;
use chrono::{DateTime, Utc};
use magic_island_domain::session::Provider;
use magic_island_island::usage::{
    ModelShare, ProviderShare, ProviderUsage, TimeShare, TypeSplit, UsagePoint, UsageReport,
};
use slint::Model;

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn point(start: &str, providers: Vec<ProviderUsage>) -> UsagePoint {
    let start = utc(start);
    UsagePoint {
        start,
        start_local: start.naive_utc(),
        providers: Some(providers),
    }
}

fn used(provider: Provider, usd: f64, processed_tokens: u64) -> ProviderUsage {
    ProviderUsage {
        provider,
        usd,
        processed_tokens,
        split: TypeSplit::default(),
    }
}

fn report() -> UsageReport {
    UsageReport {
        period: magic_island_domain::period::UsagePeriod::Days7,
        points: vec![
            point(
                "2026-11-27T00:00:00Z",
                vec![used(Provider::Claude, 10.0, 1000)],
            ),
            point(
                "2026-11-28T00:00:00Z",
                vec![
                    used(Provider::Claude, 20.0, 2000),
                    used(Provider::OpenCode, 3.0, 300),
                ],
            ),
            point(
                "2026-11-29T00:00:00Z",
                vec![used(Provider::OpenCode, 4.0, 400)],
            ),
        ],
        complete: true,
        ledger: magic_island_ledger::LedgerProgress::default(),
        usd: 42.0,
        processed_tokens: 4200,
        providers: vec![
            ProviderShare {
                provider: Provider::Claude,
                usd: 35.0,
                processed_tokens: 3500,
                share_percent: 83.3,
            },
            ProviderShare {
                provider: Provider::OpenCode,
                usd: 7.0,
                processed_tokens: 700,
                share_percent: 16.7,
            },
        ],
        tokens: Default::default(),
        cost_by_type: Default::default(),
        cache_savings_usd: 0.0,
        models: vec![
            ModelShare {
                label: "opus".to_string(),
                provider: Provider::Claude,
                usd: 30.0,
                processed_tokens: 3000,
                share_percent: 71.4,
                split: TypeSplit::default(),
            },
            ModelShare {
                label: "haiku".to_string(),
                provider: Provider::Claude,
                usd: 5.0,
                processed_tokens: 500,
                share_percent: 11.9,
                split: TypeSplit::default(),
            },
            ModelShare {
                label: "qwen".to_string(),
                provider: Provider::OpenCode,
                usd: 7.0,
                processed_tokens: 700,
                share_percent: 16.7,
                split: TypeSplit::default(),
            },
        ],
        breakdown: vec![
            TimeShare {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                usd: 4.0,
                processed_tokens: 400,
                split: TypeSplit::default(),
            },
            TimeShare {
                start: utc("2026-11-28T00:00:00Z"),
                start_local: utc("2026-11-28T00:00:00Z").naive_utc(),
                usd: 23.0,
                processed_tokens: 2300,
                split: TypeSplit::default(),
            },
            TimeShare {
                start: utc("2026-11-27T00:00:00Z"),
                start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                usd: 10.0,
                processed_tokens: 1000,
                split: TypeSplit::default(),
            },
        ],
    }
}

fn window_with(choice: i32, harness_index: i32, search: &str) -> AppWindow {
    magic_island_ui_kit::test_platform::install();
    let window = new_usage_window().expect("a window on the software platform");
    let report = report();
    let state = state(&window);
    state.set_requested_period(period_index(report.period));
    state.set_breakdown_choice(choice);
    state.set_breakdown_harness_index(harness_index);
    state.set_breakdown_search(search.into());
    render(&window, &report);
    window
}

fn leading(window: &AppWindow) -> Vec<String> {
    let rows = state(window).get_breakdown();
    (0..rows.row_count())
        .map(|index| rows.row_data(index).expect("a row").leading.to_string())
        .collect()
}

#[test]
fn the_breakdown_filters_by_harness_and_search_in_both_modes() {
    let cases: [(i32, i32, &str, Vec<&str>); 5] = [
        (0, 1, "", vec!["opus", "haiku"]),
        (0, 1, "op", vec!["opus"]),
        (1, 1, "", vec!["Nov 28", "Nov 27"]),
        (1, 2, "", vec!["Nov 29", "Nov 28"]),
        (0, 1, "zzz", vec![]),
    ];
    for (choice, harness, search, expected) in cases {
        let window = window_with(choice, harness, search);
        assert_eq!(
            leading(&window),
            expected.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            "choice {choice} harness {harness} search {search:?}"
        );
    }
}

#[test]
fn a_day_row_shows_the_chosen_harnesses_own_amounts() {
    let window = window_with(1, 1, "");
    let rows = state(&window).get_breakdown();
    let nov28 = rows.row_data(0).expect("the Nov 28 row");
    assert_eq!(nov28.amount.to_string(), "$20.00");
    assert_eq!(nov28.tokens.to_string(), "2k");
    let nov27 = rows.row_data(1).expect("the Nov 27 row");
    assert_eq!(nov27.amount.to_string(), "$10.00");
    assert_eq!(nov27.tokens.to_string(), "1k");
}

#[test]
fn an_empty_filter_over_rows_marks_the_table_empty() {
    let window = window_with(0, 1, "zzz");
    assert!(state(&window).get_breakdown_empty());
    let unfiltered = window_with(0, 0, "");
    assert!(!state(&unfiltered).get_breakdown_empty());
}
