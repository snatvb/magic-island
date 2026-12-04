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
mod tests {
    use super::*;
    use crate::data::SpeedWindowSwitches;
    use chrono::{DateTime, Utc};
    use magic_island_core::island::{Collapsed, LimitRing, LimitRings, build_snapshot};
    use magic_island_core::opencode::{OpenCodeAnswer, OpenCodeStore};
    use magic_island_core::pricing::TokenUsage;
    use magic_island_core::settings::{
        LimitRingMode, OuterRing, Placement, SpeedWindows, TimeMark,
    };
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};
    use std::path::Path;
    use std::sync::mpsc;

    fn price(
        input: f64,
        output: f64,
        cache_read: f64,
        cache_write_5m: f64,
        cache_write_1h: f64,
    ) -> ModelPrice {
        ModelPrice {
            input,
            output,
            cache_read,
            cache_write_5m,
            cache_write_1h,
            long_context: None,
        }
    }

    fn seen(models: &[&str]) -> BTreeSet<String> {
        models.iter().map(|model| model.to_string()).collect()
    }

    fn row_with(model: &str, custom: bool, fields: [&str; FIELDS]) -> PriceRow {
        PriceRow {
            model: model.to_string(),
            builtin: String::new(),
            unpriced: false,
            custom,
            added: false,
            removable: false,
            fields: fields.map(str::to_string),
            long_context: false,
            tier_threshold: DEFAULT_TIER_THRESHOLD.to_string(),
            tier_fields: ["0"; FIELDS].map(str::to_string),
        }
    }

    fn rows_for(models: &[&str]) -> Vec<PriceRow> {
        price_rows(
            &seen(models),
            &BTreeMap::new(),
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
    }

    #[test]
    fn an_exact_model_shows_its_built_in_price_and_starts_from_it() {
        let rows = rows_for(&["claude-opus-5", "<synthetic>"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "claude-opus-5");
        assert_eq!(rows[0].builtin, "Built-in: $5 input · $25 output");
        assert!(!rows[0].unpriced);
        assert!(!rows[0].custom);
        assert_eq!(rows[0].fields, ["5", "25", "0.5", "6.25", "10"]);
    }

    #[test]
    fn a_family_only_model_names_the_family_it_is_priced_as() {
        let rows = rows_for(&["claude-opus-9-test"]);
        assert_eq!(
            rows[0].builtin,
            "Built-in, priced as opus: $4 input · $20 output"
        );
        assert!(!rows[0].unpriced);
    }

    #[test]
    fn an_unknown_model_is_marked_and_starts_from_zero() {
        let rows = price_rows(
            &seen(&["qwen3.8-flash-next"]),
            &BTreeMap::new(),
            &PriceTable::embedded(),
            &seen(&["qwen3.8-flash-next"]),
            &BTreeSet::new(),
        );
        assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
        assert!(rows[0].unpriced);
        assert!(!rows[0].custom);
        assert_eq!(rows[0].fields, ["0"; FIELDS]);
    }

    #[test]
    fn a_model_the_agent_prices_itself_says_so_and_stays_with_the_priced_rows() {
        let rows = price_rows(
            &seen(&["claude-opus-5-5", "gateway/qwen3.8-flash-next"]),
            &BTreeMap::new(),
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &seen(&["gateway/qwen3.8-flash-next"]),
        );
        let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
        assert_eq!(models, ["claude-opus-5-5", "gateway/qwen3.8-flash-next"]);
        assert_eq!(rows[1].builtin, "Priced by the agent that ran it");
        assert!(!rows[1].unpriced);
        assert_eq!(rows[1].fields, ["0"; FIELDS]);
    }

    #[test]
    fn a_model_no_agent_priced_goes_first_and_says_it_counts_as_zero() {
        let rows = price_rows(
            &seen(&["claude-opus-5-5", "gateway/qwen3.8-flash-next"]),
            &BTreeMap::new(),
            &PriceTable::embedded(),
            &seen(&["gateway/qwen3.8-flash-next"]),
            &BTreeSet::new(),
        );
        assert_eq!(rows[0].model, "gateway/qwen3.8-flash-next");
        assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
        assert!(rows[0].unpriced);
    }

    #[test]
    fn a_model_no_log_has_run_shows_the_price_it_was_added_with() {
        let overrides = BTreeMap::from([(
            "openrouter/qwen3.8".to_string(),
            price(0.0, 0.0, 0.0, 0.0, 0.0),
        )]);
        let rows = price_rows(
            &BTreeSet::new(),
            &overrides,
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert_eq!(rows[0].builtin, "My price: $0 input · $0 output");
        assert!(!rows[0].unpriced);
    }

    #[test]
    fn a_model_added_by_hand_starts_switched_on_at_zero() {
        let row = new_model_row("  openrouter/qwen3.8  ", &[], &PriceTable::embedded()).unwrap();
        assert_eq!(row.model, "openrouter/qwen3.8");
        assert!(row.custom);
        assert!(row.unpriced);
        assert_eq!(row.fields, ["0"; FIELDS]);
        assert_eq!(row.builtin, "Not in the built-in table, counted as $0");
    }

    #[test]
    fn a_model_added_by_hand_that_the_table_knows_starts_at_its_price() {
        let row = new_model_row("claude-opus-5-5", &[], &PriceTable::embedded()).unwrap();
        let known = rows_for(&["claude-opus-5-5"]);
        assert!(row.custom);
        assert!(!row.unpriced);
        assert_ne!(row.fields, ["0"; FIELDS]);
        assert_eq!(row.fields, known[0].fields);
        assert_eq!(row.builtin, known[0].builtin);
    }

    #[test]
    fn an_empty_model_id_is_refused_with_an_example() {
        for text in ["", "   "] {
            assert_eq!(
                new_model_row(text, &[], &PriceTable::embedded()).unwrap_err(),
                "Type a model id, e.g. gateway/qwen3.8-flash-next"
            );
        }
    }

    #[test]
    fn a_model_id_that_is_already_a_row_is_refused() {
        let existing = [row_with("openrouter/x", true, ["0"; FIELDS])];
        assert_eq!(
            new_model_row(" openrouter/x ", &existing, &PriceTable::embedded()).unwrap_err(),
            "openrouter/x is already in the list"
        );
    }

    #[test]
    fn a_model_with_my_price_shows_it_switched_on() {
        let overrides = BTreeMap::from([("my-model".to_string(), price(1.0, 2.0, 0.1, 1.25, 2.0))]);
        let rows = price_rows(
            &BTreeSet::new(),
            &overrides,
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "my-model");
        assert!(rows[0].custom);
        assert_eq!(rows[0].fields, ["1", "2", "0.1", "1.25", "2"]);
    }

    #[test]
    fn a_model_with_my_price_shows_it_in_the_subtitle_and_leaves_the_unpriced_group() {
        let overrides = BTreeMap::from([(
            "my-hand-model".to_string(),
            price(1.551, 7.5, 0.2, 2.5, 4.0),
        )]);
        let rows = price_rows(
            &seen(&["my-hand-model", "a-unknown"]),
            &overrides,
            &PriceTable::embedded(),
            &seen(&["a-unknown"]),
            &BTreeSet::new(),
        );
        let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
        assert_eq!(models, ["a-unknown", "my-hand-model"]);
        assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
        assert!(rows[0].unpriced);
        assert_eq!(rows[1].builtin, "My price: $1.551 input · $7.5 output");
        assert!(!rows[1].unpriced);
    }

    #[test]
    fn a_known_model_with_my_price_shows_the_own_price_too() {
        let overrides = BTreeMap::from([(
            "claude-opus-5-5".to_string(),
            price(0.4, 0.8, 0.1, 1.25, 2.0),
        )]);
        let rows = price_rows(
            &seen(&["claude-opus-5-5"]),
            &overrides,
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert_eq!(rows[0].model, "claude-opus-5-5");
        assert_eq!(rows[0].builtin, "My price: $0.4 input · $0.8 output");
        assert!(!rows[0].unpriced);
    }

    #[test]
    fn unknown_models_come_first_then_the_rest_by_name() {
        let overrides = BTreeMap::from([("zz-own".to_string(), price(1.0, 0.0, 0.0, 0.0, 0.0))]);
        let rows = price_rows(
            &seen(&[
                "claude-sonnet-5-5",
                "b-unknown",
                "claude-opus-5-5",
                "a-unknown",
            ]),
            &overrides,
            &PriceTable::embedded(),
            &seen(&["a-unknown", "b-unknown"]),
            &BTreeSet::new(),
        );
        let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
        assert_eq!(
            models,
            [
                "a-unknown",
                "b-unknown",
                "claude-opus-5-5",
                "claude-sonnet-5-5",
                "zz-own"
            ]
        );
    }

    #[test]
    fn a_switched_off_row_that_was_never_saved_changes_nothing() {
        let rows = [row_with("m", false, ["3", "1", "1", "1", "1"])];
        let collected = collect_changes(&rows, &BTreeMap::new());
        assert_eq!(collected.changes, BTreeMap::new());
        assert_eq!(collected.errors, [""]);
    }

    #[test]
    fn a_switched_off_own_price_is_removed() {
        let saved = BTreeMap::from([("m".to_string(), price(3.0, 1.0, 1.0, 1.0, 1.0))]);
        let rows = [row_with("m", false, ["3", "1", "1", "1", "1"])];
        let collected = collect_changes(&rows, &saved);
        assert_eq!(collected.changes["m"], None);
        assert_eq!(collected.errors, [""]);
    }

    #[test]
    fn a_switched_on_row_counts_empty_fields_as_zero() {
        let rows = [row_with("m", true, ["3", "", "", "", ""])];
        let collected = collect_changes(&rows, &BTreeMap::new());
        assert_eq!(collected.changes["m"], Some(price(3.0, 0.0, 0.0, 0.0, 0.0)));
    }

    #[test]
    fn a_row_accepts_comma_decimals_in_every_field() {
        let rows = [row_with("m", true, ["1,5", "15", "0.15", "1.875", "3"])];
        let collected = collect_changes(&rows, &BTreeMap::new());
        assert_eq!(
            collected.changes["m"],
            Some(price(1.5, 15.0, 0.15, 1.875, 3.0))
        );
    }

    #[test]
    fn a_bad_field_in_a_row_never_saved_adds_no_price() {
        let rows = [row_with("m", true, ["", "abc", "", "", ""])];
        let collected = collect_changes(&rows, &BTreeMap::new());
        assert_eq!(collected.changes, BTreeMap::new());
        assert_eq!(
            collected.errors,
            ["Output: not a number; the last valid price stays in use"]
        );
    }

    #[test]
    fn an_untouched_own_row_produces_no_change() {
        let saved = BTreeMap::from([("m".to_string(), price(0.075, 0.3, 0.01875, 0.0, 0.0))]);
        let mut row = row_with("m", true, ["0"; FIELDS]);
        row.fields = price_texts(&saved["m"]);
        let collected = collect_changes(&[row], &saved);
        assert_eq!(collected.changes, BTreeMap::new());
        assert_eq!(collected.errors, [""]);
    }

    #[test]
    fn an_edited_own_row_reports_the_new_price() {
        let saved = BTreeMap::from([("m".to_string(), price(5.0, 25.0, 0.5, 6.25, 10.0))]);
        let rows = [row_with("m", true, ["6", "25", "0.5", "6.25", "10"])];
        let collected = collect_changes(&rows, &saved);
        assert_eq!(
            collected.changes["m"],
            Some(price(6.0, 25.0, 0.5, 6.25, 10.0))
        );
        assert_eq!(collected.errors, [""]);
    }

    #[test]
    fn an_own_row_retyped_to_the_saved_value_produces_no_change() {
        let saved = BTreeMap::from([("m".to_string(), price(5.0, 25.0, 0.5, 6.25, 10.0))]);
        let rows = [row_with("m", true, ["$5", "25", "0.5", "6.25", "10"])];
        let collected = collect_changes(&rows, &saved);
        assert_eq!(collected.changes, BTreeMap::new());
        assert_eq!(collected.errors, [""]);
    }

    #[test]
    fn a_bad_field_keeps_the_last_saved_price_and_names_the_field() {
        let saved = BTreeMap::from([("b".to_string(), price(7.0, 7.0, 7.0, 7.0, 7.0))]);
        let rows = [
            row_with("a", true, ["1", "2", "", "", ""]),
            row_with("b", true, ["", "", "", "", "-1"]),
        ];
        let collected = collect_changes(&rows, &saved);
        assert_eq!(collected.changes.keys().collect::<Vec<_>>(), vec!["a"]);
        assert_eq!(collected.changes["a"], Some(price(1.0, 2.0, 0.0, 0.0, 0.0)));
        assert_eq!(
            collected.errors,
            [
                String::new(),
                "Cache write 1h: negative; the last valid price stays in use".to_string()
            ]
        );
    }

    #[test]
    fn editing_a_field_arms_the_pending_autosave_timer() {
        let scratch = Scratch::new("timer-arm");
        let path = scratch.file(OPUS_OWN);
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.edit(0, 0, "6".to_string());
        assert!(panel.pending.running());
        panel.pending.stop();
    }

    #[test]
    fn a_toggle_disarms_the_pending_autosave_timer() {
        let scratch = Scratch::new("timer-disarm");
        let path = scratch.file(OPUS_OWN);
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.edit(0, 0, "6".to_string());
        panel.toggle(0, false);
        assert!(!panel.pending.running());
    }

    struct Scratch {
        dir: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!(
                "magic-island-k4-panel-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch { dir }
        }

        fn file(&self, text: &str) -> PathBuf {
            let path = self.dir.join("settings.toml");
            std::fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn snapshot_with(models: &[&str]) -> IslandSnapshot {
        IslandSnapshot {
            collapsed: Collapsed::Idle { today_usd: 0.0 },
            live_tokens_per_second: None,
            combined: None,
            rows: Vec::new(),
            hidden_rows: 0,
            bars: Vec::new(),
            model_bars: Vec::new(),
            rings: LimitRings::default(),
            today_usd: 0.0,
            week_usd: 0.0,
            month_usd: None,
            today_models: Vec::new(),
            today_agents: Vec::new(),
            week_models: Vec::new(),
            week_agents: Vec::new(),
            month_models: Vec::new(),
            month_agents: Vec::new(),
            unpriced_models: BTreeSet::new(),
            models_seen: models.iter().map(|model| model.to_string()).collect(),
            reported_models: BTreeSet::new(),
        }
    }

    fn fixed_clock() -> Clock {
        let at = DateTime::parse_from_rfc3339("2026-12-02T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        Box::new(move || at)
    }

    fn started_island(
        path: &Path,
        settings_file: Option<PathBuf>,
        models: &[&str],
    ) -> (Rc<SettingsPanel>, mpsc::Receiver<DataEvent>) {
        let loaded = config::load_settings(Some(path));
        let (events, received) = mpsc::channel();
        let panel = SettingsPanel::new(
            slint::Weak::default(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(loaded.settings)),
            settings_file,
            events,
            Arc::new(Mutex::new(Some(snapshot_with(models)))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        (panel, received)
    }

    fn row_of(panel: &SettingsPanel, model: &str) -> usize {
        panel
            .rows
            .borrow()
            .iter()
            .position(|row| row.model == model)
            .unwrap_or_else(|| panic!("{model} has no row"))
    }

    fn type_into(panel: &SettingsPanel, model: &str, field: usize, text: &str) {
        let index = row_of(panel, model);
        panel.rows.borrow_mut()[index].fields[field] = text.to_string();
        panel.autosave();
    }

    fn switch_on(panel: &SettingsPanel, model: &str) {
        let index = row_of(panel, model);
        panel.rows.borrow_mut()[index].custom = true;
        panel.autosave();
    }

    fn prices_on_disk(path: &Path) -> BTreeMap<String, ModelPrice> {
        Settings::from_toml(&std::fs::read_to_string(path).unwrap())
            .unwrap()
            .prices
    }

    const OPUS_OWN: &str = "[prices.\"claude-opus-5\"]\ninput = 5.0\noutput = 25.0\ncache_read = 0.5\ncache_write_5m = 6.25\ncache_write_1h = 10.0\n";
    const SONNET_OWN: &str = "[prices.\"claude-sonnet-5-5\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n";

    fn hand_edit(path: &Path, from: &str, to: &str) {
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.contains(from), "{text}");
        std::fs::write(path, text.replace(from, to)).unwrap();
    }

    #[test]
    fn a_price_added_by_hand_survives_an_autosave_of_another_model() {
        let scratch = Scratch::new("hand-added");
        let path = scratch.file(OPUS_OWN);
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("[prices.\"my-local-model\"]\ninput = 1.0\noutput = 2.0\n");
        std::fs::write(&path, &text).unwrap();
        panel.rebuild();
        type_into(&panel, "claude-opus-5", 0, "6");
        let on_disk = prices_on_disk(&path);
        assert_eq!(on_disk["claude-opus-5"].input, 6.0);
        assert!(
            on_disk.contains_key("my-local-model"),
            "the hand-added price is gone after an autosave: {}",
            std::fs::read_to_string(&path).unwrap()
        );
    }

    #[test]
    fn a_hand_changed_value_in_another_row_survives_a_switch() {
        let scratch = Scratch::new("hand-changed");
        let path = scratch.file(OPUS_OWN);
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        let edited = std::fs::read_to_string(&path)
            .unwrap()
            .replace("input = 5.0", "input = 7.0");
        std::fs::write(&path, edited).unwrap();
        panel.rebuild();
        switch_on(&panel, "claude-sonnet-5-5");
        let on_disk = prices_on_disk(&path);
        assert!(on_disk.contains_key("claude-sonnet-5-5"));
        assert_eq!(
            on_disk["claude-opus-5"].input, 7.0,
            "the hand edit of opus was reverted by a switch on another row"
        );
    }

    #[test]
    fn an_untouched_price_is_never_rounded_by_an_autosave() {
        let scratch = Scratch::new("rounding");
        let path = scratch
            .file("[prices.\"gemini-cheap\"]\ninput = 0.075\noutput = 0.3\ncache_read = 0.01875\n");
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["gemini-cheap", "claude-opus-5"],
        );
        panel.rebuild();
        switch_on(&panel, "claude-opus-5");
        let on_disk = prices_on_disk(&path);
        assert!(on_disk.contains_key("claude-opus-5"));
        assert_eq!(
            on_disk["gemini-cheap"].cache_read, 0.01875,
            "an untouched row was rewritten from its 4-decimal text"
        );
    }

    #[test]
    fn a_hand_written_synthetic_price_survives_an_autosave() {
        let scratch = Scratch::new("synthetic");
        let path = scratch.file("[prices.\"<synthetic>\"]\ninput = 1.0\n");
        let (panel, _events) =
            started_island(&path, Some(path.clone()), &["<synthetic>", "claude-opus-5"]);
        panel.rebuild();
        switch_on(&panel, "claude-opus-5");
        assert!(
            prices_on_disk(&path).contains_key("<synthetic>"),
            "{}",
            std::fs::read_to_string(&path).unwrap()
        );
    }

    #[test]
    fn a_hand_edit_made_while_the_window_is_open_survives_two_autosaves() {
        let scratch = Scratch::new("open-hand-edit");
        let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        panel.rebuild();
        hand_edit(&path, "input = 5.0", "input = 7.0");
        type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
        assert_eq!(prices_on_disk(&path)["claude-opus-5"].input, 7.0);
        type_into(&panel, "claude-sonnet-5-5", 0, "1.75");
        assert_eq!(prices_on_disk(&path)["claude-sonnet-5-5"].input, 1.75);
        assert_eq!(
            prices_on_disk(&path)["claude-opus-5"].input,
            7.0,
            "the opus row was never touched in the window; its hand edit was reverted by the second autosave"
        );
    }

    #[test]
    fn a_hand_edit_of_a_model_just_saved_in_the_window_survives_the_next_autosave() {
        let scratch = Scratch::new("saved-then-hand-edit");
        let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        panel.rebuild();
        type_into(&panel, "claude-opus-5", 0, "6");
        hand_edit(&path, "input = 6.0", "input = 8.0");
        type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
        assert_eq!(
            prices_on_disk(&path)["claude-opus-5"].input,
            8.0,
            "the window wrote its own earlier opus price over the hand edit"
        );
    }

    #[test]
    fn a_price_added_by_hand_after_the_window_switched_it_off_survives_the_next_autosave() {
        let scratch = Scratch::new("off-then-hand-add");
        let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        panel.rebuild();
        let opus = row_of(&panel, "claude-opus-5");
        panel.rows.borrow_mut()[opus].custom = false;
        panel.autosave();
        assert!(!prices_on_disk(&path).contains_key("claude-opus-5"));
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{text}{OPUS_OWN}")).unwrap();
        type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
        assert!(
            prices_on_disk(&path).contains_key("claude-opus-5"),
            "the window removed the opus price again although it was added by hand after the switch-off"
        );
    }

    #[test]
    fn a_hand_added_price_for_a_listed_model_survives_two_autosaves_while_open() {
        let scratch = Scratch::new("open-hand-add");
        let path = scratch.file(OPUS_OWN);
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        panel.rebuild();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{text}{SONNET_OWN}")).unwrap();
        type_into(&panel, "claude-opus-5", 0, "6");
        assert!(prices_on_disk(&path).contains_key("claude-sonnet-5-5"));
        type_into(&panel, "claude-opus-5", 0, "6.5");
        assert!(
            prices_on_disk(&path).contains_key("claude-sonnet-5-5"),
            "the sonnet row was never touched in the window; its hand-added price was removed: {}",
            std::fs::read_to_string(&path).unwrap()
        );
    }

    #[test]
    fn a_price_removed_by_hand_while_the_window_is_open_stays_removed() {
        let scratch = Scratch::new("open-hand-remove");
        let path = scratch.file(&format!("{OPUS_OWN}{SONNET_OWN}"));
        let (panel, _events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        panel.rebuild();
        std::fs::write(&path, SONNET_OWN).unwrap();
        type_into(&panel, "claude-sonnet-5-5", 0, "1.5");
        assert!(!prices_on_disk(&path).contains_key("claude-opus-5"));
        type_into(&panel, "claude-sonnet-5-5", 0, "1.75");
        assert!(
            !prices_on_disk(&path).contains_key("claude-opus-5"),
            "the opus row was never touched in the window; the price removed by hand came back"
        );
    }

    #[test]
    fn an_untouched_field_of_an_edited_row_keeps_its_fifth_decimal() {
        let scratch = Scratch::new("field-rounding");
        let path = scratch
            .file("[prices.\"gemini-cheap\"]\ninput = 0.075\noutput = 0.3\ncache_read = 0.01875\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["gemini-cheap"]);
        panel.rebuild();
        type_into(&panel, "gemini-cheap", 0, "0.08");
        let on_disk = prices_on_disk(&path);
        assert_eq!(on_disk["gemini-cheap"].input, 0.08);
        assert_eq!(
            on_disk["gemini-cheap"].cache_read, 0.01875,
            "only Input was edited; Cache read was rewritten from its 4-decimal text"
        );
    }

    #[test]
    fn merged_price_keeps_an_unchanged_field_at_the_exact_base_value() {
        let base = price(0.075, 0.3, 0.01875, 0.06, 0.12);
        let fields = price_texts(&base);
        assert_ne!(fields[2], "0.01875", "the displayed text is rounded");
        let merged = merged_price(&fields, Some(&base)).unwrap();
        assert_eq!(merged.cache_read, 0.01875);
        assert_eq!(merged, base);
    }

    #[test]
    fn merged_price_parses_a_changed_field() {
        let base = price(5.0, 25.0, 0.5, 6.25, 10.0);
        let fields = ["6", "25", "0.5", "6.25", "10"].map(str::to_string);
        assert_eq!(
            merged_price(&fields, Some(&base)).unwrap(),
            price(6.0, 25.0, 0.5, 6.25, 10.0)
        );
    }

    #[test]
    fn merged_price_names_the_field_of_a_bad_change() {
        let base = price(5.0, 25.0, 0.5, 6.25, 10.0);
        let fields = ["5", "abc", "0.5", "6.25", "10"].map(str::to_string);
        assert_eq!(
            merged_price(&fields, Some(&base)).unwrap_err(),
            "Output: not a number"
        );
    }

    #[test]
    fn the_price_line_says_when_a_second_tier_applies() {
        let rows = rows_for(&["claude-haiku-5-5", "claude-opus-5"]);
        let line = |model: &str| {
            rows.iter()
                .find(|row| row.model == model)
                .expect("the row")
                .builtin
                .clone()
        };
        assert_eq!(
            line("claude-haiku-5-5"),
            "Built-in: $0.1 input · $0.5 output · long context above 100k"
        );
        assert!(!line("claude-opus-5").contains("long context"));
        let tiered = ModelPrice {
            long_context: Some(Box::new(Tier {
                above_prompt_tokens: 150_000,
                price: price(0.4, 2.4, 0.04, 0.6, 1.2),
            })),
            ..price(0.1, 0.4, 0.01, 0.125, 0.2)
        };
        assert_eq!(
            own_price_text(&tiered),
            "My price: $0.1 input · $0.4 output · long context above 150k"
        );
    }

    #[test]
    fn a_tiered_built_in_model_shows_the_tier_switch_on_and_read_only() {
        let rows = rows_for(&["claude-haiku-5-5", "claude-opus-5"]);
        let haiku = rows
            .iter()
            .find(|row| row.model == "claude-haiku-5-5")
            .expect("the haiku row");
        assert!(haiku.long_context);
        assert_eq!(haiku.tier_threshold, "100000");
        assert_eq!(haiku.tier_fields, ["0.5", "2.5", "0.05", "0.625", "1"]);
        let view = row_view(haiku, "");
        assert!(
            !view.tier_visible,
            "without My price the built-in tier applies silently, no Long context row"
        );
        assert!(view.long_context);
        let opus = rows
            .iter()
            .find(|row| row.model == "claude-opus-5")
            .expect("the opus row");
        assert!(!opus.long_context);
        assert_eq!(opus.tier_threshold, "200000");
        assert_eq!(opus.tier_fields, ["0"; FIELDS]);
        assert!(!row_view(opus, "").tier_visible);
    }

    #[test]
    fn an_overridden_tier_shows_the_own_values_editable_and_not_the_built_in_ones() {
        let overrides = BTreeMap::from([(
            "claude-haiku-5-5".to_string(),
            ModelPrice {
                long_context: Some(Box::new(Tier {
                    above_prompt_tokens: 150_000,
                    price: price(0.4, 2.4, 0.04, 0.6, 1.2),
                })),
                ..price(0.1, 0.4, 0.01, 0.125, 0.2)
            },
        )]);
        let rows = price_rows(
            &seen(&["claude-haiku-5-5"]),
            &overrides,
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert!(rows[0].long_context);
        assert_eq!(rows[0].tier_threshold, "150000");
        assert_eq!(rows[0].tier_fields, ["0.4", "2.4", "0.04", "0.6", "1.2"]);
        let view = row_view(&rows[0], "");
        assert!(view.tier_visible);
    }

    #[test]
    fn a_custom_price_without_a_tier_offers_the_switch_off_prefilled_with_the_built_in_tier() {
        let overrides = BTreeMap::from([(
            "claude-haiku-5-5".to_string(),
            price(0.1, 0.4, 0.01, 0.125, 0.2),
        )]);
        let rows = price_rows(
            &seen(&["claude-haiku-5-5"]),
            &overrides,
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert!(!rows[0].long_context);
        assert_eq!(rows[0].tier_threshold, "100000");
        assert_eq!(rows[0].tier_fields, ["0.5", "2.5", "0.05", "0.625", "1"]);
        let view = row_view(&rows[0], "");
        assert!(view.tier_visible);
        assert!(!view.long_context);
    }

    #[test]
    fn merged_price_without_a_base_parses_every_field() {
        let fields = ["1", "2", "3", "4", "5"].map(str::to_string);
        assert_eq!(
            merged_price(&fields, None).unwrap(),
            price(1.0, 2.0, 3.0, 4.0, 5.0)
        );
        let bad = ["1", "2", "-3", "4", "5"].map(str::to_string);
        assert_eq!(
            merged_price(&bad, None).unwrap_err(),
            "Cache read: negative"
        );
    }

    #[test]
    fn reset_after_a_broken_start_still_moves_the_island_and_says_it_was_not_saved() {
        let scratch = Scratch::new("reset-broken");
        let path = scratch.file("position = 5\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        let dragged = Position {
            monitor: None,
            placement: Placement::Free { x: -3000, y: 9000 },
        };
        panel.settings.borrow_mut().position = dragged;
        panel.reset_position();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "position = 5\n");
        assert_eq!(
            panel.settings.borrow().position,
            Position::default(),
            "Reset refused to move the island because the file it cannot write is broken"
        );
        let status = panel.status.borrow();
        assert!(
            !status.1,
            "the save still failed and must be reported: {}",
            status.0
        );
        assert!(
            status
                .0
                .starts_with("The island is back at the top center; not saved: "),
            "{}",
            status.0
        );
    }

    #[test]
    fn an_autosave_on_a_file_broken_while_running_keeps_the_file_and_the_prices() {
        let scratch = Scratch::new("broken-later");
        let path = scratch.file(OPUS_OWN);
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        let half = "session_filters = []\n[prices.other\n";
        std::fs::write(&path, half).unwrap();
        panel.rebuild();
        type_into(&panel, "claude-opus-5", 0, "6");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), half);
        assert!(
            events.try_recv().is_err(),
            "the island got prices that were not saved"
        );
        assert_eq!(panel.settings.borrow().prices["claude-opus-5"].input, 5.0);
    }

    #[test]
    fn an_autosave_on_a_read_only_file_keeps_the_file_and_the_prices() {
        let scratch = Scratch::new("read-only");
        let path = scratch.file(OPUS_OWN);
        let writable = std::fs::metadata(&path).unwrap().permissions();
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        let mut read_only = std::fs::metadata(&path).unwrap().permissions();
        read_only.set_readonly(true);
        std::fs::set_permissions(&path, read_only).unwrap();
        panel.rebuild();
        type_into(&panel, "claude-opus-5", 0, "6");
        std::fs::set_permissions(&path, writable).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(after, OPUS_OWN);
        assert!(events.try_recv().is_err());
        let leftovers: Vec<_> = std::fs::read_dir(&scratch.dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn a_drag_save_and_a_hand_edit_and_an_autosave_keep_all_three() {
        let scratch = Scratch::new("three-writers");
        let path = scratch.file(OPUS_OWN);
        let (panel, events) = started_island(
            &path,
            Some(path.clone()),
            &["claude-opus-5", "claude-sonnet-5-5"],
        );
        panel.rebuild();
        type_into(&panel, "claude-opus-5", 1, "30");
        let moved = Position {
            monitor: Some("\\\\.\\DISPLAY2".to_string()),
            placement: Placement::Free { x: 5, y: 6 },
        };
        config::save_position(&path, &moved).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("session_filters = [\"-mine-\"]\n{text}")).unwrap();
        switch_on(&panel, "claude-sonnet-5-5");
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back.position, moved);
        assert_eq!(back.session_filters, vec!["-mine-".to_string()]);
        assert_eq!(back.prices["claude-opus-5"].output, 30.0);
        assert!(back.prices.contains_key("claude-sonnet-5-5"));
        let sent: Vec<DataEvent> = events.try_iter().collect();
        assert_eq!(sent.len(), 2, "{sent:?}");
    }

    #[test]
    fn a_file_fixed_by_hand_after_a_broken_start_takes_prices_again() {
        let scratch = Scratch::new("fixed-later");
        let path = scratch.file("position = 5\n");
        let loaded = config::load_settings(Some(&path));
        std::fs::write(&path, OPUS_OWN).unwrap();
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        *panel.settings.borrow_mut() = loaded.settings;
        panel.rebuild();
        switch_on(&panel, "claude-opus-5");
        type_into(&panel, "claude-opus-5", 0, "9");
        assert_eq!(
            prices_on_disk(&path)["claude-opus-5"].input,
            9.0,
            "the file was fixed by hand, the price is still not saved"
        );
    }

    #[test]
    fn a_rebuild_after_a_hand_edit_sends_the_file_prices_once() {
        let scratch = Scratch::new("rebuild-events");
        let path = scratch.file(OPUS_OWN);
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        assert_eq!(events.try_iter().count(), 0);
        let edited = std::fs::read_to_string(&path)
            .unwrap()
            .replace("input = 5.0", "input = 7.0");
        std::fs::write(&path, edited).unwrap();
        panel.rebuild();
        let sent: Vec<DataEvent> = events.try_iter().collect();
        assert_eq!(sent.len(), 1, "{sent:?}");
        let DataEvent::Prices(prices) = &sent[0] else {
            panic!("expected a prices event, got {:?}", sent[0]);
        };
        assert_eq!(prices["claude-opus-5"].input, 7.0);
        assert_eq!(panel.settings.borrow().prices["claude-opus-5"].input, 7.0);
        panel.rebuild();
        assert_eq!(events.try_iter().count(), 0);
    }

    #[test]
    fn a_toggle_saves_immediately() {
        let scratch = Scratch::new("toggle-saves");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-sonnet-5-5"]);
        panel.rebuild();
        panel.toggle(0, true);
        let on_disk = prices_on_disk(&path);
        assert!(on_disk.contains_key("claude-sonnet-5-5"));
        assert!(
            panel
                .settings
                .borrow()
                .prices
                .contains_key("claude-sonnet-5-5")
        );
        assert_eq!(events.try_iter().count(), 1);
    }

    #[test]
    fn a_model_added_by_hand_is_saved_when_a_price_is_typed_and_stays_after_the_window_reopens() {
        let scratch = Scratch::new("added-by-hand");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.add_model("openrouter/x");
        assert_eq!(panel.status.borrow().0, "Type the price for openrouter/x");
        assert!(panel.status.borrow().1);
        assert!(
            !prices_on_disk(&path).contains_key("openrouter/x"),
            "{}",
            std::fs::read_to_string(&path).unwrap()
        );
        type_into(&panel, "openrouter/x", 0, "0.075");
        assert_eq!(panel.status.borrow().0, "✓ Saved");
        assert_eq!(prices_on_disk(&path)["openrouter/x"].input, 0.075);
        let sent: Vec<DataEvent> = events.try_iter().collect();
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(matches!(sent[0], DataEvent::Prices(_)));
        panel.rebuild();
        let added = panel
            .rows
            .borrow()
            .iter()
            .find(|row| row.model == "openrouter/x")
            .expect("the model added by hand is gone when the window reopens")
            .clone();
        assert!(added.custom, "My price is off after the window reopened");
    }

    #[test]
    fn the_list_puts_the_snapshot_unpriced_model_first_and_calls_the_rest_agent_priced() {
        let scratch = Scratch::new("snapshot-unpriced");
        let path = scratch.file("session_filters = []\n");
        let loaded = config::load_settings(Some(&path));
        let (events, _received) = mpsc::channel();
        let mut snapshot = snapshot_with(&[
            "claude-opus-5-5",
            "gateway/qwen3.8-flash-next",
            "gateway/priced-by-agent",
        ]);
        snapshot.unpriced_models = seen(&["gateway/qwen3.8-flash-next"]);
        snapshot.reported_models = seen(&["gateway/priced-by-agent"]);
        let panel = SettingsPanel::new(
            slint::Weak::default(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(loaded.settings)),
            Some(path),
            events,
            Arc::new(Mutex::new(Some(snapshot))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.rebuild();
        let rows = panel.rows.borrow();
        assert_eq!(
            rows.iter()
                .map(|row| row.model.as_str())
                .collect::<Vec<_>>(),
            [
                "gateway/qwen3.8-flash-next",
                "claude-opus-5-5",
                "gateway/priced-by-agent"
            ]
        );
        assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
        assert!(rows[0].unpriced);
        assert_eq!(rows[2].builtin, "Priced by the agent that ran it");
        assert!(!rows[2].unpriced);
    }

    #[test]
    fn adding_a_model_that_is_already_listed_writes_nothing_and_says_so() {
        let scratch = Scratch::new("added-twice");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.add_model("openrouter/x");
        let before = std::fs::read_to_string(&path).unwrap();
        panel.add_model("openrouter/x");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let status = panel.status.borrow();
        assert_eq!(status.0, "openrouter/x is already in the list");
        assert!(!status.1);
        assert_eq!(
            panel
                .rows
                .borrow()
                .iter()
                .filter(|row| row.model == "openrouter/x")
                .count(),
            1
        );
        assert_eq!(events.try_iter().count(), 0);
    }

    #[test]
    fn reset_position_writes_the_default_position_to_the_file() {
        let scratch = Scratch::new("reset-position");
        let path = scratch.file(OPUS_OWN);
        let dragged = Position {
            monitor: None,
            placement: Placement::Free { x: 5, y: 6 },
        };
        config::save_position(&path, &dragged).unwrap();
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.reset_position();
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back.position, Position::default());
        assert!(back.prices.contains_key("claude-opus-5"));
        assert_eq!(panel.settings.borrow().position, Position::default());
    }

    #[test]
    fn a_share_rings_choice_shares_the_mode_and_keeps_the_rest_of_the_file() {
        let scratch = Scratch::new("share-rings");
        let path = scratch.file("session_filters = []\nstart_hidden = true\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel.set_share_rings(ShareRings::Tokens);
        assert_eq!(
            panel.rings.switches.rings.load(Ordering::Relaxed),
            ShareRings::Tokens.index()
        );
        assert_eq!(panel.settings.borrow().share_rings, ShareRings::Tokens);
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back.share_rings, ShareRings::Tokens);
        assert_eq!(back.share_period, SharePeriod::Week);
        assert_eq!(back.session_filters, Vec::<String>::new());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("start_hidden = true"),
            "the unknown key was lost: {}",
            std::fs::read_to_string(&path).unwrap()
        );
    }

    #[test]
    fn a_period_choice_shares_the_period_and_saves_both_keys() {
        let scratch = Scratch::new("share-period");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel.set_share_period(SharePeriod::Month);
        assert_eq!(
            panel.rings.switches.period.load(Ordering::Relaxed),
            SharePeriod::Month.index()
        );
        assert_eq!(panel.settings.borrow().share_period, SharePeriod::Month);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("share_period = \"month\""), "{text}");
        assert!(text.contains("share_rings = \"money\""), "{text}");
        let back = Settings::from_toml(&text).unwrap();
        assert_eq!(back.share_period, SharePeriod::Month);
        assert_eq!(back.share_rings, ShareRings::Money);
    }

    #[test]
    fn a_broken_file_reports_that_the_share_rings_choice_was_not_saved() {
        let scratch = Scratch::new("share-rings-broken");
        let path = scratch.file("position = 5\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel.set_share_rings(ShareRings::Off);
        assert_eq!(
            panel.rings.switches.rings.load(Ordering::Relaxed),
            ShareRings::Off.index()
        );
        assert_eq!(panel.settings.borrow().share_rings, ShareRings::Off);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "position = 5\n");
        let status = panel.status.borrow();
        assert!(!status.1, "{}", status.0);
        assert!(status.0.starts_with("Not saved: "), "{}", status.0);
    }

    #[test]
    fn the_limit_ring_control_starts_at_the_saved_choice_and_saves_each_click() {
        crate::test_platform::install();
        let scratch = Scratch::new("limit-ring-segments");
        let path = scratch.file("session_filters = []\nlimit_ring = \"week\"\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(
            window.get_limit_ring(),
            LimitRingMode::Week.index() as i32,
            "the file says Week and the control starts elsewhere"
        );
        for (index, mode, word) in [
            (0, LimitRingMode::Both, "both"),
            (1, LimitRingMode::FiveHour, "five_hour"),
            (2, LimitRingMode::Week, "week"),
            (3, LimitRingMode::Fuller, "fuller"),
            (4, LimitRingMode::Off, "off"),
        ] {
            window.invoke_limit_ring_changed(index);
            assert_eq!(panel.settings.borrow().limit_ring, mode, "segment {index}");
            assert_eq!(
                LimitRingMode::from_index(panel.rings.switches.limit_ring.load(Ordering::Relaxed)),
                mode,
                "segment {index}"
            );
            assert_eq!(
                window.get_limit_ring(),
                index,
                "segment {index} did not move the highlight"
            );
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                text.contains(&format!("limit_ring = \"{word}\"")),
                "segment {index}: {text}"
            );
            assert_eq!(
                Settings::from_toml(&text).unwrap().limit_ring,
                mode,
                "segment {index}"
            );
        }
    }

    #[test]
    fn the_outer_ring_control_starts_at_the_saved_choice_and_saves_its_click() {
        crate::test_platform::install();
        let scratch = Scratch::new("outer-ring");
        let path = scratch.file("outer_ring = \"week\"\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(
            window.get_outer_ring(),
            OuterRing::Week.index() as i32,
            "the file says Week and the control starts elsewhere"
        );
        window.invoke_outer_ring_changed(0);
        assert_eq!(panel.settings.borrow().outer_ring, OuterRing::FiveHour);
        assert_eq!(
            OuterRing::from_index(panel.rings.switches.outer_ring.load(Ordering::Relaxed)),
            OuterRing::FiveHour
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("outer_ring = \"five_hour\""), "{text}");
        assert!(
            !text.contains("limit_ring"),
            "one control wrote the other key: {text}"
        );
        assert_eq!(
            window.get_outer_ring(),
            0,
            "the control did not move the highlight"
        );
    }

    #[test]
    fn the_outer_ring_control_goes_dim_while_the_island_shows_one_ring() {
        crate::test_platform::install();
        let scratch = Scratch::new("outer-ring-dimmed");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert!(
            !window.get_outer_ring_dimmed(),
            "Outer ring starts dim although the island shows both"
        );
        window.invoke_limit_ring_changed(3);
        assert!(
            window.get_outer_ring_dimmed(),
            "Outer ring stayed live while the island shows one ring"
        );
        window.invoke_limit_ring_changed(0);
        assert!(
            !window.get_outer_ring_dimmed(),
            "Outer ring stayed dim after the island went back to both"
        );
    }

    #[test]
    fn the_speed_window_controls_start_at_the_saved_choices_and_save_their_clicks() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows");
        let path = scratch
            .file("show_speed = true\nisland_speed_window = \"15s\"\nrow_speed_window = \"2m\"\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(
            window.get_island_window(),
            SpeedWindow::S15.index() as i32,
            "the file says 15 s and the island window control starts elsewhere"
        );
        assert_eq!(
            window.get_row_window(),
            SpeedWindow::M2.index() as i32,
            "the file says 2 m and the row control starts elsewhere"
        );
        assert!(
            !window.get_island_window_dimmed(),
            "the island window control is dim while the speed is on"
        );
        assert!(
            !window.get_row_window_dimmed(),
            "the row window control is dim while the speed is on"
        );
        window.invoke_island_window_changed(SpeedWindow::M5.index() as i32);
        assert_eq!(panel.settings.borrow().island_speed_window, SpeedWindow::M5);
        assert_eq!(panel.rings.switches.speed.island(), SpeedWindow::M5);
        window.invoke_row_window_changed(SpeedWindow::S30.index() as i32);
        assert_eq!(panel.settings.borrow().row_speed_window, SpeedWindow::S30);
        assert_eq!(panel.rings.switches.speed.row(), SpeedWindow::S30);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_speed_window = \"5m\""), "{text}");
        assert!(text.contains("row_speed_window = \"30s\""), "{text}");
        assert!(text.contains("show_speed = true"), "{text}");
        assert_eq!(text.matches("island_speed_window").count(), 1, "{text}");
        assert_eq!(text.matches("row_speed_window").count(), 1, "{text}");
        assert_eq!(
            window.get_island_window(),
            SpeedWindow::M5.index() as i32,
            "the island window control did not move the highlight"
        );
        assert_eq!(
            window.get_row_window(),
            SpeedWindow::S30.index() as i32,
            "the row control did not move the highlight"
        );
    }

    #[test]
    fn the_speed_window_controls_go_dim_while_the_speed_is_off() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows-dimmed");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert!(
            window.get_island_window_dimmed(),
            "the island window control is live although the speed is off"
        );
        assert!(
            window.get_row_window_dimmed(),
            "the row window control is live although the speed is off"
        );
        window.invoke_show_speed_changed(1);
        assert!(
            !window.get_island_window_dimmed(),
            "the island window control stayed dim after the speed went on"
        );
        assert!(
            !window.get_row_window_dimmed(),
            "the row window control stayed dim after the speed went on"
        );
        window.invoke_show_speed_changed(0);
        assert!(
            window.get_island_window_dimmed(),
            "the island window control stayed live after the speed went off"
        );
        assert!(
            window.get_row_window_dimmed(),
            "the row window control stayed live after the speed went off"
        );
    }

    #[test]
    fn the_speed_window_controls_default_to_60s_and_5m_when_the_file_says_nothing() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows-default");
        let path = scratch.file("session_filters = []\nshow_speed = true\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(window.get_island_window(), SpeedWindow::M1.index() as i32);
        assert_eq!(window.get_row_window(), SpeedWindow::M5.index() as i32);
    }

    #[test]
    fn a_segment_index_out_of_reach_falls_back_to_the_control_default() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows-unknown-index");
        let path = scratch.file("show_speed = true\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        window.invoke_island_window_changed(SpeedWindow::S5.index() as i32);
        window.invoke_row_window_changed(SpeedWindow::S5.index() as i32);
        window.invoke_island_window_changed(SpeedWindow::ALL.len() as i32);
        assert_eq!(
            panel.settings.borrow().island_speed_window,
            SpeedWindow::M1,
            "an unknown island index did not fall back to 60 s"
        );
        assert_eq!(panel.rings.switches.speed.island(), SpeedWindow::M1);
        assert_eq!(window.get_island_window(), SpeedWindow::M1.index() as i32);
        window.invoke_row_window_changed(SpeedWindow::ALL.len() as i32);
        assert_eq!(
            panel.settings.borrow().row_speed_window,
            SpeedWindow::M5,
            "an unknown row index did not fall back to 5 m"
        );
        assert_eq!(panel.rings.switches.speed.row(), SpeedWindow::M5);
        assert_eq!(window.get_row_window(), SpeedWindow::M5.index() as i32);
        window.invoke_island_window_changed(-1);
        assert_eq!(
            panel.settings.borrow().island_speed_window,
            SpeedWindow::M1,
            "a negative island index chose the first segment instead of the default"
        );
        window.invoke_row_window_changed(-1);
        assert_eq!(
            panel.settings.borrow().row_speed_window,
            SpeedWindow::M5,
            "a negative row index chose the first segment instead of the default"
        );
        window.invoke_share_rings_changed(ShareRings::Tokens.index() as i32);
        window.invoke_share_rings_changed(-1);
        assert_eq!(
            panel.settings.borrow().share_rings,
            ShareRings::Money,
            "a negative rings index chose the first segment instead of the default"
        );
        assert_eq!(
            ShareRings::from_index(panel.rings.switches.rings.load(Ordering::Relaxed)),
            ShareRings::Money
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("island_speed_window = \"60s\""),
            "the fallback did not save: {text}"
        );
        assert!(
            text.contains("row_speed_window = \"5m\""),
            "the fallback did not save: {text}"
        );
    }

    #[test]
    fn the_island_speed_control_starts_at_the_saved_choice_and_saves_on_a_click() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-mode-save");
        let path = scratch.file("show_speed = true\nisland_speed_mode = \"combined\"\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(
            window.get_island_speed_mode(),
            IslandSpeedMode::Combined.index() as i32,
            "the file says Combined and the control starts elsewhere"
        );
        assert!(
            !window.get_island_speed_mode_dimmed(),
            "the island speed control is dim while the speed is on"
        );
        assert!(
            !window.get_island_window_dimmed(),
            "the island window is dim although Combined sums the speeds over it"
        );
        assert!(
            !window.get_row_window_dimmed(),
            "the row window control is dim although Combined reads it"
        );
        window.invoke_island_speed_mode_changed(IslandSpeedMode::Throughput.index() as i32);
        assert_eq!(
            panel.settings.borrow().island_speed_mode,
            IslandSpeedMode::Throughput
        );
        assert_eq!(
            panel.rings.switches.speed.mode(),
            IslandSpeedMode::Throughput
        );
        assert!(
            !window.get_island_window_dimmed(),
            "the island window stayed dim after the mode went back to Throughput"
        );
        assert_eq!(
            window.get_island_speed_mode(),
            IslandSpeedMode::Throughput.index() as i32,
            "the control did not move the highlight"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("island_speed_mode = \"throughput\""),
            "{text}"
        );
        assert_eq!(text.matches("island_speed_mode").count(), 1, "{text}");
        assert!(text.contains("show_speed = true"), "{text}");
        assert_eq!(panel.status.borrow().0, "✓ Saved");
    }

    fn assert_woken(events: &mpsc::Receiver<DataEvent>) {
        let sent = events.try_iter().collect::<Vec<_>>();
        assert!(
            sent.contains(&DataEvent::SpeedChanged),
            "a click on a speed control did not wake the data loop: {sent:?}"
        );
    }

    #[test]
    fn the_speed_controls_wake_the_data_loop() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-wake");
        let path = scratch.file("session_filters = []\nshow_speed = true\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        window.invoke_show_speed_changed(0);
        assert_woken(&events);
        window.invoke_show_speed_changed(1);
        assert_woken(&events);
        window.invoke_island_speed_mode_changed(IslandSpeedMode::Combined.index() as i32);
        assert_woken(&events);
        window.invoke_island_window_changed(SpeedWindow::S15.index() as i32);
        assert_woken(&events);
        window.invoke_row_window_changed(SpeedWindow::S30.index() as i32);
        assert_woken(&events);
    }

    #[test]
    fn the_island_speed_control_is_dim_and_inert_while_the_speed_is_off() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-mode-inert");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert!(
            window.get_island_speed_mode_dimmed(),
            "the island speed control is live although the speed is off"
        );
        window.invoke_show_speed_changed(1);
        crate::test_platform::render_last_window(720, 640);
        let y =
            speed_mode_row_y(&window, &panel).expect("a click reaches the Island speed control");
        assert!(!window.get_island_speed_mode_dimmed());
        click(&window, speed_mode_segment_x(&window, 1.0), y);
        assert_eq!(
            panel.settings.borrow().island_speed_mode,
            IslandSpeedMode::Combined,
            "a live click on the second segment did not choose Combined"
        );
        window.invoke_show_speed_changed(0);
        let before = std::fs::read_to_string(&path).unwrap();
        crate::test_platform::render_last_window(720, 640);
        click(&window, speed_mode_segment_x(&window, 0.0), y);
        assert_eq!(
            panel.settings.borrow().island_speed_mode,
            IslandSpeedMode::Combined,
            "a dimmed Island speed control took a click"
        );
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(before, after, "a click on the dimmed control saved");
    }

    fn speed_mode_row_y(window: &SettingsWindow, panel: &SettingsPanel) -> Option<f32> {
        let x = speed_mode_segment_x(window, 1.0);
        for step in 0..200 {
            let y = 40.0 + step as f32 * 2.0;
            click(window, x, y);
            if !panel.settings.borrow().show_speed {
                window.invoke_show_speed_changed(1);
            }
            if panel.settings.borrow().island_speed_mode == IslandSpeedMode::Combined {
                window.invoke_island_speed_mode_changed(IslandSpeedMode::Throughput.index() as i32);
                return Some(y);
            }
        }
        None
    }

    #[test]
    fn a_limit_ring_choice_redraws_the_island_at_once() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("limit-ring-redraw");
        let path = scratch.file("session_filters = []\n");
        let mut snapshot = snapshot_with(&[]);
        snapshot.rings = LimitRings {
            five_hour: Some(LimitRing {
                kind: magic_island_core::limits::LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 100.0,
            }),
            week: Some(LimitRing {
                kind: magic_island_core::limits::LimitKind::SevenDay,
                used_percent: 20.0,
                time_left_percent: 100.0,
            }),
            fuller: Some(LimitRing {
                kind: magic_island_core::limits::LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 100.0,
            }),
        };
        let (events, _received) = mpsc::channel();
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(Settings::default())),
            Some(path),
            events,
            Arc::new(Mutex::new(Some(snapshot))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.set_limit_ring(LimitRingMode::Both);
        assert!(island.get_ring_visible(), "Both did not show the ring slot");
        assert!(
            island.get_ring_has_inner(),
            "Both did not ask for the inner ring"
        );
        assert!(island.get_ring_known(), "Both hid the known five-hour side");
        panel.set_limit_ring(LimitRingMode::Off);
        assert!(
            !island.get_ring_visible(),
            "Off left the ring in the island"
        );
        panel.set_limit_ring(LimitRingMode::Week);
        assert!(island.get_ring_visible(), "Week hid the ring slot");
        assert!(
            !island.get_ring_has_inner(),
            "a single ring still draws the inner track"
        );
    }

    #[test]
    fn a_time_mark_choice_redraws_the_island_at_once() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("time-mark-redraw");
        let path = scratch.file("session_filters = []\n");
        let mut snapshot = snapshot_with(&[]);
        snapshot.rings = LimitRings {
            five_hour: Some(LimitRing {
                kind: magic_island_core::limits::LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 25.0,
            }),
            week: None,
            fuller: Some(LimitRing {
                kind: magic_island_core::limits::LimitKind::FiveHour,
                used_percent: 60.0,
                time_left_percent: 25.0,
            }),
        };
        let (events, _received) = mpsc::channel();
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(Settings::default())),
            Some(path),
            events,
            Arc::new(Mutex::new(Some(snapshot))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.set_time_mark(TimeMark::On);
        assert!(island.get_ring_mark_known(), "On hid the time mark");
        assert_eq!(island.get_ring_mark(), 25.0);
        panel.set_time_mark(TimeMark::Off);
        assert!(
            !island.get_ring_mark_known(),
            "Off left the time mark in the island"
        );
    }

    #[test]
    fn the_time_mark_control_starts_at_the_saved_choice_and_saves_each_click() {
        crate::test_platform::install();
        let scratch = Scratch::new("time-mark-segments");
        let path = scratch.file("session_filters = []\ntime_mark = \"off\"\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(
            window.get_time_mark(),
            TimeMark::Off.index() as i32,
            "the file says Off and the control starts elsewhere"
        );
        window.invoke_time_mark_changed(TimeMark::On.index() as i32);
        assert_eq!(panel.settings.borrow().time_mark, TimeMark::On);
        assert_eq!(
            panel.rings.switches.time_mark.load(Ordering::Relaxed),
            TimeMark::On.index()
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("time_mark = \"on\""), "{saved}");
        window.invoke_time_mark_changed(TimeMark::Off.index() as i32);
        assert_eq!(panel.settings.borrow().time_mark, TimeMark::Off);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("time_mark = \"off\""), "{saved}");
        assert!(
            events.try_recv().is_err(),
            "a render switch must not wake the data loop"
        );
    }

    #[test]
    fn an_island_speed_choice_redraws_the_open_island_at_once() {
        use magic_island_core::session::Provider;
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("speed-mode-island-redraw");
        let path = scratch.file("session_filters = []\n");
        let mut snapshot = snapshot_with(&[]);
        snapshot.collapsed = Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 2.0,
            count: 1,
        };
        snapshot.live_tokens_per_second = Some(240.0);
        snapshot.combined = Some(98.4);
        let (events, _received) = mpsc::channel();
        let chosen = Settings {
            show_speed: true,
            ..Settings::default()
        };
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(chosen.clone())),
            Some(path),
            events,
            Arc::new(Mutex::new(Some(snapshot))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &chosen,
                    SpeedWindowSwitches::from_settings(&chosen),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.set_island_speed_mode(IslandSpeedMode::Throughput);
        assert_eq!(island.get_speed().to_string(), "240 t/s");
        panel.set_island_speed_mode(IslandSpeedMode::Combined);
        assert_eq!(
            island.get_speed().to_string(),
            "98 t/s",
            "the open island kept the throughput number after the click chose Combined"
        );
    }

    #[test]
    fn a_settings_click_keeps_the_held_island_speed() {
        use magic_island_core::session::Provider;
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("held-speed-click");
        let path = scratch.file("session_filters = []\n");
        let mut measured = snapshot_with(&[]);
        measured.collapsed = Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 2.0,
            count: 1,
        };
        measured.live_tokens_per_second = Some(240.0);
        let (events, _received) = mpsc::channel();
        let latest = Arc::new(Mutex::new(Some(measured.clone())));
        let chosen = Settings {
            show_speed: true,
            island_speed_mode: IslandSpeedMode::Throughput,
            ..Settings::default()
        };
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(chosen.clone())),
            Some(path),
            events,
            latest.clone(),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &chosen,
                    SpeedWindowSwitches::from_settings(&chosen),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        let data_loop = panel.rings.switches.clone();
        panel
            .rings
            .odometers
            .show_collapsed(&island, &data_loop.collapsed(&measured));
        assert_eq!(island.get_speed().to_string(), "240 t/s");
        let mut gap = measured.clone();
        gap.live_tokens_per_second = None;
        assert_eq!(
            data_loop.collapsed(&gap).speed,
            "240 t/s",
            "the data loop itself lost the number while the running session went quiet"
        );
        panel
            .rings
            .odometers
            .show_collapsed(&island, &data_loop.collapsed(&gap));
        *latest.lock().expect("the latest snapshot") = Some(gap.clone());
        panel.set_limit_ring(LimitRingMode::Off);
        assert_eq!(
            island.get_speed().to_string(),
            "240 t/s",
            "clicking a ring setting blanked the number the island still holds"
        );
    }

    fn panel_now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-25T10:05:00Z")
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn opencode_answer(model: &str, id: &str, reported: f64) -> OpenCodeAnswer {
        OpenCodeAnswer {
            session_id: "s1".to_string(),
            message_id: id.to_string(),
            at: panel_now(),
            completed: Some(panel_now()),
            model: model.to_string(),
            usage: TokenUsage {
                output: 1_000_000,
                ..TokenUsage::default()
            },
            reported_cost: reported,
        }
    }

    fn island_snapshot(answers: &[OpenCodeAnswer], file: &Path) -> IslandSnapshot {
        let mut store = OpenCodeStore::default();
        for answer in answers {
            store.apply_answer(answer.clone());
        }
        let mut prices = PriceTable::embedded();
        prices.set_overrides(config::load_settings(Some(file)).settings.prices);
        build_snapshot(
            store.sessions(),
            &[],
            &prices,
            &[],
            panel_now(),
            &Utc,
            SpeedWindows::default(),
        )
    }

    fn within(cost: f64, expected: f64) -> bool {
        (cost - expected).abs() < 1e-6
    }

    fn panel_with(panel: &SettingsPanel, snapshot: IslandSnapshot) {
        *panel.latest.lock().unwrap() = Some(snapshot);
    }

    #[test]
    fn adding_a_model_with_only_zeros_writes_nothing_and_the_typed_price_is_saved() {
        let scratch = Scratch::new("add-zeros");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        let before = std::fs::read_to_string(&path).unwrap();
        panel.add_model("openrouter/x");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        let status = panel.status.borrow();
        assert_eq!(status.0, "Type the price for openrouter/x");
        assert!(status.1);
        drop(status);
        assert_eq!(events.try_iter().count(), 0);
        assert_eq!(
            panel
                .rows
                .borrow()
                .iter()
                .filter(|row| row.model == "openrouter/x")
                .count(),
            1
        );
        type_into(&panel, "openrouter/x", 0, "1.5");
        assert_eq!(prices_on_disk(&path)["openrouter/x"].input, 1.5);
        assert_eq!(panel.status.borrow().0, "✓ Saved");
        assert_eq!(events.try_iter().count(), 1);
    }

    #[test]
    fn adding_a_model_the_table_knows_saves_it_and_says_so() {
        let scratch = Scratch::new("add-known");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.add_model("claude-haiku-5-5");
        assert!(prices_on_disk(&path).contains_key("claude-haiku-5-5"));
        assert_eq!(panel.status.borrow().0, "✓ Saved");
    }

    #[test]
    fn adding_a_model_to_an_unwritable_file_keeps_the_error_in_view() {
        let scratch = Scratch::new("add-broken");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        std::fs::write(&path, "position = 5\n").unwrap();
        panel.add_model("claude-haiku-5-5");
        let status = panel.status.borrow();
        assert!(status.0.starts_with("Not saved"), "{}", status.0);
        assert!(!status.1);
    }

    #[test]
    fn a_model_added_by_hand_that_later_appears_in_opencode_data_is_priced_by_the_agent() {
        let scratch = Scratch::new("added-then-priced");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &[]);
        panel.rebuild();
        panel.add_model("gateway/new-model");
        assert_eq!(events.try_iter().count(), 0);
        let snapshot = island_snapshot(&[opencode_answer("gateway/new-model", "m1", 0.75)], &path);
        let today = snapshot.today_usd;
        panel_with(&panel, snapshot);
        panel.rebuild();
        let rows = panel.rows.borrow();
        let matching: Vec<_> = rows
            .iter()
            .filter(|row| row.model == "gateway/new-model")
            .collect();
        assert_eq!(matching.len(), 1);
        assert!(!matching[0].custom);
        assert!(
            within(today, 0.75),
            "an added model of all zeros beat OpenCode's 0.75: {today}"
        );
        assert_eq!(matching[0].builtin, PRICED_BY_AGENT);
    }

    #[test]
    fn a_model_the_agent_priced_with_my_price_is_not_labelled_priced_by_the_agent() {
        let scratch = Scratch::new("own-price-agent-priced");
        let path = scratch.file(
            "[prices.\"gateway/qwen3.8-flash-next\"]\ninput = 0.1\noutput = 0.2\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
        );
        let snapshot = island_snapshot(
            &[opencode_answer("gateway/qwen3.8-flash-next", "m1", 0.0)],
            &path,
        );
        assert!(
            snapshot.unpriced_models.is_empty(),
            "the snapshot drops a model that has my price"
        );
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel_with(&panel, snapshot);
        panel.rebuild();
        let rows = panel.rows.borrow();
        let row = rows
            .iter()
            .find(|row| row.model == "gateway/qwen3.8-flash-next")
            .expect("the row is present");
        assert_ne!(
            row.builtin, PRICED_BY_AGENT,
            "OpenCode reported no cost for this model, yet the row says the agent prices it"
        );
    }

    #[test]
    fn a_claude_model_missing_from_the_table_with_my_price_is_not_labelled_priced_by_the_agent() {
        let scratch = Scratch::new("claude-own-price");
        let path = scratch.file(
            "[prices.\"claude-mystery-9\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
        );
        let mut snapshot = island_snapshot(&[], &path);
        snapshot.models_seen.insert("claude-mystery-9".to_string());
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel_with(&panel, snapshot);
        panel.rebuild();
        let rows = panel.rows.borrow();
        let row = rows
            .iter()
            .find(|row| row.model == "claude-mystery-9")
            .expect("the row is present");
        assert_ne!(
            row.builtin, PRICED_BY_AGENT,
            "Claude Code never prices an answer"
        );
    }

    #[test]
    fn switching_off_my_price_of_a_model_opencode_did_not_price_shows_what_a_reopen_shows() {
        let own = "[prices.\"gateway/team-model\"]\ninput = 0.5\noutput = 1.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n";
        let scratch = Scratch::new("k5d-relabel-off");
        let path = scratch.file(own);
        let answers = [opencode_answer("gateway/team-model", "m1", 0.0)];

        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel_with(&panel, island_snapshot(&answers, &path));
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        panel.toggle(index as i32, false);
        let relabelled = panel.views.row_data(index).unwrap();
        let relabelled_row = panel.rows.borrow()[index].clone();

        let (reopened, _events) = started_island(&path, Some(path.clone()), &[]);
        panel_with(&reopened, island_snapshot(&answers, &path));
        reopened.rebuild();
        let reopened_index = row_of(&reopened, "gateway/team-model");
        let fresh = reopened.views.row_data(reopened_index).unwrap();
        let fresh_row = reopened.rows.borrow()[reopened_index].clone();
        eprintln!(
            "k5d relabel off: after the switch {:?} (unpriced {}), after a reopen {:?} (unpriced {})",
            relabelled.builtin, relabelled_row.unpriced, fresh.builtin, fresh_row.unpriced
        );
        assert_eq!(
            (relabelled.builtin.to_string(), relabelled_row.unpriced),
            (fresh.builtin.to_string(), fresh_row.unpriced),
            "OpenCode reported $0 for this model: switching My price off must read as unpriced, like the reopened window"
        );
    }

    #[test]
    fn switching_my_price_on_at_zero_for_an_agent_priced_model_saves_the_zero_price() {
        let scratch = Scratch::new("zero-own");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &[]);
        panel_with(
            &panel,
            island_snapshot(&[opencode_answer("gateway/team-model", "m1", 0.75)], &path),
        );
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        panel.toggle(index as i32, true);
        let on_disk = prices_on_disk(&path);
        assert!(
            on_disk.contains_key("gateway/team-model"),
            "My price switched on at $0 saved nothing: {}",
            std::fs::read_to_string(&path).unwrap()
        );
        assert_eq!(
            on_disk["gateway/team-model"],
            price(0.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(panel.status.borrow().0, "✓ Saved");
        assert_eq!(events.try_iter().count(), 1);
        panel.rebuild();
        assert!(
            panel.rows.borrow()[row_of(&panel, "gateway/team-model")].custom,
            "the switch is off after the window reopened"
        );
        let today =
            island_snapshot(&[opencode_answer("gateway/team-model", "m1", 0.75)], &path).today_usd;
        assert!(
            within(today, 0.0),
            "the island still counts the agent's price: {today}"
        );
    }

    #[test]
    fn switching_my_price_off_replaces_the_own_price_subtitle() {
        let scratch = Scratch::new("subtitle-off");
        let path = scratch.file(
            "[prices.\"gateway/team-model\"]\ninput = 0.5\noutput = 1.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
        );
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel_with(
            &panel,
            island_snapshot(&[opencode_answer("gateway/team-model", "m1", 0.0)], &path),
        );
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        assert!(
            panel
                .views
                .row_data(index)
                .unwrap()
                .builtin
                .starts_with("My price:"),
            "the row must start with the own price"
        );
        panel.toggle(index as i32, false);
        let after = panel.views.row_data(index).expect("the row is shown");
        assert!(
            !after.builtin.starts_with("My price"),
            "the switch is off and the price is removed from the file, yet the subtitle still reads {:?}",
            after.builtin
        );
        assert!(!after.custom);
        panel.toggle(index as i32, true);
        let back = panel.views.row_data(index).expect("the row is shown");
        assert_eq!(
            back.builtin.to_string(),
            "My price: $0.5 input · $1 output",
            "switching the price back on did not restore the own-price subtitle"
        );
    }

    #[test]
    fn a_refused_add_leaves_no_stale_status_for_the_next_add() {
        let scratch = Scratch::new("add-status");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel.rebuild();
        panel.add_model("gateway/a");
        panel.add_model("gateway/a");
        assert_eq!(panel.status.borrow().0, "gateway/a is already in the list");
        panel.add_model("gateway/b");
        assert_eq!(
            panel.status.borrow().0,
            "Type the price for gateway/b",
            "the new row gateway/b was added, but the status still talks about gateway/a"
        );
        assert!(panel.status.borrow().1);
    }

    #[test]
    fn an_added_row_switched_off_and_on_again_saves_the_zero_price() {
        let scratch = Scratch::new("add-toggle-zero");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        panel.rebuild();
        panel.add_model("openrouter/x");
        let index = row_of(&panel, "openrouter/x");
        panel.toggle(index as i32, false);
        assert!(!prices_on_disk(&path).contains_key("openrouter/x"));
        panel.toggle(index as i32, true);
        assert!(
            prices_on_disk(&path).contains_key("openrouter/x"),
            "My price is switched on at $0 and nothing was saved: {}",
            std::fs::read_to_string(&path).unwrap()
        );
    }

    #[test]
    fn only_a_model_the_logs_never_saw_can_be_removed() {
        let overrides = BTreeMap::from([
            ("mine".to_string(), price(1.0, 2.0, 0.0, 0.0, 0.0)),
            ("seen-mine".to_string(), price(2.0, 3.0, 0.0, 0.0, 0.0)),
        ]);
        let rows = price_rows(
            &seen(&["seen-mine", "seen-plain"]),
            &overrides,
            &PriceTable::embedded(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        let removable = |model: &str| {
            rows.iter()
                .find(|row| row.model == model)
                .unwrap_or_else(|| panic!("{model} has no row"))
                .removable
        };
        assert!(removable("mine"));
        assert!(!removable("seen-mine"), "a seen model has its own price");
        assert!(!removable("seen-plain"));
        let added = new_model_row("hand/x", &[], &PriceTable::embedded()).unwrap();
        assert!(added.removable);
    }

    #[test]
    fn removing_a_price_the_logs_never_saw_deletes_it_from_the_file() {
        let hand = "[prices.\"my-hand-model\"]\ninput = 1.5\noutput = 7.5\ncache_read = 0.2\ncache_write_5m = 2.5\ncache_write_1h = 4.0\n";
        let scratch = Scratch::new("remove-hand-price");
        let path = scratch.file(&format!("{OPUS_OWN}{hand}"));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        let index = row_of(&panel, "my-hand-model");
        assert!(
            panel.views.row_data(index).unwrap().removable,
            "the × is not shown on the row that only [prices] lists"
        );
        panel.remove_model(index as i32);
        assert!(
            !panel
                .rows
                .borrow()
                .iter()
                .any(|row| row.model == "my-hand-model"),
            "the row is still in the list"
        );
        assert_eq!(panel.views.row_count(), 1);
        assert_eq!(panel.status.borrow().0, "Removed my-hand-model");
        assert!(panel.status.borrow().1);
        panel.autosave();
        panel.pending.stop();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("my-hand-model"), "{text}");
        for line in [
            "input = 5.0",
            "output = 25.0",
            "cache_read = 0.5",
            "cache_write_5m = 6.25",
            "cache_write_1h = 10.0",
        ] {
            assert!(
                text.contains(line),
                "opus price was rewritten, missing {line}: {text}"
            );
        }
        assert_eq!(
            prices_on_disk(&path).keys().collect::<Vec<_>>(),
            vec!["claude-opus-5"]
        );
        let (reopened, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        reopened.rebuild();
        assert!(
            !reopened
                .rows
                .borrow()
                .iter()
                .any(|row| row.model == "my-hand-model"),
            "the removed model is listed again after reopening"
        );
    }

    #[test]
    fn removing_a_row_that_was_added_but_never_saved_writes_nothing() {
        let scratch = Scratch::new("remove-unsaved-add");
        let path = scratch.file("session_filters = []\n");
        let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.add_model("openrouter/x");
        let before = std::fs::read_to_string(&path).unwrap();
        let index = row_of(&panel, "openrouter/x");
        panel.remove_model(index as i32);
        assert_eq!(panel.status.borrow().0, "Removed openrouter/x");
        assert!(panel.status.borrow().1);
        panel.autosave();
        panel.pending.stop();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert_eq!(events.try_iter().count(), 0);
        assert!(
            !panel
                .rows
                .borrow()
                .iter()
                .any(|row| row.model == "openrouter/x"),
            "the added row is still in the list"
        );
        assert_eq!(panel.views.row_count(), 1);
    }

    #[test]
    fn removing_a_row_keeps_another_rows_half_typed_text_and_error() {
        let scratch = Scratch::new("remove-keeps-edit");
        let path = scratch.file(&format!(
            "{OPUS_OWN}[prices.\"my-hand-model\"]\ninput = 1.5\n"
        ));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        let opus = row_of(&panel, "claude-opus-5");
        panel.rows.borrow_mut()[opus].fields[0] = "abc".to_string();
        let hand = row_of(&panel, "my-hand-model");
        panel.remove_model(hand as i32);
        panel.autosave();
        panel.pending.stop();
        let opus = row_of(&panel, "claude-opus-5");
        assert_eq!(
            panel.rows.borrow()[opus].fields[0],
            "abc",
            "the half-typed text of the other row was lost"
        );
        assert_eq!(
            panel.views.row_data(opus).unwrap().error,
            "Input: not a number; the last valid price stays in use"
        );
        let on_disk = prices_on_disk(&path);
        assert!(!on_disk.contains_key("my-hand-model"));
        assert_eq!(on_disk["claude-opus-5"], price(5.0, 25.0, 0.5, 6.25, 10.0));
    }

    const OWNED_HAND: &str = "[prices.\"my-hand-model\"]\ninput = 1.5\noutput = 7.5\ncache_read = 0.2\ncache_write_5m = 2.5\ncache_write_1h = 4.0\n";

    fn settle(panel: &SettingsPanel) {
        panel.pending.stop();
        panel.autosave();
    }

    #[test]
    fn the_segmented_control_follows_the_choice_at_once() {
        crate::test_platform::install();
        let scratch = Scratch::new("segmented-follow");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(window.get_share_rings(), ShareRings::Money.index() as i32);
        window.invoke_share_rings_changed(0);
        assert_eq!(panel.rings.switches.rings.load(Ordering::Relaxed), 0);
        assert_eq!(
            Settings::from_toml(&std::fs::read_to_string(&path).unwrap())
                .unwrap()
                .share_rings,
            ShareRings::Off
        );
        assert_eq!(
            window.get_share_rings(),
            0,
            "the rings are Off and saved, but the control still highlights Money"
        );
    }

    #[test]
    fn each_segment_selects_its_mode_and_the_control_starts_at_the_saved_one() {
        crate::test_platform::install();
        let scratch = Scratch::new("segments-start-at-saved");
        let path = scratch.file("share_rings = \"off\"\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(
            window.get_share_rings(),
            0,
            "the file says Off and the control starts elsewhere"
        );
        for (index, mode, word) in [
            (1, ShareRings::Money, "money"),
            (2, ShareRings::Tokens, "tokens"),
            (0, ShareRings::Off, "off"),
        ] {
            window.invoke_share_rings_changed(index);
            assert_eq!(panel.settings.borrow().share_rings, mode, "segment {index}");
            assert_eq!(
                ShareRings::from_index(panel.rings.switches.rings.load(Ordering::Relaxed)),
                mode,
                "segment {index}"
            );
            assert_eq!(
                window.get_share_rings(),
                index,
                "segment {index} did not move the highlight"
            );
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(
                text.contains(&format!("share_rings = \"{word}\"")),
                "segment {index}: {text}"
            );
            assert_eq!(
                Settings::from_toml(&text).unwrap().share_rings,
                mode,
                "segment {index}"
            );
        }
    }

    #[test]
    fn the_period_control_offers_thirty_days_and_saves_that_choice() {
        crate::test_platform::install();
        let scratch = Scratch::new("period-thirty-days");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert_eq!(window.get_share_period(), SharePeriod::Week.index() as i32);
        assert_eq!(
            window
                .get_share_period_options()
                .iter()
                .map(|text| text.to_string())
                .collect::<Vec<String>>(),
            vec![
                "Today".to_string(),
                "Week".to_string(),
                "30 days".to_string()
            ]
        );
        window.invoke_share_period_changed(2);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("share_period = \"month\""), "{text}");
        assert_eq!(
            window.get_share_period(),
            2,
            "the period is on 30 days and saved, but the control still highlights Week"
        );
        assert_eq!(
            Settings::from_toml(&text).unwrap().share_period,
            SharePeriod::Month
        );
    }

    #[test]
    fn the_period_control_goes_dim_while_the_rings_are_off() {
        crate::test_platform::install();
        let scratch = Scratch::new("period-dimmed");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        assert!(
            !window.get_share_period_dimmed(),
            "Period starts dim although the rings are on"
        );
        window.invoke_share_rings_changed(0);
        assert!(
            window.get_share_period_dimmed(),
            "Period stays live while the rings are Off"
        );
        window.invoke_share_rings_changed(2);
        assert!(
            !window.get_share_period_dimmed(),
            "Period stayed dim after the rings came back"
        );
    }

    fn click(window: &SettingsWindow, x: f32, y: f32) {
        let position = slint::LogicalPosition::new(x, y);
        window
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        window.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        window
            .window()
            .dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
        window.window().dispatch_event(WindowEvent::PointerExited);
    }

    fn segment_x(x: f32, width: f32, segments: f32, index: f32) -> f32 {
        x + width * (index + 0.5) / segments
    }

    fn period_segment_x(window: &SettingsWindow, index: f32) -> f32 {
        segment_x(
            window.get_period_control_x(),
            window.get_period_control_width(),
            SharePeriod::ALL.len() as f32,
            index,
        )
    }

    fn outer_segment_x(window: &SettingsWindow, index: f32) -> f32 {
        segment_x(
            window.get_outer_control_x(),
            window.get_outer_control_width(),
            OuterRing::ALL.len() as f32,
            index,
        )
    }

    fn speed_mode_segment_x(window: &SettingsWindow, index: f32) -> f32 {
        segment_x(
            window.get_speed_mode_control_x(),
            window.get_speed_mode_control_width(),
            IslandSpeedMode::ALL.len() as f32,
            index,
        )
    }

    fn island_window_segment_x(window: &SettingsWindow, index: f32) -> f32 {
        segment_x(
            window.get_island_window_control_x(),
            window.get_island_window_control_width(),
            SpeedWindow::ALL.len() as f32,
            index,
        )
    }

    fn period_row_y(window: &SettingsWindow, panel: &SettingsPanel) -> Option<f32> {
        let x = period_segment_x(window, 2.0);
        for step in 0..320 {
            let y = 80.0 + step as f32 * 2.0;
            click(window, x, y);
            if panel.settings.borrow().share_rings != ShareRings::Money {
                window.invoke_share_rings_changed(ShareRings::Money.index() as i32);
            }
            if panel.settings.borrow().share_period == SharePeriod::Month {
                return Some(y);
            }
        }
        None
    }

    #[test]
    fn the_controls_start_at_the_values_an_old_file_migrates_to() {
        crate::test_platform::install();
        for (text, rings, period, dimmed) in [
            ("share_rings = \"today\"\n", 1, 0, false),
            ("share_rings = \"month\"\n", 1, 2, false),
            ("share_rings = \"off\"\n", 0, 1, true),
            (
                "share_rings = \"off\"\nshare_period = \"month\"\n",
                0,
                2,
                true,
            ),
            (
                "share_rings = \"tokens\"\nshare_period = \"today\"\n",
                2,
                0,
                false,
            ),
            (
                "share_rings = \"week\"\nshare_period = \"today\"\n",
                1,
                0,
                false,
            ),
            ("", 1, 1, false),
        ] {
            let scratch = Scratch::new("k9-start");
            let path = scratch.file(text);
            let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
            let window = SettingsWindow::new().expect("settings window on the software platform");
            panel.attach(&window);
            assert_eq!(
                (
                    window.get_share_rings(),
                    window.get_share_period(),
                    window.get_share_period_dimmed()
                ),
                (rings, period, dimmed),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_click_on_the_dimmed_period_control_changes_nothing() {
        crate::test_platform::install();
        let scratch = Scratch::new("k9-period-click");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        crate::test_platform::render_last_window(720, 700);
        let y = period_row_y(&window, &panel).expect("a click reaches the Period control");
        click(&window, period_segment_x(&window, 0.0), y);
        let live = panel.settings.borrow().share_period;
        window.invoke_share_rings_changed(ShareRings::Off.index() as i32);
        window.invoke_share_period_changed(SharePeriod::Month.index() as i32);
        let before_off = std::fs::read_to_string(&path).unwrap();
        crate::test_platform::render_last_window(720, 700);
        click(&window, period_segment_x(&window, 0.0), y);
        let dimmed = panel.settings.borrow().share_period;
        let after_off = std::fs::read_to_string(&path).unwrap();
        assert_eq!(live, SharePeriod::Today, "the control click did not land");
        assert_eq!(dimmed, SharePeriod::Month, "a dimmed Period took a click");
        assert_eq!(before_off, after_off, "a click on the dimmed control saved");
    }

    fn outer_row_y(window: &SettingsWindow, panel: &SettingsPanel) -> Option<f32> {
        let x = outer_segment_x(window, 1.0);
        for step in 0..200 {
            let y = 40.0 + step as f32 * 2.0;
            click(window, x, y);
            if panel.settings.borrow().limit_ring != LimitRingMode::Both {
                window.invoke_limit_ring_changed(LimitRingMode::Both.index() as i32);
            }
            if panel.settings.borrow().outer_ring == OuterRing::Week {
                return Some(y);
            }
        }
        None
    }

    #[test]
    fn a_click_on_the_dimmed_outer_ring_control_changes_nothing() {
        crate::test_platform::install();
        let scratch = Scratch::new("k10-outer-click");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        crate::test_platform::render_last_window(720, 640);
        let y = outer_row_y(&window, &panel).expect("a click reaches the Outer ring control");
        click(&window, outer_segment_x(&window, 0.0), y);
        let live = panel.settings.borrow().outer_ring;
        window.invoke_outer_ring_changed(OuterRing::Week.index() as i32);
        window.invoke_limit_ring_changed(LimitRingMode::Fuller.index() as i32);
        let before = std::fs::read_to_string(&path).unwrap();
        crate::test_platform::render_last_window(720, 640);
        click(&window, outer_segment_x(&window, 0.0), y);
        let dimmed = panel.settings.borrow().outer_ring;
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(live, OuterRing::FiveHour, "the live click did not land");
        assert_eq!(dimmed, OuterRing::Week, "a dimmed Outer ring took a click");
        assert_eq!(before, after, "a click on the dimmed control saved");
    }

    fn island_window_row_y(window: &SettingsWindow, panel: &SettingsPanel) -> Option<f32> {
        let x = island_window_segment_x(window, 5.0);
        for step in 0..240 {
            let y = 40.0 + step as f32 * 2.0;
            click(window, x, y);
            keep_island_window_live(window, panel);
            if panel.rings.switches.speed.island() == SpeedWindow::M5 {
                return Some(y);
            }
        }
        None
    }

    fn keep_island_window_live(window: &SettingsWindow, panel: &SettingsPanel) {
        if panel.settings.borrow().island_speed_mode == IslandSpeedMode::Combined {
            window.invoke_island_speed_mode_changed(IslandSpeedMode::Throughput.index() as i32);
        }
        if !panel.settings.borrow().show_speed {
            window.invoke_show_speed_changed(1);
        }
    }

    fn island_window_row_y_at(
        window: &SettingsWindow,
        panel: &SettingsPanel,
        x: f32,
    ) -> Option<f32> {
        for step in 0..240 {
            let y = 40.0 + step as f32 * 2.0;
            click(window, x, y);
            keep_island_window_live(window, panel);
            if panel.rings.switches.speed.island() == SpeedWindow::M5 {
                return Some(y);
            }
        }
        None
    }

    fn window_options(list: slint::ModelRc<slint::SharedString>) -> Vec<String> {
        list.iter().map(|text| text.to_string()).collect()
    }

    #[test]
    fn the_speed_window_controls_offer_the_five_second_choice_first() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows-options");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        let expected = vec!["5 s", "15 s", "30 s", "60 s", "2 m", "5 m"];
        assert_eq!(window_options(window.get_island_window_options()), expected);
        assert_eq!(window_options(window.get_row_window_options()), expected);
    }

    #[test]
    fn the_island_window_row_fits_the_minimum_width_and_a_click_on_the_five_second_segment_saves_5s()
     {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows-5s-click");
        let path = scratch.file("show_speed = true\nsession_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        crate::test_platform::render_last_window(560, 620);
        let y = island_window_row_y_at(&window, &panel, island_window_segment_x(&window, 5.0))
            .expect(
                "the last segment of the Island window control is clickable at the minimum width",
            );
        click(&window, island_window_segment_x(&window, 0.0), y);
        let chosen = panel
            .settings
            .borrow()
            .island_speed_window
            .word()
            .to_string();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            chosen, "5s",
            "the first segment of the Island window control is not 5 s"
        );
        assert!(
            saved.contains("island_speed_window = \"5s\""),
            "the click did not save the 5 s window: {saved}"
        );
    }

    #[test]
    fn a_click_on_a_dimmed_speed_window_control_changes_nothing() {
        crate::test_platform::install();
        let scratch = Scratch::new("speed-windows-click");
        let path = scratch.file("show_speed = true\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        crate::test_platform::render_last_window(720, 640);
        let y = island_window_row_y(&window, &panel)
            .expect("a click reaches the Island window control");
        click(&window, island_window_segment_x(&window, 0.0), y);
        let landed = panel.settings.borrow().island_speed_window;
        assert_ne!(landed, SpeedWindow::M5, "the live click did not land");
        window.invoke_show_speed_changed(0);
        let before = std::fs::read_to_string(&path).unwrap();
        crate::test_platform::render_last_window(720, 640);
        click(&window, island_window_segment_x(&window, 0.0), y);
        let dimmed = panel.settings.borrow().island_speed_window;
        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            dimmed, landed,
            "a dimmed Island window control took a click"
        );
        assert_eq!(before, after, "a click on the dimmed control saved");
    }

    #[test]
    fn the_outer_ring_choice_swaps_the_island_at_once() {
        use magic_island_core::limits::LimitKind;
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("k10-outer-redraw");
        let path = scratch.file("session_filters = []\n");
        let mut snapshot = snapshot_with(&[]);
        snapshot.rings = LimitRings {
            five_hour: Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 96.0,
                time_left_percent: 100.0,
            }),
            week: Some(LimitRing {
                kind: LimitKind::SevenDay,
                used_percent: 30.0,
                time_left_percent: 100.0,
            }),
            fuller: Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 96.0,
                time_left_percent: 100.0,
            }),
        };
        let (events, _received) = mpsc::channel();
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(Settings::default())),
            Some(path),
            events,
            Arc::new(Mutex::new(Some(snapshot))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.set_limit_ring(LimitRingMode::Both);
        let five_outside = (island.get_ring_left(), island.get_ring_tone());
        panel.set_outer_ring(OuterRing::Week);
        let week_outside = (
            island.get_ring_left(),
            island.get_ring_tone(),
            island.get_ring_inner_left(),
            island.get_ring_inner_tone(),
        );
        assert_eq!(five_outside, (4.0, 2));
        assert_eq!(week_outside, (70.0, 0, 4.0, 2));
    }

    #[test]
    fn the_speed_control_starts_at_the_saved_choice() {
        crate::test_platform::install();
        for (text, chosen) in [
            ("", 0),
            ("show_speed = true\n", 1),
            ("show_speed = \"on\"\n", 0),
        ] {
            let scratch = Scratch::new("k10-speed-start");
            let path = scratch.file(text);
            let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
            let window = SettingsWindow::new().expect("settings window on the software platform");
            panel.attach(&window);
            assert_eq!(window.get_show_speed(), chosen, "{text:?}");
        }
    }

    #[test]
    fn a_speed_choice_reaches_the_island_the_rows_and_the_file_at_once() {
        use magic_island_core::island::SessionRow;
        use magic_island_core::session::Provider;
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("k10-speed-redraw");
        let path = scratch.file("session_filters = []\n");
        let mut snapshot = snapshot_with(&[]);
        snapshot.collapsed = Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 2.0,
            count: 1,
        };
        snapshot.live_tokens_per_second = Some(240.0);
        snapshot.rows = vec![SessionRow {
            id: "magic-island".to_string(),
            provider: Provider::Claude,
            name: "magic-island".to_string(),
            model: "qwen3.8-flash-next".to_string(),
            cost_usd: 2.0,
            tokens_per_second: Some(240.0),
            running_since: Some(fixed_clock()()),
            last_activity: Some(fixed_clock()()),
            children: Vec::new(),
        }];
        let (events, _received) = mpsc::channel();
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(Settings::default())),
            Some(path.clone()),
            events,
            Arc::new(Mutex::new(Some(snapshot))),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        window.invoke_show_speed_changed(1);
        assert!(panel.settings.borrow().show_speed);
        assert!(panel.rings.switches.speed.shown());
        assert_eq!(island.get_speed().to_string(), "240 t/s");
        assert_eq!(
            island.get_rows().row_data(0).unwrap().speed.to_string(),
            "240 t/s"
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("show_speed = true"), "{saved}");
        assert!(saved.contains("session_filters = []"), "{saved}");
        window.invoke_show_speed_changed(0);
        assert_eq!(island.get_speed().to_string(), "");
        assert_eq!(island.get_rows().row_data(0).unwrap().speed.to_string(), "");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("show_speed = false"), "{saved}");
        assert_eq!(saved.matches("show_speed").count(), 1, "{saved}");
    }

    #[test]
    fn a_rings_choice_redraws_the_open_panel_at_once() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let scratch = Scratch::new("rings-redraw");
        let path = scratch.file("session_filters = []\n");
        let mut snapshot = snapshot_with(&[]);
        snapshot.week_usd = 5.0;
        snapshot.week_models = vec![magic_island_core::island::Share {
            label: "opus".to_string(),
            usd: 5.0,
            tokens: 0,
        }];
        snapshot.week_agents = vec![magic_island_core::island::Share {
            label: "Claude".to_string(),
            usd: 5.0,
            tokens: 0,
        }];
        let latest = Arc::new(Mutex::new(Some(snapshot)));
        let (events, _received) = mpsc::channel();
        let panel = SettingsPanel::new(
            island.as_weak(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(Settings::default())),
            Some(path),
            events,
            latest.clone(),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.set_share_rings(ShareRings::Money);
        assert!(island.get_shares_visible());
        panel.set_share_rings(ShareRings::Off);
        assert!(
            !island.get_shares_visible(),
            "Off did not hide the open panel's rings"
        );
        panel.set_share_rings(ShareRings::Money);
        panel.set_share_period(SharePeriod::Month);
        assert!(
            !island.get_shares_visible(),
            "a month the ledger has not filled must not draw rings"
        );
        {
            let mut held = latest.lock().expect("the latest snapshot");
            let month = held.as_mut().expect("a snapshot to fill the month of");
            month.month_usd = Some(7.0);
            month.month_models = vec![magic_island_core::island::Share {
                label: "opus".to_string(),
                usd: 7.0,
                tokens: 0,
            }];
            month.month_agents = vec![magic_island_core::island::Share {
                label: "Claude".to_string(),
                usd: 7.0,
                tokens: 0,
            }];
        }
        panel.set_share_period(SharePeriod::Month);
        assert!(
            island.get_shares_visible(),
            "a filled month must draw rings on the open panel"
        );
        assert_eq!(
            island
                .get_agent_legend()
                .row_data(0)
                .expect("an agent legend row")
                .label
                .to_string(),
            "Claude"
        );
        assert_eq!(panel.status.borrow().0, "✓ Saved");
    }

    #[test]
    fn a_removal_and_add_of_the_same_model_before_the_save_writes_no_all_zero_price() {
        let scratch = Scratch::new("remove-add-before-save");
        let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.remove_model(row_of(&panel, "my-hand-model") as i32);
        panel.add_model("my-hand-model");
        panel.pending.stop();
        assert!(
            !prices_on_disk(&path).contains_key("my-hand-model"),
            "remove + Add wrote {:?}",
            prices_on_disk(&path).get("my-hand-model")
        );
        assert_eq!(
            panel.status.borrow().0,
            "Type the price for my-hand-model",
            "the re-added row reads differently than it does after a save"
        );
    }

    #[test]
    fn a_removal_and_add_of_the_same_model_after_the_save_writes_nothing() {
        let scratch = Scratch::new("remove-add-after-save");
        let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.remove_model(row_of(&panel, "my-hand-model") as i32);
        settle(&panel);
        panel.add_model("my-hand-model");
        panel.pending.stop();
        assert!(!prices_on_disk(&path).contains_key("my-hand-model"));
        assert_eq!(panel.status.borrow().0, "Type the price for my-hand-model");
    }

    #[test]
    fn no_own_price_row_shows_a_removal_before_the_first_snapshot() {
        let scratch = Scratch::new("no-snapshot-removal");
        let path = scratch.file(OPUS_OWN);
        let loaded = config::load_settings(Some(&path));
        let (events, _received) = mpsc::channel();
        let panel = SettingsPanel::new(
            slint::Weak::default(),
            Rc::new(Cell::new(None)),
            Rc::new(RefCell::new(loaded.settings)),
            Some(path),
            events,
            Arc::new(Mutex::new(None)),
            ShareRingsHandle {
                switches: bridge::DisplaySwitches::from_settings(
                    &Settings {
                        share_rings: ShareRings::Money,
                        share_period: SharePeriod::Week,
                        limit_ring: LimitRingMode::Both,
                        outer_ring: OuterRing::FiveHour,
                        time_mark: TimeMark::On,
                        ..Settings::default()
                    },
                    SpeedWindowSwitches::default(),
                ),
                clock: fixed_clock(),
                odometers: Rc::new(bridge::IslandOdometers::default()),
            },
        );
        panel.rebuild();
        assert!(
            !panel.rows.borrow()[row_of(&panel, "claude-opus-5")].removable,
            "with no snapshot yet every own price shows a ×, including the model in use"
        );
    }

    #[test]
    fn flushing_the_pending_save_writes_the_removal_before_quit() {
        let scratch = Scratch::new("flush-on-quit");
        let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.remove_model(row_of(&panel, "my-hand-model") as i32);
        assert!(panel.pending.running());
        assert!(prices_on_disk(&path).contains_key("my-hand-model"));
        panel.flush_pending();
        assert!(!panel.pending.running());
        assert!(!prices_on_disk(&path).contains_key("my-hand-model"));
    }

    #[test]
    fn a_removal_is_saved_by_the_timer_without_the_window() {
        crate::test_platform::install();
        slint::platform::update_timers_and_animations();
        let scratch = Scratch::new("removal-timer");
        let path = scratch.file(&format!("{OPUS_OWN}{OWNED_HAND}"));
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.remove_model(row_of(&panel, "my-hand-model") as i32);
        assert!(panel.pending.running());
        assert!(prices_on_disk(&path).contains_key("my-hand-model"));
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(200));
        slint::platform::update_timers_and_animations();
        assert!(!prices_on_disk(&path).contains_key("my-hand-model"));
    }

    #[test]
    fn a_remove_and_add_while_the_file_is_broken_never_writes_an_all_zero_price() {
        let scratch = Scratch::new("readd-broken");
        let good = format!(
            "{OPUS_OWN}[prices.\"my-hand-model\"]\ninput = 1.5\noutput = 7.5\ncache_read = 0.2\ncache_write_5m = 2.5\ncache_write_1h = 4.0\n"
        );
        let path = scratch.file(&good);
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
        panel.rebuild();
        panel.remove_model(row_of(&panel, "my-hand-model") as i32);
        std::fs::write(&path, "this = = is not toml\n").unwrap();
        panel.add_model("my-hand-model");
        panel.pending.stop();
        std::fs::write(&path, &good).unwrap();
        let opus = row_of(&panel, "claude-opus-5");
        panel.edit(opus as i32, 0, "6".to_string());
        panel.pending.stop();
        panel.autosave();
        let on_disk = prices_on_disk(&path);
        assert_ne!(
            on_disk.get("my-hand-model"),
            Some(&ModelPrice {
                input: 0.0,
                output: 0.0,
                cache_read: 0.0,
                cache_write_5m: 0.0,
                cache_write_1h: 0.0,
                long_context: None,
            }),
            "a remove + Add made while the file was broken wrote an all-zero own price once it was fixed"
        );
    }

    fn pointer_cursor() -> MouseCursorInner {
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
    }

    fn arrow_cursor() -> MouseCursorInner {
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Default)
    }

    #[test]
    fn an_active_segment_shows_the_pointer_and_a_dimmed_one_the_arrow() {
        crate::test_platform::install();
        let window = SettingsWindow::new().expect("settings window on the software platform");
        assert_eq!(window.get_period_segment_cursor(), pointer_cursor());
        window.set_share_period_dimmed(true);
        assert_eq!(window.get_period_segment_cursor(), arrow_cursor());
    }

    #[test]
    fn the_add_action_shows_the_pointer_cursor() {
        crate::test_platform::install();
        let window = SettingsWindow::new().expect("settings window on the software platform");
        assert_eq!(window.get_add_cursor(), pointer_cursor());
    }

    #[test]
    fn the_reset_action_shows_the_pointer_cursor() {
        crate::test_platform::install();
        let window = SettingsWindow::new().expect("settings window on the software platform");
        assert_eq!(window.get_reset_cursor(), pointer_cursor());
    }

    #[test]
    fn switching_the_tier_on_collects_the_tier_with_the_typed_values() {
        let mut row = row_with("gateway/x", true, ["1"; FIELDS]);
        row.long_context = true;
        row.tier_threshold = "150000".to_string();
        row.tier_fields = ["3", "9", "0.3", "3.75", "6"].map(String::from);
        let collected = collect_changes(&[row], &BTreeMap::new());
        let saved = collected.changes["gateway/x"]
            .as_ref()
            .expect("a tier must reach the saved price");
        let tier = saved.long_context.as_deref().expect("the collected tier");
        assert_eq!(tier.above_prompt_tokens, 150_000);
        assert_eq!(tier.price, price(3.0, 9.0, 0.3, 3.75, 6.0));
        assert_eq!(collected.errors, vec![String::new()]);
    }

    #[test]
    fn touching_a_row_without_changing_the_tier_produces_no_change() {
        let stored = ModelPrice {
            long_context: Some(Box::new(Tier {
                above_prompt_tokens: 200_000,
                price: price(0.05, 0.1, 0.025, 0.0625, 0.2),
            })),
            ..price(1.0, 2.0, 0.25, 0.5, 1.0)
        };
        let base = BTreeMap::from([("gateway/x".to_string(), stored)]);
        let mut row = row_with("gateway/x", true, ["1", "2", "0.25", "0.5", "1"]);
        row.long_context = true;
        row.tier_threshold = "200000".to_string();
        row.tier_fields = ["0.05", "0.1", "0.025", "0.0625", "0.2"].map(String::from);
        let collected = collect_changes(&[row], &base);
        assert!(
            collected.changes.is_empty(),
            "untouched tier text was rewritten: {:?}",
            collected.changes
        );
    }

    #[test]
    fn switching_the_tier_off_collects_a_price_without_the_tier() {
        let stored = ModelPrice {
            long_context: Some(Box::new(Tier {
                above_prompt_tokens: 200_000,
                price: price(3.0, 9.0, 0.3, 3.75, 6.0),
            })),
            ..price(1.0, 2.0, 0.25, 0.5, 1.0)
        };
        let base = BTreeMap::from([("gateway/x".to_string(), stored)]);
        let mut row = row_with("gateway/x", true, ["1", "2", "0.25", "0.5", "1"]);
        row.long_context = false;
        let collected = collect_changes(&[row], &base);
        let saved = collected.changes["gateway/x"]
            .as_ref()
            .expect("switching the tier off must be a change");
        assert!(
            saved.long_context.is_none(),
            "the tier survived the switch-off"
        );
    }

    #[test]
    fn an_added_all_zero_row_with_the_tier_on_is_still_saved() {
        let mut row = row_with("gateway/x", true, ["0"; FIELDS]);
        row.added = true;
        row.long_context = true;
        let collected = collect_changes(&[row], &BTreeMap::new());
        assert!(
            collected.changes.contains_key("gateway/x"),
            "a switched-on tier on an otherwise empty new row was dropped"
        );
    }

    #[test]
    fn a_bad_tier_threshold_names_the_threshold_and_keeps_the_last_valid_price() {
        let base = BTreeMap::from([("gateway/x".to_string(), price(1.0, 2.0, 0.25, 0.5, 1.0))]);
        let mut row = row_with("gateway/x", true, ["1", "2", "0.25", "0.5", "1"]);
        row.long_context = true;
        row.tier_threshold = "lots".to_string();
        let collected = collect_changes(&[row], &base);
        assert!(collected.changes.is_empty());
        assert_eq!(
            collected.errors,
            vec![
                "Long context threshold: not a whole number; the last valid price stays in use"
                    .to_string()
            ]
        );
    }

    #[test]
    fn switching_long_context_on_saves_the_tier_with_the_default_threshold() {
        let scratch = Scratch::new("tier-on");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        panel.toggle(index as i32, true);
        panel.tier_toggle(index as i32, true);
        let saved = prices_on_disk(&path);
        let tier = saved["gateway/team-model"]
            .long_context
            .as_deref()
            .expect("the tier is on disk");
        assert_eq!(tier.above_prompt_tokens, DEFAULT_TIER_THRESHOLD);
        assert_eq!(tier.price, price(0.0, 0.0, 0.0, 0.0, 0.0));
        assert!(panel.views.row_data(index).unwrap().long_context);
    }

    #[test]
    fn editing_the_tier_fields_saves_the_typed_threshold_and_prices() {
        let scratch = Scratch::new("tier-fields");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        panel.toggle(index as i32, true);
        panel.tier_toggle(index as i32, true);
        panel.tier_edit(index as i32, 0, "150000".to_string());
        panel.tier_edit(index as i32, 1, "3".to_string());
        panel.tier_edit(index as i32, 5, "6".to_string());
        panel.pending.stop();
        panel.autosave();
        let saved = prices_on_disk(&path);
        let tier = saved["gateway/team-model"]
            .long_context
            .as_deref()
            .expect("the typed tier is on disk");
        assert_eq!(tier.above_prompt_tokens, 150_000);
        assert_eq!(tier.price.input, 3.0);
        assert_eq!(tier.price.cache_write_1h, 6.0);
        assert_eq!(panel.status.borrow().0, "✓ Saved");
    }

    #[test]
    fn switching_long_context_off_removes_the_tier_from_the_file() {
        let scratch = Scratch::new("tier-off");
        let path = scratch.file(
            "[prices.\"gateway/team-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n\n[prices.\"gateway/team-model\".long_context]\nabove_prompt_tokens = 200000\ninput = 3.0\noutput = 9.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
        );
        let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        assert!(panel.rows.borrow()[index].long_context);
        panel.tier_toggle(index as i32, false);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("long_context"),
            "the tier table survived the switch-off: {text}"
        );
        assert_eq!(
            prices_on_disk(&path)["gateway/team-model"],
            price(1.0, 2.0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn touching_the_read_only_built_in_tier_of_an_untouched_row_saves_nothing() {
        let scratch = Scratch::new("tier-readonly");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-haiku-5-5"]);
        panel.rebuild();
        let index = row_of(&panel, "claude-haiku-5-5");
        panel.tier_edit(index as i32, 1, "9".to_string());
        panel.tier_toggle(index as i32, false);
        panel.pending.stop();
        panel.autosave();
        assert!(
            prices_on_disk(&path).is_empty(),
            "a row whose My price is off saved a price: {}",
            std::fs::read_to_string(&path).unwrap()
        );
    }

    #[test]
    fn the_window_tier_callbacks_reach_the_panel_and_the_view() {
        crate::test_platform::install();
        let scratch = Scratch::new("tier-window");
        let path = scratch.file("session_filters = []\n");
        let (panel, _events) = started_island(&path, Some(path.clone()), &["gateway/team-model"]);
        let window = SettingsWindow::new().expect("settings window on the software platform");
        panel.attach(&window);
        panel.rebuild();
        let index = row_of(&panel, "gateway/team-model");
        window.invoke_custom_toggled(index as i32, true);
        window.invoke_tier_toggled(index as i32, true);
        window.invoke_tier_field_edited(index as i32, 0, "150000".into());
        panel.flush_pending();
        assert!(panel.views.row_data(index).unwrap().long_context);
        let saved = prices_on_disk(&path);
        let tier = saved["gateway/team-model"]
            .long_context
            .as_deref()
            .expect("the callback-typed tier is on disk");
        assert_eq!(tier.above_prompt_tokens, 150_000);
    }
}
