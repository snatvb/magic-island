use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak as RcWeak};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use magic_island_core::island::IslandSnapshot;
use magic_island_core::pricing::{
    DEFAULT_TIER_THRESHOLD, ModelPrice, PriceInputError, PriceLookup, PriceSource, PriceTable,
    Tier, format_price, parse_price_input, parse_threshold,
};
use magic_island_core::settings::{
    Choice, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING, LimitRingMode,
    OUTER_RING, OuterRing, Position, ROW_SPEED_WINDOW, SHARE_PERIOD, SHARE_RINGS, Settings,
    SharePeriod, ShareRings, SpeedWindow, Stored, TIME_MARK, TimeMark, labels,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::NORMAL_WINDOW;
use crate::bridge;
use crate::config;
use crate::data::{Clock, DataEvent};
use crate::placement::{Placed, paint_title_bar_once_created, replace_from_settings};
use crate::{IslandWindow, PriceRowView, SettingsWindow, Theme};

pub const FIELDS: usize = 5;
pub const SAVE_AFTER: Duration = Duration::from_millis(500);

const FIELD_NAMES: [&str; FIELDS] = [
    "Input",
    "Output",
    "Cache read",
    "Cache write 5m",
    "Cache write 1h",
];

const SYNTHETIC: &str = "<synthetic>";

const PRICED_BY_AGENT: &str = "Priced by the agent that ran it";

#[derive(Clone, Debug, PartialEq)]
pub struct PriceRow {
    pub model: String,
    pub builtin: String,
    pub unpriced: bool,
    pub custom: bool,
    pub added: bool,
    pub removable: bool,
    pub fields: [String; FIELDS],
    pub long_context: bool,
    pub tier_threshold: String,
    pub tier_fields: [String; FIELDS],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collected {
    pub changes: BTreeMap<String, Option<ModelPrice>>,
    pub errors: Vec<String>,
}

fn price_values(price: &ModelPrice) -> [f64; FIELDS] {
    [
        price.input,
        price.output,
        price.cache_read,
        price.cache_write_5m,
        price.cache_write_1h,
    ]
}

fn price_texts(price: &ModelPrice) -> [String; FIELDS] {
    price_values(price).map(format_price)
}

fn tier_texts(tier: &Tier) -> (String, [String; FIELDS]) {
    (
        tier.above_prompt_tokens.to_string(),
        price_texts(&tier.price),
    )
}

fn untiered_texts() -> (String, [String; FIELDS]) {
    (
        DEFAULT_TIER_THRESHOLD.to_string(),
        ["0"; FIELDS].map(str::to_string),
    )
}

fn rates_text(price: &ModelPrice) -> String {
    format!(
        "${} input · ${} output",
        format_price(price.input),
        format_price(price.output)
    )
}

fn tier_note(tier: Option<&Tier>) -> String {
    tier.map_or_else(String::new, |tier| {
        format!(
            " · long context above {}",
            crate::usage_window::token_count(tier.above_prompt_tokens)
        )
    })
}

fn own_price_text(price: &ModelPrice) -> String {
    format!(
        "My price: {}{}",
        rates_text(price),
        tier_note(price.long_context.as_deref())
    )
}

fn builtin_text(table: &PriceTable, model: &str, lookup: &PriceLookup) -> String {
    match lookup {
        PriceLookup::Free => "Free".to_string(),
        PriceLookup::Unknown => "Not in the built-in table, counted as $0".to_string(),
        PriceLookup::Priced { price, source } => {
            let rates = rates_text(price) + &tier_note(table.builtin_tier(model).as_ref());
            match source {
                PriceSource::Family => {
                    let family = table.family_of(model).unwrap_or_default();
                    format!("Built-in, priced as {family}: {rates}")
                }
                _ => format!("Built-in: {rates}"),
            }
        }
    }
}

#[cfg(test)]
pub fn price_rows(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, ModelPrice>,
    table: &PriceTable,
    unpriced: &BTreeSet<String>,
    reported: &BTreeSet<String>,
) -> Vec<PriceRow> {
    price_rows_with_snapshot(models_seen, overrides, table, unpriced, reported, true)
}

pub fn price_rows_with_snapshot(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, ModelPrice>,
    table: &PriceTable,
    unpriced: &BTreeSet<String>,
    reported: &BTreeSet<String>,
    snapshot_arrived: bool,
) -> Vec<PriceRow> {
    let models: BTreeSet<&String> = models_seen
        .iter()
        .chain(overrides.keys())
        .filter(|model| *model != SYNTHETIC)
        .collect();
    let mut rows: Vec<PriceRow> = models
        .into_iter()
        .map(|model| {
            let lookup = table.builtin_lookup(model);
            let priced_by_agent =
                matches!(lookup, PriceLookup::Unknown) && reported.contains(model);
            let builtin_fields = match &lookup {
                PriceLookup::Priced { price, .. } => price_texts(price),
                _ => ["0"; FIELDS].map(str::to_string),
            };
            let own = overrides.get(model);
            let builtin_tier = table.builtin_tier(model);
            let long_context = own
                .map(|price| price.long_context.is_some())
                .unwrap_or_else(|| builtin_tier.is_some());
            let (tier_threshold, tier_fields) = own
                .and_then(|price| price.long_context.as_deref())
                .or(builtin_tier.as_ref())
                .map(tier_texts)
                .unwrap_or_else(untiered_texts);
            PriceRow {
                model: model.clone(),
                builtin: match own {
                    Some(price) => own_price_text(price),
                    None if priced_by_agent => PRICED_BY_AGENT.to_string(),
                    None => builtin_text(table, model, &lookup),
                },
                unpriced: own.is_none()
                    && matches!(lookup, PriceLookup::Unknown)
                    && !priced_by_agent
                    && unpriced.contains(model),
                custom: own.is_some(),
                added: false,
                removable: snapshot_arrived && !models_seen.contains(model),
                fields: own.map(price_texts).unwrap_or(builtin_fields),
                long_context,
                tier_threshold,
                tier_fields,
            }
        })
        .collect();
    rows.sort_by_key(|row| !row.unpriced);
    rows
}

fn new_model_row(
    text: &str,
    existing: &[PriceRow],
    table: &PriceTable,
) -> Result<PriceRow, String> {
    let model = text.trim();
    if model.is_empty() {
        return Err("Type a model id, e.g. gateway/qwen3.8-flash-next".to_string());
    }
    if existing.iter().any(|row| row.model == model) {
        return Err(format!("{model} is already in the list"));
    }
    let lookup = table.builtin_lookup(model);
    let fields = match &lookup {
        PriceLookup::Priced { price, .. } => price_texts(price),
        _ => ["0"; FIELDS].map(str::to_string),
    };
    let (tier_threshold, tier_fields) = table
        .builtin_tier(model)
        .map(|tier| tier_texts(&tier))
        .unwrap_or_else(untiered_texts);
    Ok(PriceRow {
        model: model.to_string(),
        builtin: builtin_text(table, model, &lookup),
        unpriced: matches!(lookup, PriceLookup::Unknown),
        custom: true,
        added: true,
        removable: true,
        fields,
        long_context: false,
        tier_threshold,
        tier_fields,
    })
}

fn field_message(field: usize, error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative => format!("{}: negative", FIELD_NAMES[field]),
        PriceInputError::NotANumber => format!("{}: not a number", FIELD_NAMES[field]),
        PriceInputError::TooLarge => {
            format!("{}: more than $10000 per 1M tokens", FIELD_NAMES[field])
        }
    }
}

fn merged_price(
    fields: &[String; FIELDS],
    base: Option<&ModelPrice>,
) -> Result<ModelPrice, String> {
    let base_texts = base.map(price_texts);
    let base_values = base.map(price_values);
    let mut values = [0.0; FIELDS];
    for (field, text) in fields.iter().enumerate() {
        values[field] = match (&base_texts, &base_values) {
            (Some(texts), Some(kept)) if *text == texts[field] => kept[field],
            _ => parse_price_input(text).map_err(|error| field_message(field, error))?,
        };
    }
    Ok(ModelPrice {
        input: values[0],
        output: values[1],
        cache_read: values[2],
        cache_write_5m: values[3],
        cache_write_1h: values[4],
        long_context: None,
    })
}

fn threshold_message(error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative | PriceInputError::NotANumber => {
            "Long context threshold: not a whole number".to_string()
        }
        PriceInputError::TooLarge => "Long context threshold: too large".to_string(),
    }
}

