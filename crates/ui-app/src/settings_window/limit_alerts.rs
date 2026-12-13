use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use magic_island_domain::limits::LimitKind;
use magic_island_island::LimitGroup;
use magic_island_settings::{
    AlertWindow, DEFAULT_THRESHOLDS, LimitAlerts, MAX_THRESHOLDS, ThresholdRejected,
    parse_threshold,
};
use slint::{Model, ModelRc, VecModel};

use super::{SettingsPanel, state};
use crate::{AlertRowView, AppWindow};
use magic_island_ui_kit::limit_text::limit_label;

const NOT_A_PERCENT: &str = "Enter a whole number from 1 to 99";
const ALWAYS_SHOWN: [AlertWindow; 2] = [AlertWindow::FiveHour, AlertWindow::Week];

#[derive(Default)]
pub struct AlertCard {
    windows: RefCell<Vec<AlertWindow>>,
    input: Cell<Option<AlertWindow>>,
    invalid: Cell<bool>,
    views: Rc<VecModel<AlertRowView>>,
}

fn label_kind(window: AlertWindow) -> LimitKind {
    match window {
        AlertWindow::FiveHour => LimitKind::FiveHour,
        AlertWindow::Week => LimitKind::SevenDay,
        AlertWindow::Month => LimitKind::Month,
    }
}

fn shown_windows(groups: &[LimitGroup], alerts: &LimitAlerts) -> Vec<AlertWindow> {
    let reported: BTreeSet<AlertWindow> = groups
        .iter()
        .flat_map(|group| &group.bars)
        .map(|bar| AlertWindow::of(&bar.kind))
        .collect();
    AlertWindow::ALL
        .into_iter()
        .filter(|window| {
            ALWAYS_SHOWN.contains(window)
                || reported.contains(window)
                || customised(alerts, *window)
        })
        .collect()
}

fn customised(alerts: &LimitAlerts, window: AlertWindow) -> bool {
    alerts.thresholds(window) != DEFAULT_THRESHOLDS
}

fn rejection_message(rejected: ThresholdRejected) -> String {
    match rejected {
        ThresholdRejected::OutOfRange => NOT_A_PERCENT.to_string(),
        ThresholdRejected::Duplicate => "Already there".to_string(),
        ThresholdRejected::Full => format!("Up to {MAX_THRESHOLDS} alerts"),
    }
}

fn row_view(
    window: AlertWindow,
    alerts: &LimitAlerts,
    input: Option<AlertWindow>,
    invalid: bool,
) -> AlertRowView {
    let thresholds = alerts.thresholds(window);
    let open = input == Some(window);
    AlertRowView {
        label: limit_label(&label_kind(window)).into(),
        thresholds: ModelRc::from(Rc::new(VecModel::from(
            thresholds
                .iter()
                .map(|&percent| i32::from(percent))
                .collect::<Vec<i32>>(),
        ))),
        can_add: thresholds.len() < MAX_THRESHOLDS,
        input_open: open,
        input_invalid: open && invalid,
    }
}

impl SettingsPanel {
    pub(super) fn bind_limit_alerts(self: &Rc<Self>, window: &AppWindow) {
        state(window).set_limit_alert_rows(ModelRc::from(self.alerts.views.clone()));
        let for_open = Rc::clone(self);
        state(window).on_alert_input_opened(move |row| for_open.open_alert_input(row));
        let for_add = Rc::clone(self);
        state(window).on_alert_added(move |row, text| for_add.add_alert(row, text.as_str()));
        let for_remove = Rc::clone(self);
        state(window).on_alert_removed(move |row, percent| for_remove.remove_alert(row, percent));
        let for_cancel = Rc::clone(self);
        state(window).on_alert_input_cancelled(move || for_cancel.cancel_alert_input());
        self.limits_reported(&self.latest_limit_groups());
    }

    pub(super) fn limits_reported(&self, groups: &[LimitGroup]) {
        let windows = shown_windows(groups, &self.settings.borrow().limit_alerts);
        if self
            .alerts
            .input
            .get()
            .is_some_and(|open| !windows.contains(&open))
        {
            self.alerts.input.set(None);
        }
        *self.alerts.windows.borrow_mut() = windows;
        self.show_alerts();
    }

    fn open_alert_input(&self, row: i32) {
        let Some(window) = self.alert_window_at(row) else {
            return;
        };
        self.alerts.input.set(Some(window));
        self.alerts.invalid.set(false);
        self.show_alerts();
    }

    fn add_alert(&self, row: i32, text: &str) {
        let Some(window) = self.alert_window_at(row) else {
            return;
        };
        let Some(percent) = parse_threshold(text) else {
            return self.reject_alert(NOT_A_PERCENT);
        };
        let mut alerts = self.settings.borrow().limit_alerts.clone();
        match alerts.add(window, percent) {
            Ok(()) => {
                self.alerts.input.set(None);
                self.alerts.invalid.set(false);
                self.commit_alerts(alerts);
            }
            Err(rejected) => self.reject_alert(&rejection_message(rejected)),
        }
    }

    fn reject_alert(&self, message: &str) {
        self.alerts.invalid.set(true);
        self.set_status(message, false);
        self.show_alerts();
    }

    fn remove_alert(&self, row: i32, percent: i32) {
        let (Some(window), Ok(percent)) = (self.alert_window_at(row), u8::try_from(percent)) else {
            return;
        };
        let mut alerts = self.settings.borrow().limit_alerts.clone();
        alerts.remove(window, percent);
        self.cancel_alert_input();
        self.commit_alerts(alerts);
    }

    fn cancel_alert_input(&self) {
        if self.alerts.input.take().is_some() {
            if self.alerts.invalid.replace(false) {
                self.set_status("", true);
            }
            self.show_alerts();
        }
    }

    fn commit_alerts(&self, alerts: LimitAlerts) {
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_limit_alerts(path, &alerts));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
        self.settings.borrow_mut().limit_alerts = alerts;
        self.show_alerts();
    }

    fn alert_window_at(&self, row: i32) -> Option<AlertWindow> {
        let index = usize::try_from(row).ok()?;
        self.alerts.windows.borrow().get(index).copied()
    }

    fn show_alerts(&self) {
        let settings = self.settings.borrow();
        let input = self.alerts.input.get();
        let invalid = self.alerts.invalid.get();
        let views: Vec<AlertRowView> = self
            .alerts
            .windows
            .borrow()
            .iter()
            .map(|&window| row_view(window, &settings.limit_alerts, input, invalid))
            .collect();
        let rows = &self.alerts.views;
        while rows.row_count() > views.len() {
            rows.remove(rows.row_count() - 1);
        }
        for (index, view) in views.into_iter().enumerate() {
            if index < rows.row_count() {
                rows.set_row_data(index, view);
            } else {
                rows.push(view);
            }
        }
    }
}
