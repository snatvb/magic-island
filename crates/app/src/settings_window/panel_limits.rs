use std::rc::Rc;

use magic_island_core::island::LimitGroup;
use magic_island_core::island::LimitSwitchRow;
use magic_island_core::island::limit_switch_rows;
use slint::{Model, ModelRc, VecModel};

use super::{SettingsPanel, state};
use crate::bridge::limit_label;
use crate::config;
use crate::{AppWindow, LimitChipView, LimitSwitchRowView};

fn switch_row_view(row: &LimitSwitchRow) -> LimitSwitchRowView {
    let chips: Vec<LimitChipView> = row
        .windows
        .iter()
        .map(|window| LimitChipView {
            id: window.id.as_str().into(),
            label: limit_label(&window.kind).into(),
            shown: window.shown,
        })
        .collect();
    LimitSwitchRowView {
        provider: row.provider.key().into(),
        name: row.provider.name().into(),
        shown: row.shown,
        chips: ModelRc::from(Rc::new(VecModel::from(chips))),
    }
}

fn same_agents(shown: &[LimitSwitchRow], next: &[LimitSwitchRow]) -> bool {
    shown.len() == next.len()
        && shown
            .iter()
            .zip(next)
            .all(|(before, after)| before.provider == after.provider)
}

impl SettingsPanel {
    pub(super) fn bind_panel_limits(self: &Rc<Self>, window: &AppWindow) {
        state(window).set_limit_switch_rows(ModelRc::from(self.limit_views.clone()));
        let for_agent = Rc::clone(self);
        state(window).on_limit_agent_toggled(move |key| {
            for_agent.toggle_limit_agent(&key);
        });
        let for_window = Rc::clone(self);
        state(window).on_limit_window_toggled(move |id| {
            for_window.toggle_limit_window(&id);
        });
        self.refresh_limit_switches();
    }

    pub fn limits_arrived(&self, groups: &[LimitGroup]) {
        self.show_limit_switches(groups);
        self.limits_reported(groups);
    }

    pub(super) fn latest_limit_groups(&self) -> Vec<LimitGroup> {
        self.latest
            .lock()
            .ok()
            .and_then(|snapshot| {
                snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.limit_groups.clone())
            })
            .unwrap_or_default()
    }

    fn refresh_limit_switches(&self) {
        self.show_limit_switches(&self.latest_limit_groups());
    }

    fn show_limit_switches(&self, groups: &[LimitGroup]) {
        let rows = limit_switch_rows(groups, &self.settings.borrow().panel_limits);
        let shown = self.limit_rows.replace(rows.clone());
        if same_agents(&shown, &rows) {
            for (index, (before, after)) in shown.iter().zip(&rows).enumerate() {
                if before != after {
                    self.limit_views.set_row_data(index, switch_row_view(after));
                }
            }
            return;
        }
        let views: Vec<LimitSwitchRowView> = rows.iter().map(switch_row_view).collect();
        self.limit_views.set_vec(views);
    }

    fn toggle_limit_agent(&self, key: &str) {
        self.settings.borrow_mut().panel_limits.toggle_agent(key);
        self.commit_panel_limits();
    }

    fn toggle_limit_window(&self, id: &str) {
        self.settings.borrow_mut().panel_limits.toggle_window(id);
        self.commit_panel_limits();
    }

    fn commit_panel_limits(&self) {
        let hidden = self.settings.borrow().panel_limits.clone();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_panel_limits(path, &hidden));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
        *self.rings.switches.hidden_limits.borrow_mut() = hidden;
        self.refresh_limit_switches();
        self.redraw_rings();
    }
}
