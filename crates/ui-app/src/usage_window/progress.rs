use magic_island_domain::period::UsagePeriod;
use magic_island_island::usage::{UsagePoint, UsageReport};
use magic_island_ledger::LedgerProgress;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::point_share;
use crate::{AppWindow, ChartBand, UsageState};

const LOWER_BOUND_NOTE: &str = "Some days are not stored yet, so this is a lower bound.";

pub(super) fn show(window: &AppWindow, report: &UsageReport) {
    let state = window.global::<UsageState>();
    let status = status_text(&report.ledger);
    let note = lower_bound_note(report, status.is_some());
    let counting = is_counting(&report.ledger);
    state.set_counting(counting);
    state.set_breathing(report.ledger.loading);
    state.set_status_text(SharedString::from(status.as_deref().unwrap_or_default()));
    state.set_note(SharedString::from(note.unwrap_or_default()));
    state.set_progress_shown(counting && report.ledger.needed > 0);
    state.set_progress(progress_fraction(&report.ledger));
    state.set_pending_bands(ModelRc::new(VecModel::from(pending_bands(report))));
}

fn is_counting(ledger: &LedgerProgress) -> bool {
    ledger.recounting || !ledger.pending.is_empty()
}

pub(super) fn status_text(ledger: &LedgerProgress) -> Option<String> {
    if ledger.recounting {
        return Some(recounting_text(ledger));
    }
    if ledger.loading {
        return Some(format!(
            "Counting older days… {} of {}",
            ledger.stored, ledger.needed
        ));
    }
    if !ledger.pending.is_empty() {
        return Some(format!(
            "Older days paused at {} of {}. Next try within an hour.",
            ledger.stored, ledger.needed
        ));
    }
    None
}

fn recounting_text(ledger: &LedgerProgress) -> String {
    if ledger.needed == 0 {
        return "Recounting older days…".to_owned();
    }
    format!(
        "Recounting older days… {} of {}",
        ledger.stored, ledger.needed
    )
}

fn lower_bound_note(report: &UsageReport, status_shown: bool) -> Option<&'static str> {
    let unstored_days = !report.complete && report.period != UsagePeriod::Hours24;
    (unstored_days && !status_shown).then_some(LOWER_BOUND_NOTE)
}

fn progress_fraction(ledger: &LedgerProgress) -> f32 {
    if ledger.needed == 0 {
        return 0.0;
    }
    ledger.stored as f32 / ledger.needed as f32
}

pub(super) fn pending_bands(report: &UsageReport) -> Vec<ChartBand> {
    let count = report.points.len();
    pending_runs(report)
        .into_iter()
        .map(|(first, last)| band(first, last, count))
        .collect()
}

fn pending_runs(report: &UsageReport) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (index, point) in report.points.iter().enumerate() {
        if !is_pending(report, point) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.1 + 1 == index => run.1 = index,
            _ => runs.push((index, index)),
        }
    }
    runs
}

fn is_pending(report: &UsageReport, point: &UsagePoint) -> bool {
    report.ledger.pending.contains(&point.start_local.date())
}

fn band(first: usize, last: usize, count: usize) -> ChartBand {
    let half_step = band_step(count) / 2.0;
    ChartBand {
        start: (point_share(first, count) - half_step).clamp(0.0, 1.0),
        end: (point_share(last, count) + half_step).clamp(0.0, 1.0),
    }
}

fn band_step(count: usize) -> f32 {
    if count < 2 {
        return 2.0;
    }
    1.0 / (count - 1) as f32
}