fn merged_tier(row: &PriceRow, base: Option<&Tier>) -> Result<Option<Box<Tier>>, String> {
    if !row.long_context {
        return Ok(None);
    }
    let above_prompt_tokens = match base {
        Some(tier) if row.tier_threshold == tier.above_prompt_tokens.to_string() => {
            tier.above_prompt_tokens
        }
        _ => parse_threshold(&row.tier_threshold).map_err(threshold_message)?,
    };
    let price = merged_price(&row.tier_fields, base.map(|tier| &tier.price))?;
    Ok(Some(Box::new(Tier {
        above_prompt_tokens,
        price,
    })))
}

fn row_price(row: &PriceRow, base: Option<&ModelPrice>) -> Result<ModelPrice, String> {
    let mut price = merged_price(&row.fields, base)?;
    price.long_context = merged_tier(row, base.and_then(|price| price.long_context.as_deref()))?;
    Ok(price)
}

pub fn collect_changes(rows: &[PriceRow], base: &BTreeMap<String, ModelPrice>) -> Collected {
    let mut changes = BTreeMap::new();
    let mut errors = Vec::new();
    for row in rows {
        let error = match (row.custom, base.get(&row.model)) {
            (false, Some(_)) => {
                changes.insert(row.model.clone(), None);
                String::new()
            }
            (false, None) => String::new(),
            (true, None) => match row_price(row, None) {
                Ok(price) => {
                    if !row.added
                        || price_values(&price).iter().any(|value| *value != 0.0)
                        || row.long_context
                    {
                        changes.insert(row.model.clone(), Some(price));
                    }
                    String::new()
                }
                Err(message) => format!("{message}; the last valid price stays in use"),
            },
            (true, Some(price)) => match row_price(row, Some(price)) {
                Ok(parsed) => {
                    if row.added
                        && price_values(&parsed).iter().all(|value| *value == 0.0)
                        && !row.long_context
                    {
                        changes.insert(row.model.clone(), None);
                    } else if parsed != *price {
                        changes.insert(row.model.clone(), Some(parsed));
                    }
                    String::new()
                }
                Err(message) => format!("{message}; the last valid price stays in use"),
            },
        };
        errors.push(error);
    }
    Collected { changes, errors }
}

