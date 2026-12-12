use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak as RcWeak};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use magic_island_island::IslandSnapshot;
use magic_island_island::LimitSwitchRow;
use magic_island_pricing::{ModelPrice, PriceLookup, PriceTable};
use magic_island_settings::Settings;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::bridge;
use crate::placement::Placed;
use crate::{AppWindow, ChoiceView, IslandWindow, LimitSwitchRowView, PriceRowView, SettingsState};
#[cfg(test)]
use magic_island_pricing::Tier;
use magic_island_protocol::Clock;
use magic_island_protocol::DataEvent;
#[cfg(test)]
use price_format::price_texts;
use price_format::{PRICED_BY_AGENT, builtin_text, own_price_text};
pub use price_rows::*;

mod choices;
mod limit_alerts;
mod panel_limits;
mod position;
mod price_format;
mod price_rows;
mod rings;

fn state(window: &AppWindow) -> SettingsState<'_> {
    window.global::<SettingsState>()
}

pub const FIELDS: usize = 5;
pub const SAVE_AFTER: Duration = Duration::from_millis(500);

pub struct ShareRingsHandle {
    pub switches: bridge::DisplaySwitches,
    pub clock: Clock,
    pub odometers: Rc<bridge::IslandOdometers>,
}

pub struct SettingsPanel {
    island: Weak<IslandWindow>,
    placed: Rc<Cell<Option<Placed>>>,
    settings: Rc<RefCell<Settings>>,
    settings_file: Option<PathBuf>,
    data_events: Sender<DataEvent>,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
    window: RefCell<Option<Weak<AppWindow>>>,
    rows: RefCell<Vec<PriceRow>>,
    errors: RefCell<Vec<String>>,
    built_from: RefCell<BTreeMap<String, ModelPrice>>,
    removed: RefCell<BTreeSet<String>>,
    status: RefCell<(String, bool)>,
    views: Rc<VecModel<PriceRowView>>,
    choice_views: Rc<VecModel<ChoiceView>>,
    limit_rows: RefCell<Vec<LimitSwitchRow>>,
    limit_views: Rc<VecModel<LimitSwitchRowView>>,
    alerts: limit_alerts::AlertCard,
    pending: Timer,
    rings: ShareRingsHandle,
    me: RefCell<RcWeak<SettingsPanel>>,
}

impl SettingsPanel {
    pub fn new(
        island: Weak<IslandWindow>,
        placed: Rc<Cell<Option<Placed>>>,
        settings: Rc<RefCell<Settings>>,
        settings_file: Option<PathBuf>,
        data_events: Sender<DataEvent>,
        latest: Arc<Mutex<Option<IslandSnapshot>>>,
        rings: ShareRingsHandle,
    ) -> Rc<SettingsPanel> {
        let panel = Rc::new(SettingsPanel {
            island,
            placed,
            settings,
            settings_file,
            data_events,
            latest,
            window: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            errors: RefCell::new(Vec::new()),
            built_from: RefCell::new(BTreeMap::new()),
            removed: RefCell::new(BTreeSet::new()),
            status: RefCell::new((String::new(), true)),
            views: Rc::new(VecModel::default()),
            choice_views: Rc::new(VecModel::default()),
            limit_rows: RefCell::new(Vec::new()),
            limit_views: Rc::new(VecModel::default()),
            alerts: limit_alerts::AlertCard::default(),
            pending: Timer::default(),
            rings,
            me: RefCell::new(RcWeak::new()),
        });
        *panel.me.borrow_mut() = Rc::downgrade(&panel);
        panel
    }

    pub fn open(&self) {
        self.flush_pending();
        self.set_status("", true);
        self.rebuild();
        self.refresh_menu_bar_switch();
    }

    pub fn attach(self: &Rc<SettingsPanel>, window: &AppWindow) {
        *self.window.borrow_mut() = Some(window.as_weak());
        state(window).set_rows(ModelRc::from(self.views.clone()));
        let for_edit = Rc::clone(self);
        state(window).on_field_edited(move |row, field, text| {
            for_edit.edit(row, field, text.to_string());
        });
        let for_toggle = Rc::clone(self);
        state(window).on_custom_toggled(move |row, on| {
            for_toggle.toggle(row, on);
        });
        let for_tier_edit = Rc::clone(self);
        state(window).on_tier_field_edited(move |row, field, text| {
            for_tier_edit.tier_edit(row, field, text.to_string());
        });
        let for_tier_toggle = Rc::clone(self);
        state(window).on_tier_toggled(move |row, on| {
            for_tier_toggle.tier_toggle(row, on);
        });
        self.bind_position(window);
        let for_add = Rc::clone(self);
        state(window).on_add_model(move |text| {
            for_add.add_model(&text);
        });
        let for_remove = Rc::clone(self);
        state(window).on_model_removed(move |row| {
            for_remove.remove_model(row);
        });
        self.bind_choices(window);
        self.bind_panel_limits(window);
        self.bind_limit_alerts(window);
    }

