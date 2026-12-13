use super::*;
use crate::usage_window::progress::{pending_bands, status_text};
use chrono::{NaiveDate, TimeDelta};
use magic_island_ledger::LedgerProgress;

type BandCase = (usize, Vec<i64>, Vec<(f64, f64)>);

fn day(offset: i64) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 1).expect("valid date") + TimeDelta::days(offset)
}

fn days(count: i64) -> Vec<NaiveDate> {
    (0..count).map(day).collect()
}

fn points(count: usize) -> Vec<UsagePoint> {
    (0..count)
        .map(|index| {
            let start = utc("2026-11-01T00:00:00Z") + TimeDelta::days(index as i64);
            UsagePoint {
                start,
                start_local: start.naive_utc(),
                providers: None,
            }
        })
        .collect()
}

fn counted_month(ledger: LedgerProgress) -> UsageReport {
    UsageReport {
        period: UsagePeriod::Days30,
        points: points(30),
        complete: ledger.pending.is_empty() && !ledger.recounting,
        ledger,
        ..report()
    }
}

fn paused_at_12_of_23() -> LedgerProgress {
    LedgerProgress {
        needed: 23,
        stored: 12,
        pending: days(11),
        ..Default::default()
    }
}

fn loading_at_12_of_23() -> LedgerProgress {
    LedgerProgress {
        loading: true,
        ..paused_at_12_of_23()
    }
}

#[test]
fn the_status_line_names_the_state_and_the_count() {
    let cases = [
        (
            LedgerProgress {
                recounting: true,
                ..paused_at_12_of_23()
            },
            Some("Recounting older days… 12 of 23"),
        ),
        (
            LedgerProgress {
                recounting: true,
                ..Default::default()
            },
            Some("Recounting older days…"),
        ),
        (loading_at_12_of_23(), Some("Counting older days… 12 of 23")),
        (
            paused_at_12_of_23(),
            Some("Older days paused at 12 of 23. Next try within an hour."),
        ),
        (
            LedgerProgress {
                needed: 23,
                stored: 23,
                ..Default::default()
            },
            None,
        ),
    ];
    for (ledger, expected) in cases {
        assert_eq!(status_text(&ledger).as_deref(), expected, "{ledger:?}");
    }
}

#[test]
fn pending_days_become_one_band_per_continuous_run() {
    let cases: Vec<BandCase> = vec![
        (30, (0..=10).collect(), vec![(0.0, 21.0 / 58.0)]),
        (
            30,
            vec![0, 1, 2, 10, 11],
            vec![(0.0, 5.0 / 58.0), (19.0 / 58.0, 23.0 / 58.0)],
        ),
        (30, vec![], vec![]),
        (1, vec![0], vec![(0.0, 1.0)]),
        (30, (27..=29).collect(), vec![(53.0 / 58.0, 1.0)]),
    ];
    for (count, pending, expected) in cases {
        let mut lagging = report();
        lagging.points = points(count);
        lagging.ledger.pending = pending.iter().map(|offset| day(*offset)).collect();
        let actual: Vec<(f64, f64)> = pending_bands(&lagging)
            .iter()
            .map(|band| (f64::from(band.start), f64::from(band.end)))
            .collect();
        assert_eq!(
            actual.len(),
            expected.len(),
            "bands for {pending:?} of {count}"
        );
        for (got, want) in actual.iter().zip(&expected) {
            assert!(
                (got.0 - want.0).abs() < 1e-6 && (got.1 - want.1).abs() < 1e-6,
                "{got:?} != {want:?} for {pending:?} of {count}"
            );
        }
    }
}

#[test]
fn the_window_follows_the_ledger_progress_of_the_report() {
    let counting = shown(counted_month(loading_at_12_of_23()));
    let status = state(&counting);
    assert!(status.get_counting());
    assert!(status.get_breathing());
    assert!(status.get_progress_shown());
    assert!((status.get_progress() - 12.0 / 23.0).abs() < 1e-6);
    assert_eq!(
        status.get_status_text().to_string(),
        "Counting older days… 12 of 23"
    );
    assert_eq!(status.get_note().to_string(), "");
    assert_eq!(status.get_pending_bands().row_count(), 1);

    let paused = shown(counted_month(paused_at_12_of_23()));
    let status = state(&paused);
    assert!(status.get_counting());
    assert!(!status.get_breathing());
    assert_eq!(
        status.get_status_text().to_string(),
        "Older days paused at 12 of 23. Next try within an hour."
    );

    let finished = shown(counted_month(LedgerProgress {
        needed: 23,
        stored: 23,
        ..Default::default()
    }));
    let status = state(&finished);
    assert!(!status.get_counting());
    assert!(!status.get_breathing());
    assert_eq!(status.get_status_text().to_string(), "");
    assert!(!status.get_progress_shown());
    assert_eq!(status.get_progress(), 1.0);
    assert_eq!(status.get_pending_bands().row_count(), 0);

    let recounting_without_days = shown(counted_month(LedgerProgress {
        recounting: true,
        ..Default::default()
    }));
    let status = state(&recounting_without_days);
    assert!(status.get_counting());
    assert!(!status.get_progress_shown());
    assert_eq!(status.get_progress(), 0.0);
}

#[test]
fn the_lower_bound_note_stays_for_an_incomplete_report_without_ledger_status() {
    let window = shown(report());
    assert_eq!(state(&window).get_status_text().to_string(), "");
    assert_eq!(
        state(&window).get_note().to_string(),
        "Some days are not stored yet, so this is a lower bound."
    );
}

#[test]
fn the_status_line_fits_the_column_on_one_line() {
    let (window, _) = window_at(&counted_month(loading_at_12_of_23()), 1060 + SIDEBAR, 700);
    let height = state(&window).get_status_line_height();
    assert!(
        height > 0.0 && height < 20.0,
        "the status line is {height} px tall, so it wraps in the 220 px column"
    );
}

#[test]
fn a_band_lies_over_the_days_being_counted() {
    let month = counted_month(loading_at_12_of_23());
    let (window, with_band) = window_at(&month, 1060 + SIDEBAR, 700);
    let width = 1060 + SIDEBAR;
    let chart_x = window.get_chart_x();
    let chart_y = window.get_chart_y();
    let chart_width = window.get_chart_width();
    let band_x = (chart_x + chart_width * 0.1).round() as usize;
    let outside_x = (chart_x + chart_width * 0.9).round() as usize;
    let row = (chart_y + 75.0).round() as usize;
    state(&window).set_pending_bands(slint::ModelRc::new(slint::VecModel::default()));
    let without_band =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(width as u32, 700);
    let pixel = |buffer: &[slint::Rgb8Pixel], x: usize| {
        let p = &buffer[row * width + x];
        (p.r, p.g, p.b)
    };
    assert_ne!(
        pixel(&with_band, band_x),
        pixel(&without_band, band_x),
        "no band over the counted days"
    );
    assert_eq!(
        pixel(&with_band, outside_x),
        pixel(&without_band, outside_x),
        "the band covers the days that are not pending"
    );
}
