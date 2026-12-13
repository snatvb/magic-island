use slint::Model;

use super::view;
use super::{ComparePanel, state};
use crate::AppWindow;

impl ComparePanel {
    pub(super) fn toggle_edit(&self, window: &AppWindow) {
        let editing = !state(window).get_editing();
        state(window).set_editing(editing);
        if editing {
            self.refresh_edit(window);
        }
    }

    pub(super) fn set_checked(&self, window: &AppWindow, index: i32, on: bool) {
        let Some(model) = self.edit_model(window, index) else {
            return;
        };
        let against = {
            let mut shared = self.handle.lock().unwrap();
            if on {
                if !shared.against.contains(&model) {
                    shared.against.push(model);
                }
            } else {
                shared.against.retain(|x| *x != model);
            }
            shared.against.clone()
        };
        self.commit(window, against);
    }

    pub(super) fn only(&self, window: &AppWindow, index: i32) {
        let Some(model) = self.edit_model(window, index) else {
            return;
        };
        self.commit(window, vec![model]);
    }

    pub(super) fn edit_all(&self, window: &AppWindow) {
        let against = {
            let shared = self.handle.lock().unwrap();
            shared
                .prices
                .offered_models(super::seen_models(shared.report.as_ref()))
                .into_iter()
                .collect()
        };
        self.commit(window, against);
    }

    pub(super) fn edit_none(&self, window: &AppWindow) {
        self.commit(window, Vec::new());
    }

    pub(super) fn edit_used(&self, window: &AppWindow) {
        let against = {
            let shared = self.handle.lock().unwrap();
            shared
                .report
                .as_ref()
                .map(|report| report.used_recently.clone())
                .unwrap_or_default()
        };
        self.commit(window, against);
    }

    pub(super) fn refresh_search(&self, window: &AppWindow) {
        let search = state(window).get_search().to_string();
        self.handle.lock().unwrap().search = search;
        self.refresh_edit(window);
    }

    pub(super) fn choose_provider_group(&self, window: &AppWindow, index: i32) {
        state(window).set_provider_group_index(index);
        self.refresh_edit(window);
    }

    fn edit_model(&self, window: &AppWindow, index: i32) -> Option<String> {
        let row = state(window)
            .get_edit_rows()
            .row_data(usize::try_from(index).ok()?)?;
        Some(row.model.to_string())
    }

    pub(super) fn commit(&self, window: &AppWindow, against: Vec<String>) {
        {
            let mut shared = self.handle.lock().unwrap();
            shared.against = against.clone();
            shared.saved = Some(against.clone());
        }
        self.settings.borrow_mut().compare_against = Some(against.clone());
        if let Some(path) = self.settings_file.as_deref() {
            let _ = magic_island_store::save_compare_against(path, &against);
        }
        self.refresh_edit(window);
        self.request(window);
    }

    fn refresh_edit(&self, window: &AppWindow) {
        let (rows, groups, index) = {
            let shared = self.handle.lock().unwrap();
            let seen = super::seen_models(shared.report.as_ref());
            let saved = shared.saved.as_deref().unwrap_or_default();
            let groups = view::provider_groups(&view::EditQuery {
                prices: &shared.prices,
                search: "",
                group: None,
                against: &shared.against,
                saved,
                seen: &seen,
            });
            let index = state(window)
                .get_provider_group_index()
                .clamp(0, groups.len() as i32 - 1);
            let rows = view::edit_rows(&view::EditQuery {
                prices: &shared.prices,
                search: &shared.search,
                group: (index > 0).then(|| groups[index as usize].as_str()),
                against: &shared.against,
                saved,
                seen: &seen,
            });
            (rows, groups, index)
        };
        state(window).set_provider_group_index(index);
        state(window).set_provider_groups(super::model(groups));
        state(window).set_edit_rows(super::model(rows));
    }
}