    fn shown(&self) -> Option<AppWindow> {
        self.window.borrow().as_ref().and_then(Weak::upgrade)
    }

    fn set_status(&self, text: &str, ok: bool) {
        *self.status.borrow_mut() = (text.to_string(), ok);
        if let Some(window) = self.shown() {
            state(&window).set_status(SharedString::from(text));
            state(&window).set_status_ok(ok);
        }
    }

    fn latest_models(&self, models: fn(&IslandSnapshot) -> &BTreeSet<String>) -> BTreeSet<String> {
        self.latest
            .lock()
            .ok()
            .and_then(|snapshot| snapshot.as_ref().map(models).cloned())
            .unwrap_or_default()
    }

    fn snapshot_arrived(&self) -> bool {
        self.latest
            .lock()
            .map(|snapshot| snapshot.is_some())
            .unwrap_or(false)
    }

    fn rebuild(&self) {
        self.refresh_prices_from_file();
        let prices = self.settings.borrow().prices.clone();
        let rows = price_rows_with_snapshot(
            &self.latest_models(|snapshot| &snapshot.models_seen),
            &prices,
            &PriceTable::embedded(),
            &self.latest_models(|snapshot| &snapshot.unpriced_models),
            &self.latest_models(|snapshot| &snapshot.reported_models),
            self.snapshot_arrived(),
        );
        let views: Vec<PriceRowView> = rows.iter().map(|row| row_view(row, "")).collect();
        *self.errors.borrow_mut() = vec![String::new(); rows.len()];
        *self.rows.borrow_mut() = rows;
        *self.built_from.borrow_mut() = prices;
        self.removed.borrow_mut().clear();
        self.views.set_vec(views);
    }

    fn refresh_prices_from_file(&self) {
        let Some(path) = self.settings_file.as_deref() else {
            return;
        };
        let loaded = magic_island_store::load_settings(Some(path));
        match loaded.warning {
            Some(_) => self.set_status(
                "settings.toml has an error, prices are not saved until it is fixed",
                false,
            ),
            None => {
                if loaded.settings.prices != self.settings.borrow().prices {
                    self.settings.borrow_mut().prices = loaded.settings.prices.clone();
                    let _ = self
                        .data_events
                        .send(DataEvent::Prices(loaded.settings.prices));
                }
            }
        }
    }

    fn refresh_row(&self, index: usize) {
        let rows = self.rows.borrow();
        let errors = self.errors.borrow();
        if let (Some(row), Some(error)) = (rows.get(index), errors.get(index))
            && index < self.views.row_count()
        {
            self.views.set_row_data(index, row_view(row, error));
        }
    }

    fn arm_autosave(&self) {
        let me = self.me.borrow().clone();
        self.pending
            .start(TimerMode::SingleShot, SAVE_AFTER, move || {
                if let Some(panel) = me.upgrade() {
                    panel.autosave();
                }
            });
    }

    fn edit(&self, row: i32, field: i32, text: String) {
        let (Ok(row), Ok(field)) = (usize::try_from(row), usize::try_from(field)) else {
            return;
        };
        if let Some(target) = self.rows.borrow_mut().get_mut(row) {
            if let Some(value) = target.fields.get_mut(field) {
                *value = text;
            }
            target.added = false;
        }
        self.arm_autosave();
    }

    fn tier_edit(&self, row: i32, field: i32, text: String) {
        let (Ok(row), Ok(field)) = (usize::try_from(row), usize::try_from(field)) else {
            return;
        };
        if let Some(target) = self.rows.borrow_mut().get_mut(row) {
            match field {
                0 => target.tier_threshold = text,
                _ => {
                    if let Some(value) = target.tier_fields.get_mut(field - 1) {
                        *value = text;
                    }
                }
            }
            target.added = false;
        }
        self.arm_autosave();
    }

