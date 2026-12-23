use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak as RcWeak};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use magic_island_island::IslandSnapshot;
use magic_island_island::LimitSwitchRow;
pub use magic_island_pricing::PriceTable;
use magic_island_pricing::{PriceOverride, PriceSettings};
use magic_island_settings::Settings;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::{AppWindow, ChoiceView, LimitSwitchRowView, PriceRowView, PriceSource, SettingsState};
#[cfg(test)]
use magic_island_pricing::Tier;
use magic_island_protocol::DataEvent;
use magic_island_protocol::SpeedWindowSwitches;
use magic_island_ui_kit::island_control::IslandControl;
#[cfg(test)]
use price_format::{PRICED_BY_AGENT, own_price_text, price_texts};
pub use price_rows::*;

mod agents;
mod choices;
mod cursor_key;
mod groups;
mod limit_alerts;
mod machine_text;
mod machines;
mod panel_limits;
mod panel_params;
mod position;
mod price_collect;
mod price_format;
mod price_groups;
mod price_link;
mod price_rows;
mod rings;

pub use machines::MachinesControl;
pub use panel_params::SettingsPanelParams;
pub use price_collect::*;
use price_link::break_link_into_copy;

fn state(window: &AppWindow) -> SettingsState<'_> {
    window.global::<SettingsState>()
}

pub const FIELDS: usize = 5;
pub const SAVE_AFTER: Duration = Duration::from_millis(500);

struct RowSources {
    resolving: PriceTable,
    reported: BTreeSet<String>,
    models_seen: BTreeSet<String>,
}

pub struct SettingsPanel {
    island: Rc<dyn IslandControl>,
    settings: Rc<RefCell<Settings>>,
    settings_file: Option<PathBuf>,
    data_events: Sender<DataEvent>,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
    window: RefCell<Option<Weak<AppWindow>>>,
    table: PriceTable,
    rows: RefCell<Vec<PriceRow>>,
    errors: RefCell<Vec<String>>,
    open: RefCell<Option<String>>,
    built_from: RefCell<BTreeMap<String, PriceOverride>>,
    removed: RefCell<BTreeSet<String>>,
    status: RefCell<(String, bool)>,
    views: Rc<VecModel<PriceRowView>>,
    choice_views: Rc<VecModel<ChoiceView>>,
    limit_rows: RefCell<Vec<LimitSwitchRow>>,
    limit_views: Rc<VecModel<LimitSwitchRowView>>,
    alerts: limit_alerts::AlertCard,
    agents: agents::AgentCard,
    machines: machines::MachinesCard,
    pending: Timer,
    speed: SpeedWindowSwitches,
    me: RefCell<RcWeak<SettingsPanel>>,
}

