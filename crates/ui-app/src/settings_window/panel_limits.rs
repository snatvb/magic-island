use std::rc::Rc;

use magic_island_island::LimitGroup;
use magic_island_island::LimitSwitchRow;
use magic_island_island::limit_switch_rows;
use slint::{Model, ModelRc, VecModel};

use super::{SettingsPanel, state};
use crate::{AppWindow, LimitChipView, LimitSwitchRowView};
use magic_island_ui_kit::limit_text::limit_label;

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
        on: row.on,
        chips: ModelRc::from(Rc::new(VecModel::from(chips))),
    }
}

impl SettingsPanel {
    pub(super) fn bind_panel_limits(self: &Rc<Self>, window: &AppWindow) {
        state(window).set_limit_switch_rows(ModelRc::from(self.limit_views.clone()));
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

    pub(super) fn refresh_limit_switches(&self) {
        self.show_limit_switches(&self.latest_limit_groups());
    }

    fn show_limit_switches(&self, groups: &[LimitGroup]) {
        let shown = self.limit_rows.take();
        let rows = limit_switch_rows(groups, &self.settings.borrow(), &shown);
        if shown.is_empty() {
            let views: Vec<LimitSwitchRowView> = rows.iter().map(switch_row_view).collect();
            self.limit_views.set_vec(views);
        }
        for (index, (before, after)) in shown.iter().zip(&rows).enumerate() {
            if before != after {
                self.limit_views.set_row_data(index, switch_row_view(after));
            }
        }
        self.limit_rows.replace(rows);
    }

    fn toggle_limit_window(&self, id: &str) {
        let toggled = self
            .limit_rows
            .borrow()
            .iter()
            .find(|row| row.window_ids().contains(&id))
            .cloned();
        let Some(row) = toggled else {
            return;
        };
        self.settings
            .borrow_mut()
            .panel_limits
            .toggle_window(row.provider, id, &row.window_ids());
        self.commit_panel_limits();
    }

    fn commit_panel_limits(&self) {
        let hidden = self.settings.borrow().panel_limits.clone();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_panel_limits(path, &hidden));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
        self.island.set_hidden_limits(hidden);
        self.refresh_limit_switches();
        self.redraw_rings();
    }
}