    fn toggle(&self, row: i32, on: bool) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        if let Some(target) = self.rows.borrow_mut().get_mut(index) {
            target.custom = on;
            target.added = false;
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    fn tier_toggle(&self, row: i32, on: bool) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        if let Some(target) = self.rows.borrow_mut().get_mut(index) {
            target.long_context = on;
            target.added = false;
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    pub fn flush_pending(&self) {
        if self.pending.running() {
            self.pending.stop();
            self.autosave();
        }
    }

    fn add_model(&self, text: &str) {
        self.set_status("", true);
        if self.removed.borrow().contains(text.trim()) {
            self.flush_pending();
        }
        let table = PriceTable::embedded();
        let existing = self.rows.borrow().clone();
        let row = match new_model_row(text, &existing, &table) {
            Ok(row) => row,
            Err(message) => {
                self.set_status(&message, false);
                return;
            }
        };
        self.rows.borrow_mut().push(row.clone());
        self.errors.borrow_mut().push(String::new());
        self.removed.borrow_mut().remove(&row.model);
        let _ = self.views.push_row(row_view(&row, ""));
        self.autosave();
        if !self.built_from.borrow().contains_key(&row.model) && self.status.borrow().1 {
            self.set_status(&format!("Type the price for {}", row.model), true);
        }
        if let Some(window) = self.shown() {
            state(&window).set_new_model(SharedString::default());
        }
    }

    fn remove_model(&self, row: i32) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        let Some(model) = self
            .rows
            .borrow()
            .get(index)
            .filter(|row| row.removable)
            .map(|row| row.model.clone())
        else {
            return;
        };
        self.rows.borrow_mut().remove(index);
        self.errors.borrow_mut().remove(index);
        let _ = self.views.remove_row(index);
        self.removed.borrow_mut().insert(model.clone());
        self.set_status(&format!("Removed {model}"), true);
        self.arm_autosave();
    }

    fn autosave(&self) {
        let rows = self.rows.borrow().clone();
        let built_from = self.built_from.borrow().clone();
        let mut collected = collect_changes(&rows, &built_from);
        for model in self.removed.borrow().iter() {
            if built_from.contains_key(model) && rows.iter().all(|row| row.model != *model) {
                collected.changes.insert(model.clone(), None);
            }
        }
        let changed_errors: Vec<usize> = {
            let mut errors = self.errors.borrow_mut();
            let changed = (0..collected.errors.len())
                .filter(|index| errors.get(*index) != collected.errors.get(*index))
                .collect();
            *errors = collected.errors.clone();
            changed
        };
        for index in changed_errors {
            self.refresh_row(index);
        }
        if collected.changes.is_empty() {
            return;
        }
        let Some(path) = self.settings_file.as_deref() else {
            self.set_status("Not saved: no settings file location", false);
            return;
        };
        match magic_island_store::save_prices(path, &collected.changes) {
            Ok(prices) => {
                self.removed.borrow_mut().clear();
                self.settings.borrow_mut().prices = prices.clone();
                let mut built = self.built_from.borrow_mut();
                for (model, change) in &collected.changes {
                    match change {
                        Some(price) => {
                            built.insert(model.clone(), price.clone());
                        }
                        None => {
                            built.remove(model);
                        }
                    }
                }
                let _ = self.data_events.send(DataEvent::Prices(prices));
                self.relabel(&collected.changes);
                self.set_status("✓ Saved", true);
            }
            Err(error) => self.set_status(&format!("Not saved: {error}"), false),
        }
    }

    fn relabel(&self, changes: &BTreeMap<String, Option<ModelPrice>>) {
        let table = PriceTable::embedded();
        let seen = self.latest_models(|snapshot| &snapshot.models_seen);
        let unpriced = self.latest_models(|snapshot| &snapshot.unpriced_models);
        let reported = self.latest_models(|snapshot| &snapshot.reported_models);
        let mut refreshed = Vec::new();
        {
            let mut rows = self.rows.borrow_mut();
            for (index, row) in rows.iter_mut().enumerate() {
                let Some(change) = changes.get(&row.model) else {
                    continue;
                };
                let lookup = table.builtin_lookup(&row.model);
                row.builtin = match change {
                    Some(price) => own_price_text(price),
                    None => {
                        if matches!(lookup, PriceLookup::Unknown) && reported.contains(&row.model) {
                            PRICED_BY_AGENT.to_string()
                        } else {
                            builtin_text(&table, &row.model, &lookup)
                        }
                    }
                };
                let unknown = change.is_none()
                    && matches!(lookup, PriceLookup::Unknown)
                    && !reported.contains(&row.model);
                row.unpriced =
                    unknown && (unpriced.contains(&row.model) || seen.contains(&row.model));
                refreshed.push(index);
            }
        }
        for index in refreshed {
            self.refresh_row(index);
        }
    }
}

#[cfg(test)]
mod tests;