impl SettingsPanel {
    pub fn new(params: SettingsPanelParams) -> Rc<SettingsPanel> {
        let panel = Rc::new(SettingsPanel {
            island: params.island,
            settings: params.settings,
            settings_file: params.settings_file,
            data_events: params.data_events,
            latest: params.latest,
            window: RefCell::new(None),
            table: params.table,
            rows: RefCell::new(Vec::new()),
            errors: RefCell::new(Vec::new()),
            open: RefCell::new(None),
            built_from: RefCell::new(BTreeMap::new()),
            removed: RefCell::new(BTreeSet::new()),
            status: RefCell::new((String::new(), true)),
            views: Rc::new(VecModel::default()),
            choice_views: Rc::new(VecModel::default()),
            limit_rows: RefCell::new(Vec::new()),
            limit_views: Rc::new(VecModel::default()),
            alerts: limit_alerts::AlertCard::default(),
            agents: agents::AgentCard::default(),
            machines: machines::MachinesCard::new(params.machines),
            pending: Timer::default(),
            speed: params.speed,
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
        state(window).set_source_labels(segment_labels());
        let for_edit = Rc::clone(self);
        state(window).on_field_edited(move |row, field, text| {
            for_edit.edit(row, field, text.to_string());
        });
        let for_row = Rc::clone(self);
        state(window).on_row_clicked(move |row| {
            for_row.row_clicked(row);
        });
        let for_source = Rc::clone(self);
        state(window).on_source_chosen(move |row, segment| {
            if let Some(source) = source_at(segment) {
                for_source.choose_source(row, source);
            }
        });
        let for_target = Rc::clone(self);
        state(window).on_target_chosen(move |row, index| {
            for_target.target_chosen(row, index);
        });
        let for_customize = Rc::clone(self);
        state(window).on_customize_clicked(move |row| {
            for_customize.customize(row);
        });
        let for_tier_edit = Rc::clone(self);
        state(window).on_tier_field_edited(move |row, field, text| {
            for_tier_edit.tier_edit(row, field, text.to_string());
        });
        let for_tier_toggle = Rc::clone(self);
        state(window).on_tier_toggled(move |row, on| {
            for_tier_toggle.tier_toggle(row, on);
        });
        let for_relink = Rc::clone(self);
        state(window).on_relink_clicked(move |row| {
            for_relink.relink(row);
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
        self.bind_group_callbacks(window);
        self.bind_choices(window);
        self.bind_panel_limits(window);
        self.bind_limit_alerts(window);
        self.bind_agents(window);
        self.bind_cursor_key(window);
        self.bind_machines(window);
    }

    fn shown(&self) -> Option<AppWindow> {
        self.window.borrow().as_ref().and_then(Weak::upgrade)
    }

    fn row_sources(&self) -> RowSources {
        let mut resolving = self.table.clone();
        resolving.set_price_settings(self.price_settings());
        RowSources {
            resolving,
            reported: self.latest_models(|snapshot| &snapshot.reported_models),
            models_seen: self.latest_models(|snapshot| &snapshot.models_seen),
        }
    }

    fn row_context<'a>(&'a self, sources: &'a RowSources) -> RowContext<'a> {
        RowContext {
            table: &self.table,
            resolving: &sources.resolving,
            reported: &sources.reported,
            models_seen: &sources.models_seen,
            snapshot_arrived: self.snapshot_arrived(),
        }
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
        let settings = self.price_settings();
        let rows = price_rows_with_snapshot(
            &self.latest_models(|snapshot| &snapshot.models_seen),
            &settings,
            &self.table,
            &self.latest_models(|snapshot| &snapshot.reported_models),
            self.snapshot_arrived(),
        );
        *self.errors.borrow_mut() = vec![String::new(); rows.len()];
        let still_present = self
            .open
            .borrow()
            .as_deref()
            .is_some_and(|model| rows.iter().any(|row| row.model == model));
        if !still_present {
            *self.open.borrow_mut() = None;
        }
        *self.rows.borrow_mut() = rows;
        *self.built_from.borrow_mut() = settings.prices;
        self.removed.borrow_mut().clear();
        let views: Vec<PriceRowView> = self
            .rows
            .borrow()
            .iter()
            .map(|row| self.view_of(row, ""))
            .collect();
        self.views.set_vec(views);
    }

    fn view_of(&self, row: &PriceRow, error: &str) -> PriceRowView {
        let open = self.open.borrow().as_deref() == Some(row.model.as_str());
        let sources = self.row_sources();
        row_view(row, error, open, &self.table, &sources.resolving)
    }

    fn refresh_open(&self) {
        let open = self.open.borrow().clone();
        for index in 0..self.views.row_count() {
            if let Some(mut view) = self.views.row_data(index) {
                view.open = open.as_deref() == Some(view.model.as_str());
                self.views.set_row_data(index, view);
            }
        }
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
                let current = self.settings.borrow();
                let changed = loaded.settings.prices != current.prices
                    || loaded.settings.model_groups != current.model_groups;
                drop(current);
                if changed {
                    let settings = PriceSettings {
                        prices: loaded.settings.prices.clone(),
                        groups: loaded.settings.model_groups.clone(),
                    };
                    self.settings.borrow_mut().prices = settings.prices.clone();
                    self.settings.borrow_mut().model_groups = settings.groups.clone();
                    let _ = self.data_events.send(DataEvent::Prices(settings));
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
            self.views.set_row_data(index, self.view_of(row, error));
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
            break_link_into_copy(target);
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
            break_link_into_copy(target);
        }
        self.arm_autosave();
    }

    fn tier_toggle(&self, row: i32, on: bool) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        if let Some(target) = self.rows.borrow_mut().get_mut(index) {
            target.long_context = on;
            target.added = false;
            break_link_into_copy(target);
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
        let existing = self.rows.borrow().clone();
        let row = match new_model_row(text, &existing, &self.table) {
            Ok(row) => row,
            Err(message) => {
                self.set_status(&message, false);
                return;
            }
        };
        self.rows.borrow_mut().push(row.clone());
        self.errors.borrow_mut().push(String::new());
        self.removed.borrow_mut().remove(&row.model);
        self.refresh_options();
        let index = self.rows.borrow().len() - 1;
        *self.open.borrow_mut() = Some(row.model.clone());
        let view_row = self.rows.borrow()[index].clone();
        let _ = self.views.push_row(self.view_of(&view_row, ""));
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
        let Some((model, grouped)) = self
            .rows
            .borrow()
            .get(index)
            .filter(|row| row.removable)
            .map(|row| (row.model.clone(), matches!(row.source, Source::Grouped)))
        else {
            return;
        };
        if grouped {
            self.remove_group(&model);
            return;
        }
        self.rows.borrow_mut().remove(index);
        self.errors.borrow_mut().remove(index);
        let _ = self.views.remove_row(index);
        if self.open.borrow().as_deref() == Some(model.as_str()) {
            *self.open.borrow_mut() = None;
        }
        self.removed.borrow_mut().insert(model.clone());
        self.refresh_options();
        self.set_status(&format!("Removed {model}"), true);
        self.arm_autosave();
    }

    fn autosave(&self) {
        let rows = self.rows.borrow().clone();
        let built_from = self.built_from.borrow().clone();
        let mut resolving = self.table.clone();
        resolving.set_price_settings(PriceSettings {
            prices: built_from.clone(),
            groups: self.settings.borrow().model_groups.clone(),
        });
        let mut collected = collect_changes(&rows, &built_from, &resolving);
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
                {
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
                }
                let _ = self.data_events.send(DataEvent::Prices(PriceSettings {
                    prices,
                    groups: self.settings.borrow().model_groups.clone(),
                }));
                self.relabel();
                self.set_status("✓ Saved", true);
            }
            Err(error) => self.set_status(&format!("Not saved: {error}"), false),
        }
    }
}

#[cfg(test)]
mod tests;
