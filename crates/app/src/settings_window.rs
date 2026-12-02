use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak as RcWeak};
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_island_core::island::IslandSnapshot;
use agent_island_core::pricing::{
    ModelPrice, PriceInputError, PriceLookup, PriceSource, PriceTable, format_price,
    parse_price_input,
};
use agent_island_core::settings::{Position, Settings};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::NORMAL_WINDOW;
use crate::config;
use crate::data::DataEvent;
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

#[derive(Clone, Debug, PartialEq)]
pub struct PriceRow {
    pub model: String,
    pub builtin: String,
    pub unpriced: bool,
    pub custom: bool,
    pub fields: [String; FIELDS],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collected {
    pub overrides: BTreeMap<String, ModelPrice>,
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

fn builtin_text(table: &PriceTable, model: &str, lookup: &PriceLookup) -> String {
    match lookup {
        PriceLookup::Free => "Free".to_string(),
        PriceLookup::Unknown => "Not in the built-in table, counted as $0".to_string(),
        PriceLookup::Priced { price, source } => {
            let rates = format!(
                "${} input · ${} output",
                format_price(price.input),
                format_price(price.output)
            );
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

pub fn price_rows(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, ModelPrice>,
    table: &PriceTable,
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
            let builtin_fields = match lookup {
                PriceLookup::Priced { price, .. } => price_texts(&price),
                _ => ["0"; FIELDS].map(str::to_string),
            };
            let own = overrides.get(model);
            PriceRow {
                model: model.clone(),
                builtin: builtin_text(table, model, &lookup),
                unpriced: matches!(lookup, PriceLookup::Unknown),
                custom: own.is_some(),
                fields: own.map(price_texts).unwrap_or(builtin_fields),
            }
        })
        .collect();
    rows.sort_by_key(|row| !row.unpriced);
    rows
}

fn field_message(field: usize, error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative => format!("{}: negative", FIELD_NAMES[field]),
        PriceInputError::NotANumber => format!("{}: not a number", FIELD_NAMES[field]),
    }
}

fn parse_row(fields: &[String; FIELDS]) -> Result<ModelPrice, String> {
    let mut values = [0.0; FIELDS];
    for (field, text) in fields.iter().enumerate() {
        values[field] = parse_price_input(text).map_err(|error| field_message(field, error))?;
    }
    Ok(ModelPrice {
        input: values[0],
        output: values[1],
        cache_read: values[2],
        cache_write_5m: values[3],
        cache_write_1h: values[4],
    })
}

pub fn collect_overrides(rows: &[PriceRow], saved: &BTreeMap<String, ModelPrice>) -> Collected {
    let mut overrides = BTreeMap::new();
    let mut errors = Vec::new();
    for row in rows {
        if !row.custom {
            errors.push(String::new());
            continue;
        }
        match parse_row(&row.fields) {
            Ok(price) => {
                overrides.insert(row.model.clone(), price);
                errors.push(String::new());
            }
            Err(message) => {
                if let Some(price) = saved.get(&row.model) {
                    overrides.insert(row.model.clone(), *price);
                }
                errors.push(format!("{message}; the last valid price stays in use"));
            }
        }
    }
    Collected { overrides, errors }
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
    }
}

pub struct SettingsPanel {
    island: Weak<IslandWindow>,
    placed: Rc<Cell<Option<Placed>>>,
    settings: Rc<RefCell<Settings>>,
    save_to: Option<PathBuf>,
    data_events: Sender<DataEvent>,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
    window: RefCell<Option<Weak<SettingsWindow>>>,
    rows: RefCell<Vec<PriceRow>>,
    errors: RefCell<Vec<String>>,
    views: Rc<VecModel<PriceRowView>>,
    pending: Timer,
    me: RefCell<RcWeak<SettingsPanel>>,
}

impl SettingsPanel {
    pub fn new(
        island: Weak<IslandWindow>,
        placed: Rc<Cell<Option<Placed>>>,
        settings: Rc<RefCell<Settings>>,
        save_to: Option<PathBuf>,
        data_events: Sender<DataEvent>,
        latest: Arc<Mutex<Option<IslandSnapshot>>>,
    ) -> Rc<SettingsPanel> {
        let panel = Rc::new(SettingsPanel {
            island,
            placed,
            settings,
            save_to,
            data_events,
            latest,
            window: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            errors: RefCell::new(Vec::new()),
            views: Rc::new(VecModel::default()),
            pending: Timer::default(),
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
        self.pending.stop();
        self.rebuild();
        self.set_status("", true);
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
        let for_position = Rc::clone(self);
        window.on_reset_position(move || {
            for_position.reset_position();
        });
    }

    fn shown(&self) -> Option<SettingsWindow> {
        self.window.borrow().as_ref().and_then(Weak::upgrade)
    }

    fn set_status(&self, text: &str, ok: bool) {
        if let Some(window) = self.shown() {
            window.set_status(SharedString::from(text));
            window.set_status_ok(ok);
        }
    }

    fn models_from_latest(&self) -> BTreeSet<String> {
        self.latest
            .lock()
            .ok()
            .and_then(|snapshot| {
                snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.models_seen.clone())
            })
            .unwrap_or_default()
    }

    fn rebuild(&self) {
        let rows = price_rows(
            &self.models_from_latest(),
            &self.settings.borrow().prices,
            &PriceTable::embedded(),
        );
        let views: Vec<PriceRowView> = rows.iter().map(|row| row_view(row, "")).collect();
        *self.errors.borrow_mut() = vec![String::new(); rows.len()];
        *self.rows.borrow_mut() = rows;
        self.views.set_vec(views);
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

    fn edit(&self, row: i32, field: i32, text: String) {
        let (Ok(row), Ok(field)) = (usize::try_from(row), usize::try_from(field)) else {
            return;
        };
        if let Some(value) = self
            .rows
            .borrow_mut()
            .get_mut(row)
            .and_then(|target| target.fields.get_mut(field))
        {
            *value = text;
        }
        let me = self.me.borrow().clone();
        self.pending
            .start(TimerMode::SingleShot, SAVE_AFTER, move || {
                if let Some(panel) = me.upgrade() {
                    panel.autosave();
                }
            });
    }

    fn toggle(&self, row: i32, on: bool) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        if let Some(target) = self.rows.borrow_mut().get_mut(index) {
            target.custom = on;
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    fn autosave(&self) {
        let rows = self.rows.borrow().clone();
        let saved = self.settings.borrow().prices.clone();
        let collected = collect_overrides(&rows, &saved);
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
        if collected.overrides == saved {
            return;
        }
        let Some(path) = self.save_to.as_deref() else {
            self.set_status(
                "Not saved: settings.toml has an error; fix it by hand first",
                false,
            );
            return;
        };
        match config::save_prices(path, &collected.overrides) {
            Ok(()) => {
                self.settings.borrow_mut().prices = collected.overrides.clone();
                let _ = self
                    .data_events
                    .send(DataEvent::Prices(collected.overrides));
                self.set_status("✓ Saved", true);
            }
            Err(error) => self.set_status(&format!("Not saved: {error}"), false),
        }
    }

    fn reset_position(&self) {
        let position = Position::default();
        let save_failure = self
            .save_to
            .as_deref()
            .and_then(|path| config::save_position(path, &position).err());
        if let Some(error) = save_failure {
            self.set_status(&format!("Not saved: {error}"), false);
            return;
        }
        self.settings.borrow_mut().position = position.clone();
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, &position, scale);
        }
        self.set_status("✓ The island is back at the top center", true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            fields: fields.map(str::to_string),
        }
    }

    fn rows_for(models: &[&str]) -> Vec<PriceRow> {
        price_rows(&seen(models), &BTreeMap::new(), &PriceTable::embedded())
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
        let rows = rows_for(&["qwen3.8-flash-next"]);
        assert_eq!(rows[0].builtin, "Not in the built-in table, counted as $0");
        assert!(rows[0].unpriced);
        assert!(!rows[0].custom);
        assert_eq!(rows[0].fields, ["0"; FIELDS]);
    }

    #[test]
    fn a_model_with_my_price_shows_it_switched_on() {
        let overrides = BTreeMap::from([("my-model".to_string(), price(1.0, 2.0, 0.1, 1.25, 2.0))]);
        let rows = price_rows(&BTreeSet::new(), &overrides, &PriceTable::embedded());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "my-model");
        assert!(rows[0].custom);
        assert_eq!(rows[0].fields, ["1", "2", "0.1", "1.25", "2"]);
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
        );
        let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
        assert_eq!(
            models,
            [
                "a-unknown",
                "b-unknown",
                "zz-own",
                "claude-opus-5-5",
                "claude-sonnet-5-5"
            ]
        );
    }

