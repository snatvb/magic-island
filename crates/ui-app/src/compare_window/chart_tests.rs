use super::view::{colours, render, tip};
use crate::usage_window::new_usage_window;
use crate::{AppWindow, CompareState};
use chrono::NaiveDate;
use magic_island_domain::period::UsagePeriod;
use magic_island_island::compare::{CompareModel, ComparePoint, CompareQuery, CompareReport};
use slint::{ComponentHandle, Model};

fn test_window() -> AppWindow {
    magic_island_ui_kit::test_platform::install();
    new_usage_window().expect("a window on the software platform")
}

fn model(id: &str, usd: Option<f64>) -> CompareModel {
    CompareModel {
        model: id.to_string(),
        usd,
        diff_percent: None,
        variants: 1,
    }
}

fn point(actual: Option<f64>, models: Vec<Option<f64>>) -> ComparePoint {
    let start_local = NaiveDate::from_ymd_opt(2026, 12, 4)
        .expect("a day")
        .and_hms_opt(0, 0, 0)
        .expect("midnight");
    ComparePoint {
        start: start_local.and_utc(),
        start_local,
        actual,
        models,
    }
}

fn sample_report(
    actual_usd: Option<f64>,
    models: Vec<CompareModel>,
    cumulative: Vec<ComparePoint>,
) -> CompareReport {
    CompareReport {
        query: CompareQuery {
            period: UsagePeriod::Hours24,
            model: None,
            against: Vec::new(),
        },
        built_for: None,
        complete: true,
        used: Vec::new(),
        used_recently: Vec::new(),
        actual_usd,
        models,
        cumulative,
    }
}

fn tip_rows(
    window: &AppWindow,
    report: &CompareReport,
    index: i32,
) -> Option<Vec<(String, String)>> {
    let colours = colours(window, report);
    tip(report, index, &colours).map(|(_, rows)| {
        rows.iter()
            .map(|row| (row.name.to_string(), row.amount.to_string()))
            .collect()
    })
}

#[test]
fn an_unpriced_actual_says_no_price_and_an_unpriced_model_has_no_tip_row() {
    let window = test_window();
    let report = sample_report(
        None,
        vec![model("a", Some(2.5)), model("b", None)],
        vec![point(None, vec![Some(2.5), None])],
    );
    assert_eq!(
        tip_rows(&window, &report, 0),
        Some(vec![
            ("Actual".to_string(), "no price".to_string()),
            ("as a".to_string(), "$2.50".to_string()),
        ])
    );
}

#[test]
fn a_tip_exists_only_for_a_point_of_the_report() {
    let window = test_window();
    let report = sample_report(Some(1.0), Vec::new(), vec![point(Some(1.0), Vec::new())]);
    for (index, expected) in [(0, true), (1, false), (-1, false)] {
        assert_eq!(
            tip_rows(&window, &report, index).is_some(),
            expected,
            "index {index}"
        );
    }
}

#[test]
fn a_legend_row_wraps_before_it_passes_its_width() {
    let window = test_window();
    let long_a = "m".repeat(58);
    let long_b = "n".repeat(58);
    let report = sample_report(
        Some(0.0),
        vec![model(&long_a, Some(1.0)), model(&long_b, Some(2.0))],
        Vec::new(),
    );
    render(&window, &report);
    let rows: Vec<Vec<String>> = window
        .global::<CompareState>()
        .get_legend_rows()
        .iter()
        .map(|row| row.lines.iter().map(|line| line.name.to_string()).collect())
        .collect();
    assert_eq!(
        rows,
        vec![
            vec!["Actual".to_string(), format!("as {long_a}")],
            vec![format!("as {long_b}")],
        ]
    );
}
