use std::collections::BTreeMap;

use magic_island_pricing::PriceSettings;

use super::price_groups::new_group_name;
use super::*;

impl SettingsPanel {
    pub(super) fn price_settings(&self) -> PriceSettings {
        let settings = self.settings.borrow();
        PriceSettings {
            prices: settings.prices.clone(),
            groups: settings.model_groups.clone(),
        }
    }

    pub(super) fn bind_group_callbacks(self: &Rc<SettingsPanel>, window: &AppWindow) {
        let for_member_removed = Rc::clone(self);
        state(window).on_member_removed(move |row, member| {
            for_member_removed.member_removed(row, member);
        });
        let for_member_chosen = Rc::clone(self);
        state(window).on_member_chosen(move |row, member| {
            for_member_chosen.member_chosen(row, member);
        });
        let for_group_chosen = Rc::clone(self);
        state(window).on_group_chosen(move |row, index| {
            for_group_chosen.group_chosen(row, index);
        });
        let for_name_edited = Rc::clone(self);
        state(window).on_name_edited(move |row, text| {
            for_name_edited.name_edited(row, text.to_string());
        });
    }

    pub(super) fn member_removed(&self, row: i32, member: i32) {
        let (Ok(row), Ok(member)) = (usize::try_from(row), usize::try_from(member)) else {
            return;
        };
        let Some(name) = self.group_name_at(row) else {
            return;
        };
        let mut groups = self.settings.borrow().model_groups.clone();
        let Some(members) = groups.get_mut(&name) else {
            return;
        };
        members.remove(member);
        if members.is_empty() {
            groups.remove(&name);
        }
        self.save_groups(groups);
    }

    pub(super) fn member_chosen(&self, row: i32, member: i32) {
        let (Ok(row), Ok(member)) = (usize::try_from(row), usize::try_from(member)) else {
            return;
        };
        let Some(name) = self.group_name_at(row) else {
            return;
        };
        let Some(model) = self
            .rows
            .borrow()
            .get(row)
            .and_then(|row| row.member_options.get(member).cloned())
        else {
            return;
        };
        let mut groups = self.settings.borrow().model_groups.clone();
        groups.entry(name).or_default().push(model);
        self.save_groups(groups);
    }

    pub(super) fn group_chosen(&self, row: i32, index: i32) {
        let (Ok(row), Ok(index)) = (usize::try_from(row), usize::try_from(index)) else {
            return;
        };
        let rows = self.rows.borrow();
        let Some(row_ref) = rows.get(row) else {
            return;
        };
        let model = row_ref.model.clone();
        let grouped = matches!(row_ref.source, Source::Grouped);
        let member_options = row_ref.member_options.clone();
        drop(rows);
        let names: Vec<String> = self
            .settings
            .borrow()
            .model_groups
            .keys()
            .cloned()
            .collect();
        let mut groups = self.settings.borrow().model_groups.clone();
        if grouped {
            self.move_group_members(&model, index, &names, &member_options, &mut groups);
        } else {
            match names.get(index) {
                Some(chosen) => {
                    for (name, members) in groups.iter_mut() {
                        if name != chosen {
                            members.retain(|member| member != &model);
                        }
                    }
                    groups.entry(chosen.clone()).or_default().push(model);
                }
                None => {
                    groups
                        .entry(new_group_name(&model))
                        .or_default()
                        .push(model);
                }
            }
        }
        groups.retain(|_, members| !members.is_empty());
        self.save_groups(groups);
    }

    fn move_group_members(
        &self,
        x: &str,
        index: usize,
        names: &[String],
        member_options: &[String],
        groups: &mut BTreeMap<String, Vec<String>>,
    ) {
        let others: Vec<&String> = names.iter().filter(|name| *name != x).collect();
        match others.get(index) {
            Some(y) => {
                let y = (*y).clone();
                let members = groups.remove(x).unwrap_or_default();
                let entry = groups.entry(y.clone()).or_default();
                for member in members {
                    if !entry.contains(&member) {
                        entry.push(member);
                    }
                }
                if self.built_from.borrow().contains_key(x)
                    && !self.built_from.borrow().contains_key(&y)
                {
                    self.move_price_key(x, &y);
                }
            }
            None => {
                let Some(candidate) = member_options.get(index - others.len()) else {
                    return;
                };
                groups
                    .entry(x.to_string())
                    .or_default()
                    .push(candidate.clone());
            }
        }
    }