    #[test]
    fn a_switched_off_row_uses_the_built_in_price() {
        let rows = [row_with("m", false, ["3", "1", "1", "1", "1"])];
        let collected = collect_overrides(&rows, &BTreeMap::new());
        assert_eq!(collected.overrides, BTreeMap::new());
        assert_eq!(collected.errors, [""]);
    }

    #[test]
    fn a_switched_on_row_counts_empty_fields_as_zero() {
        let rows = [row_with("m", true, ["3", "", "", "", ""])];
        let collected = collect_overrides(&rows, &BTreeMap::new());
        assert_eq!(collected.overrides["m"], price(3.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn a_row_accepts_comma_decimals_in_every_field() {
        let rows = [row_with("m", true, ["1,5", "15", "0.15", "1.875", "3"])];
        let collected = collect_overrides(&rows, &BTreeMap::new());
        assert_eq!(collected.overrides["m"], price(1.5, 15.0, 0.15, 1.875, 3.0));
    }

    #[test]
    fn a_bad_field_keeps_the_last_saved_price_and_names_the_field() {
        let saved = BTreeMap::from([("b".to_string(), price(7.0, 7.0, 7.0, 7.0, 7.0))]);
        let rows = [
            row_with("a", true, ["1", "2", "", "", ""]),
            row_with("b", true, ["", "", "", "", "-1"]),
        ];
        let collected = collect_overrides(&rows, &saved);
        assert_eq!(collected.overrides["a"], price(1.0, 2.0, 0.0, 0.0, 0.0));
        assert_eq!(collected.overrides["b"], price(7.0, 7.0, 7.0, 7.0, 7.0));
        assert_eq!(
            collected.errors,
            [
                String::new(),
                "Cache write 1h: negative; the last valid price stays in use".to_string()
            ]
        );
    }

    #[test]
    fn a_bad_field_in_a_row_never_saved_adds_no_price() {
        let rows = [row_with("m", true, ["", "abc", "", "", ""])];
        let collected = collect_overrides(&rows, &BTreeMap::new());
        assert_eq!(collected.overrides, BTreeMap::new());
        assert_eq!(
            collected.errors,
            ["Output: not a number; the last valid price stays in use"]
        );
    }
}