fn speed_dimming(settings: &Settings) -> (bool, bool, bool) {
    let off = !settings.show_speed;
    (off, off, off)
}

fn texts(values: &[String]) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from(
        values
            .iter()
            .map(|text| SharedString::from(text.as_str()))
            .collect::<Vec<SharedString>>(),
    )))
}

fn row_view(row: &PriceRow, error: &str) -> PriceRowView {
    PriceRowView {
        model: row.model.as_str().into(),
        builtin: row.builtin.as_str().into(),
        unpriced: row.unpriced,
        custom: row.custom,
        fields: texts(&row.fields),
        error: error.into(),
        removable: row.removable,
        tier_visible: row.custom,
        long_context: row.long_context,
        tier_threshold: row.tier_threshold.as_str().into(),
        tier_fields: texts(&row.tier_fields),
    }
}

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
    window: RefCell<Option<Weak<SettingsWindow>>>,
    rows: RefCell<Vec<PriceRow>>,
    errors: RefCell<Vec<String>>,
    built_from: RefCell<BTreeMap<String, ModelPrice>>,
    removed: RefCell<BTreeSet<String>>,
    status: RefCell<(String, bool)>,
    views: Rc<VecModel<PriceRowView>>,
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
            pending: Timer::default(),
            rings,
            me: RefCell::new(RcWeak::new()),
        });
        *panel.me.borrow_mut() = Rc::downgrade(&panel);
        panel
    }

    pub fn open(self: &Rc<SettingsPanel>, slot: &RefCell<Option<SettingsWindow>>) {
        if slot.borrow().is_none() {
            NORMAL_WINDOW.store(true, Ordering::Relaxed);
            let created = SettingsWindow::new();
            NORMAL_WINDOW.store(false, Ordering::Relaxed);
            match created {
                Ok(window) => {
                    self.attach(&window);
                    let theme = window.global::<Theme>();
                    paint_title_bar_once_created(
                        &window,
                        theme.get_ground(),
                        theme.get_label(),
                        theme.get_separator(),
                    );
                    *slot.borrow_mut() = Some(window);
                }
                Err(error) => {
                    eprintln!("settings: {error}");
                    return;
                }
            }
        }
        self.flush_pending();
        self.set_status("", true);
        self.rebuild();
        if let Some(window) = slot.borrow().as_ref() {
            let _ = window.show();
        }
    }

    fn attach(self: &Rc<SettingsPanel>, window: &SettingsWindow) {
        *self.window.borrow_mut() = Some(window.as_weak());
        window.set_rows(ModelRc::from(self.views.clone()));
        let for_edit = Rc::clone(self);
        window.on_field_edited(move |row, field, text| {
            for_edit.edit(row, field, text.to_string());
        });
        let for_toggle = Rc::clone(self);
        window.on_custom_toggled(move |row, on| {
            for_toggle.toggle(row, on);
        });
        let for_tier_edit = Rc::clone(self);
        window.on_tier_field_edited(move |row, field, text| {
            for_tier_edit.tier_edit(row, field, text.to_string());
        });
        let for_tier_toggle = Rc::clone(self);
        window.on_tier_toggled(move |row, on| {
            for_tier_toggle.tier_toggle(row, on);
        });
        let for_position = Rc::clone(self);
        window.on_reset_position(move || {
            for_position.reset_position();
        });
        let for_add = Rc::clone(self);
        window.on_add_model(move |text| {
            for_add.add_model(&text);
        });
        let for_remove = Rc::clone(self);
        window.on_model_removed(move |row| {
            for_remove.remove_model(row);
        });
        self.bind_choice(
            window,
            &SHARE_RINGS,
            SettingsWindow::set_share_rings,
            SettingsWindow::set_share_rings_options,
            |window, callback| window.on_share_rings_changed(callback),
            SettingsPanel::set_share_rings,
        );
        window.set_share_period_dimmed(self.settings.borrow().share_rings == ShareRings::Off);
        self.bind_choice(
            window,
            &SHARE_PERIOD,
            SettingsWindow::set_share_period,
            SettingsWindow::set_share_period_options,
            |window, callback| window.on_share_period_changed(callback),
            SettingsPanel::set_share_period,
        );
        self.bind_choice(
            window,
            &LIMIT_RING,
            SettingsWindow::set_limit_ring,
            SettingsWindow::set_limit_ring_options,
            |window, callback| window.on_limit_ring_changed(callback),
            SettingsPanel::set_limit_ring,
        );
        window.set_outer_ring_dimmed(self.settings.borrow().limit_ring != LimitRingMode::Both);
        self.bind_choice(
            window,
            &OUTER_RING,
            SettingsWindow::set_outer_ring,
            SettingsWindow::set_outer_ring_options,
            |window, callback| window.on_outer_ring_changed(callback),
            SettingsPanel::set_outer_ring,
        );
        self.bind_choice(
            window,
            &TIME_MARK,
            SettingsWindow::set_time_mark,
            SettingsWindow::set_time_mark_options,
            |window, callback| window.on_time_mark_changed(callback),
            SettingsPanel::set_time_mark,
        );
        window.set_show_speed(i32::from(self.settings.borrow().show_speed));
        let for_speed = Rc::clone(self);
        window.on_show_speed_changed(move |index| {
            for_speed.set_show_speed(index != 0);
        });
        self.bind_choice(
            window,
            &ISLAND_SPEED_MODE,
            SettingsWindow::set_island_speed_mode,
            SettingsWindow::set_island_speed_mode_options,
            |window, callback| window.on_island_speed_mode_changed(callback),
            SettingsPanel::set_island_speed_mode,
        );
        self.repaint_speed_dimming(window);
        self.bind_choice(
            window,
            &ISLAND_SPEED_WINDOW,
            SettingsWindow::set_island_window,
            SettingsWindow::set_island_window_options,
            |window, callback| window.on_island_window_changed(callback),
            SettingsPanel::set_island_speed_window,
        );
        self.bind_choice(
            window,
            &ROW_SPEED_WINDOW,
            SettingsWindow::set_row_window,
            SettingsWindow::set_row_window_options,
            |window, callback| window.on_row_window_changed(callback),
            SettingsPanel::set_row_speed_window,
        );
    }

    fn bind_choice<C: Choice>(
        self: &Rc<Self>,
        window: &SettingsWindow,
        stored: &'static Stored<C>,
        set_selected: fn(&SettingsWindow, i32),
        set_options: fn(&SettingsWindow, ModelRc<SharedString>),
        register: impl FnOnce(&SettingsWindow, Box<dyn FnMut(i32)>),
        on_choice: fn(&SettingsPanel, C),
    ) {
        set_options(
            window,
            ModelRc::from(Rc::new(VecModel::from(
                labels::<C>()
                    .into_iter()
                    .map(SharedString::from)
                    .collect::<Vec<SharedString>>(),
            ))),
        );
        set_selected(
            window,
            i32::from((stored.field)(&mut self.settings.borrow_mut()).index()),
        );
        let for_choice = Rc::clone(self);
        register(
            window,
            Box::new(move |index| {
                let chosen = u8::try_from(index).map_or(stored.default, |known| {
                    C::from_index_or(known, stored.default)
                });
                on_choice(&for_choice, chosen);
            }),
        );
    }

    fn shown(&self) -> Option<SettingsWindow> {
        self.window.borrow().as_ref().and_then(Weak::upgrade)
    }

    fn set_status(&self, text: &str, ok: bool) {
        *self.status.borrow_mut() = (text.to_string(), ok);
        if let Some(window) = self.shown() {
            window.set_status(SharedString::from(text));
            window.set_status_ok(ok);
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
        let loaded = config::load_settings(Some(path));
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
            window.set_new_model(SharedString::default());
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
        match config::save_prices(path, &collected.changes) {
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

    fn reset_position(&self) {
        let position = Position::default();
        self.settings.borrow_mut().position = position.clone();
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, &position, scale);
        }
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_position(path, &position));
        match saved {
            Some(Err(error)) => self.set_status(
                &format!("The island is back at the top center; not saved: {error}"),
                false,
            ),
            _ => self.set_status("✓ The island is back at the top center", true),
        }
    }

    fn set_share_rings(&self, rings: ShareRings) {
        self.rings
            .switches
            .rings
            .store(rings.index(), Ordering::Relaxed);
        self.settings.borrow_mut().share_rings = rings;
        self.save_share_choices();
        if let Some(window) = self.shown() {
            window.set_share_rings(i32::from(rings.index()));
            window.set_share_period_dimmed(rings == ShareRings::Off);
        }
        self.redraw_rings();
    }

    fn set_share_period(&self, period: SharePeriod) {
        self.rings
            .switches
            .period
            .store(period.index(), Ordering::Relaxed);
        self.settings.borrow_mut().share_period = period;
        self.save_share_choices();
        if let Some(window) = self.shown() {
            window.set_share_period(i32::from(period.index()));
        }
        self.redraw_rings();
    }

    fn save_share_choices(&self) {
        let settings = self.settings.borrow();
        let saved = self.settings_file.as_deref().map(|path| {
            config::save_share_rings(path, settings.share_rings, settings.share_period)
        });
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    fn choose<C: Choice>(
        &self,
        stored: &'static Stored<C>,
        value: C,
        remember: fn(&ShareRingsHandle, C),
    ) {
        remember(&self.rings, value);
        *(stored.field)(&mut self.settings.borrow_mut()) = value;
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_choice(path, stored, value));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    fn redraw_rings(&self) {
        if let Some(island) = self.island.upgrade()
            && let Some(snapshot) = self.latest.lock().ok().and_then(|guard| guard.clone())
        {
            let now = (self.rings.clock)();
            self.rings
                .odometers
                .show_expanded(&island, &self.rings.switches.expanded(&snapshot, now));
        }
    }

    fn set_limit_ring(&self, mode: LimitRingMode) {
        self.choose(&LIMIT_RING, mode, |rings, mode| {
            rings
                .switches
                .limit_ring
                .store(mode.index(), Ordering::Relaxed);
        });
        if let Some(window) = self.shown() {
            window.set_limit_ring(i32::from(mode.index()));
            window.set_outer_ring_dimmed(mode != LimitRingMode::Both);
        }
        self.redraw_collapsed();
    }

    fn set_outer_ring(&self, outer: OuterRing) {
        self.choose(&OUTER_RING, outer, |rings, outer| {
            rings
                .switches
                .outer_ring
                .store(outer.index(), Ordering::Relaxed);
        });
        if let Some(window) = self.shown() {
            window.set_outer_ring(i32::from(outer.index()));
        }
        self.redraw_collapsed();
    }

    fn set_time_mark(&self, mark: TimeMark) {
        self.choose(&TIME_MARK, mark, |rings, mark| {
            rings
                .switches
                .time_mark
                .store(mark.index(), Ordering::Relaxed);
        });
        if let Some(window) = self.shown() {
            window.set_time_mark(i32::from(mark.index()));
        }
        self.redraw_collapsed();
    }

    fn set_show_speed(&self, show_speed: bool) {
        self.rings.switches.speed.set_shown(show_speed);
        self.settings.borrow_mut().show_speed = show_speed;
        self.save_show_speed_choice();
        if let Some(window) = self.shown() {
            window.set_show_speed(i32::from(show_speed));
            self.repaint_speed_dimming(&window);
        }
        self.wake_data_loop();
        self.redraw_collapsed();
        self.redraw_rings();
    }

    fn repaint_speed_dimming(&self, window: &SettingsWindow) {
        let (mode_dimmed, island_dimmed, row_dimmed) = speed_dimming(&self.settings.borrow());
        window.set_island_speed_mode_dimmed(mode_dimmed);
        window.set_island_window_dimmed(island_dimmed);
        window.set_row_window_dimmed(row_dimmed);
    }

    fn set_island_speed_mode(&self, mode: IslandSpeedMode) {
        self.choose(&ISLAND_SPEED_MODE, mode, |rings, mode| {
            rings.switches.speed.set_mode(mode);
        });
        if let Some(window) = self.shown() {
            window.set_island_speed_mode(i32::from(mode.index()));
            self.repaint_speed_dimming(&window);
        }
        self.wake_data_loop();
        self.redraw_collapsed();
    }

    fn set_island_speed_window(&self, speed: SpeedWindow) {
        self.choose(&ISLAND_SPEED_WINDOW, speed, |rings, speed| {
            rings.switches.speed.set_island(speed);
        });
        if let Some(window) = self.shown() {
            window.set_island_window(i32::from(speed.index()));
        }
        self.wake_data_loop();
    }

    fn set_row_speed_window(&self, speed: SpeedWindow) {
        self.choose(&ROW_SPEED_WINDOW, speed, |rings, speed| {
            rings.switches.speed.set_row(speed);
        });
        if let Some(window) = self.shown() {
            window.set_row_window(i32::from(speed.index()));
        }
        self.wake_data_loop();
    }

    fn wake_data_loop(&self) {
        let _ = self.data_events.send(DataEvent::SpeedChanged);
    }

    fn save_show_speed_choice(&self) {
        let settings = self.settings.borrow();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_show_speed(path, settings.show_speed));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    fn redraw_collapsed(&self) {
        if let Some(island) = self.island.upgrade()
            && let Some(snapshot) = self.latest.lock().ok().and_then(|guard| guard.clone())
        {
            self.rings
                .odometers
                .show_collapsed(&island, &self.rings.switches.collapsed(&snapshot));
        }
    }
}

#[cfg(test)]
mod tests;