    pub(super) fn name_edited(&self, row: i32, text: String) {
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let Some(old) = self.group_name_at(row) else {
            return;
        };
        let new = text.trim().to_string();
        if new.is_empty() || new == old || new.contains('/') {
            return;
        }
        let mut groups = self.settings.borrow().model_groups.clone();
        let Some(members) = groups.remove(&old) else {
            return;
        };
        groups.insert(new.clone(), members);
        self.move_price_key(&old, &new);
        self.follow_open(&old, &new);
        self.save_groups(groups);
    }

    pub(super) fn move_price_key(&self, old: &str, new: &str) {
        let Some(price) = self.built_from.borrow().get(old).cloned() else {
            return;
        };
        let Some(path) = self.settings_file.as_deref() else {
            return;
        };
        let changes = BTreeMap::from([(old.to_string(), None), (new.to_string(), Some(price))]);
        let Ok(prices) = magic_island_store::save_prices(path, &changes) else {
            return;
        };
        let moved = prices[new].clone();
        self.settings.borrow_mut().prices = prices;
        let mut built = self.built_from.borrow_mut();
        built.remove(old);
        built.insert(new.to_string(), moved);
    }

    fn group_name_at(&self, row: usize) -> Option<String> {
        self.rows
            .borrow()
            .get(row)
            .filter(|row| matches!(row.source, Source::Grouped))
            .map(|row| row.model.clone())
    }

    pub(super) fn save_groups(&self, groups: BTreeMap<String, Vec<String>>) {
        let Some(path) = self.settings_file.as_deref() else {
            self.set_status("Not saved: no settings file location", false);
            return;
        };
        self.unlink_groups_from_members(&groups);
        match magic_island_store::save_model_groups(path, &groups) {
            Ok(saved) => {
                self.settings.borrow_mut().model_groups = saved.clone();
                let _ = self.data_events.send(DataEvent::Prices(PriceSettings {
                    prices: self.settings.borrow().prices.clone(),
                    groups: saved,
                }));
                self.rebuild();
            }
            Err(error) => self.set_status(&format!("Not saved: {error}"), false),
        }
    }

    fn unlink_groups_from_members(&self, groups: &BTreeMap<String, Vec<String>>) {
        let mut resolving = self.table.clone();
        resolving.set_price_settings(self.price_settings());
        let mut changes = BTreeMap::new();
        for (name, members) in groups {
            let Some(target) = self.linked_target(name) else {
                continue;
            };
            if !members.contains(&target) {
                continue;
            }
            let copy = resolving
                .base_price(&target)
                .map(|price| PriceOverride::Custom {
                    price,
                    based_on: Some(target),
                });
            changes.insert(name.clone(), copy);
        }
        self.save_price_changes(&changes);
    }

    pub(super) fn linked_target(&self, name: &str) -> Option<String> {
        match self.settings.borrow().prices.get(name) {
            Some(PriceOverride::Linked { model }) => Some(model.clone()),
            _ => None,
        }
    }

    fn save_price_changes(&self, changes: &BTreeMap<String, Option<PriceOverride>>) {
        if changes.is_empty() {
            return;
        }
        let Some(path) = self.settings_file.as_deref() else {
            return;
        };
        let Ok(prices) = magic_island_store::save_prices(path, changes) else {
            return;
        };
        let mut built = self.built_from.borrow_mut();
        for name in changes.keys() {
            match prices.get(name) {
                Some(price) => built.insert(name.clone(), price.clone()),
                None => built.remove(name),
            };
        }
        self.settings.borrow_mut().prices = prices;
    }

    pub(super) fn remove_group(&self, model: &str) {
        let mut groups = self.settings.borrow().model_groups.clone();
        groups.remove(model);
        if self.table.builtin_file(model).is_none() {
            self.drop_price_key(model);
        }
        self.save_groups(groups);
    }

    pub(super) fn drop_price_key(&self, model: &str) {
        let Some(path) = self.settings_file.as_deref() else {
            return;
        };
        let changes = BTreeMap::from([(model.to_string(), None)]);
        let Ok(prices) = magic_island_store::save_prices(path, &changes) else {
            return;
        };
        self.settings.borrow_mut().prices = prices;
        self.built_from.borrow_mut().remove(model);
    }
}
