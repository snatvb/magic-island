use std::collections::BTreeMap;

use magic_island_pricing::PriceSettings;

use super::*;

pub(super) enum SettingsFile {
    Read(Box<Settings>),
    Broken,
    Lost,
}

impl SettingsPanel {
    pub(super) fn price_settings(&self) -> PriceSettings {
        let settings = self.settings.borrow();
        PriceSettings {
            prices: settings.prices.clone(),
            groups: settings.model_groups.clone(),
        }
    }

    pub(super) fn refresh_prices_from_file(&self) {
        let file = self.read_settings_file();
        let loaded = match &file {
            SettingsFile::Read(loaded) => loaded,
            SettingsFile::Broken => {
                return self.set_status(
                    "settings.toml has an error, prices are not saved until it is fixed",
                    false,
                );
            }
            SettingsFile::Lost => return,
        };
        let theirs = PriceSettings {
            prices: loaded.prices.clone(),
            groups: loaded.model_groups.clone(),
        };
        if theirs != self.price_settings() {
            {
                let mut settings = self.settings.borrow_mut();
                settings.prices = theirs.prices.clone();
                settings.model_groups = theirs.groups.clone();
            }
            let _ = self.data_events.send(DataEvent::Prices(theirs));
        }
    }

    pub(super) fn read_settings_file(&self) -> SettingsFile {
        let Some(path) = self.settings_file.as_deref().filter(|path| path.exists()) else {
            return SettingsFile::Lost;
        };
        let loaded = magic_island_store::load_settings(Some(path));
        if loaded.warning.is_some() {
            return SettingsFile::Broken;
        }
        let forgot_the_machines =
            loaded.settings.sync.is_empty() && !self.settings.borrow().sync.is_empty();
        if forgot_the_machines {
            SettingsFile::Lost
        } else {
            SettingsFile::Read(Box::new(loaded.settings))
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
        let for_name_edited = Rc::clone(self);
        state(window).on_name_edited(move |old, text| {
            for_name_edited.name_edited(old.to_string(), text.to_string());
        });
        let for_group_joined = Rc::clone(self);
        state(window).on_group_joined(move |row, option| {
            for_group_joined.group_joined(row, option);
        });
        let for_group_created = Rc::clone(self);
        state(window).on_group_created(move |row, text| {
            for_group_created.group_created(row, text.to_string());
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
            self.forget_group(&name, &mut groups);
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
        self.move_into_group(&model, &name);
    }

    pub(super) fn name_edited(&self, old: String, text: String) {
        let new = text.trim().to_string();
        if new.is_empty() || new == old || new.contains('/') {
            return;
        }
        let mut groups = self.settings.borrow().model_groups.clone();
        if !groups.contains_key(&old) {
            return;
        }
        if self.name_is_taken(&new, &groups) {
            self.set_status(&format!("{new} is already taken"), false);
            return;
        }
        let Some(members) = groups.remove(&old) else {
            return;
        };
        groups.insert(new.clone(), members);
        self.move_price_key(&old, &new);
        self.follow_open(&old, &new);
        self.save_groups(groups);
    }

    fn name_is_taken(&self, new: &str, groups: &BTreeMap<String, Vec<String>>) -> bool {
        groups.contains_key(new)
            || self.built_from.borrow().contains_key(new)
            || groups
                .values()
                .any(|members| members.iter().any(|member| member == new))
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
        self.forget_group(model, &mut groups);
        self.save_groups(groups);
    }

    pub(super) fn forget_group(&self, name: &str, groups: &mut BTreeMap<String, Vec<String>>) {
        groups.remove(name);
        if self.table.builtin_file(name).is_none() {
            self.drop_price_key(name);
        }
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
