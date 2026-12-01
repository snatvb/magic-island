use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use agent_island_core::island::IslandSnapshot;
use agent_island_core::pricing::{
    ModelPrice, PriceInputError, PriceLookup, PriceSource, PriceTable, format_price,
    parse_price_input,
};
use agent_island_core::settings::{Position, Settings};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};

use crate::NORMAL_WINDOW;
use crate::config;
use crate::data::DataEvent;
use crate::placement::{Placed, replace_from_settings};
use crate::{IslandWindow, PriceRowView, SettingsWindow};

pub const FIELDS: usize = 5;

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
    pub placeholders: [String; FIELDS],
    pub fields: [String; FIELDS],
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
        PriceLookup::Free => "free".to_string(),
        PriceLookup::Unknown => "no price".to_string(),
        PriceLookup::Priced { price, source } => {
            let rates = format!(
                "{} / {}",
                format_price(price.input),
                format_price(price.output)
            );
            match source {
                PriceSource::Family => {
                    let family = table.family_of(model).unwrap_or_default();
                    format!("≈ {family}: {rates}")
                }
                _ => rates,
            }
        }
    }
}

pub fn price_rows(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, ModelPrice>,
    table: &PriceTable,
) -> Vec<PriceRow> {
    let models: BTreeSet<String> = models_seen
        .iter()
        .chain(overrides.keys())
        .filter(|model| *model != SYNTHETIC)
        .cloned()
        .collect();
    models
        .iter()
        .map(|model| {
            let lookup = table.builtin_lookup(model);
            let placeholders = match lookup {
                PriceLookup::Priced { price, .. } => price_texts(&price),
                _ => ["0"; FIELDS].map(str::to_string),
            };
            PriceRow {
                model: model.clone(),
                builtin: builtin_text(table, model, &lookup),
                unpriced: matches!(lookup, PriceLookup::Unknown),
                placeholders,
                fields: overrides
                    .get(model)
                    .map(price_texts)
                    .unwrap_or_else(|| [const { String::new() }; FIELDS]),
            }
        })
        .collect()
}

fn field_message(field: usize, error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative => format!("{}: negative", FIELD_NAMES[field]),
        PriceInputError::NotANumber => format!("{}: not a number", FIELD_NAMES[field]),
    }
}

pub fn collect_overrides(rows: &[PriceRow]) -> Result<BTreeMap<String, ModelPrice>, Vec<String>> {
    let mut overrides = BTreeMap::new();
    let mut messages = Vec::new();
    let mut failed = false;
    for row in rows {
        let mut values = [0.0; FIELDS];
        let mut message = String::new();
        for (field, text) in row.fields.iter().enumerate() {
            match parse_price_input(text) {
                Ok(value) => {
                    if message.is_empty() {
                        values[field] = value;
                    }
                }
                Err(error) => {
                    if message.is_empty() {
                        message = field_message(field, error);
                    }
                }
            }
        }
        if !message.is_empty() {
            failed = true;
            messages.push(message);
            continue;
        }
        if row.fields.iter().all(|text| text.trim().is_empty()) {
            messages.push(String::new());
            continue;
        }
        overrides.insert(
            row.model.clone(),
            ModelPrice {
                input: values[0],
                output: values[1],
                cache_read: values[2],
                cache_write_5m: values[3],
                cache_write_1h: values[4],
            },
        );
        messages.push(String::new());
    }
    if failed { Err(messages) } else { Ok(overrides) }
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
}

fn shared_texts(values: &[String]) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from(
        values
            .iter()
            .map(|text| SharedString::from(text.as_str()))
            .collect::<Vec<SharedString>>(),
    )))
}

impl SettingsPanel {
    pub fn new(
        island: Weak<IslandWindow>,
        placed: Rc<Cell<Option<Placed>>>,
        settings: Rc<RefCell<Settings>>,
        save_to: Option<PathBuf>,
        data_events: Sender<DataEvent>,
        latest: Arc<Mutex<Option<IslandSnapshot>>>,
    ) -> SettingsPanel {
        SettingsPanel {
            island,
            placed,
            settings,
            save_to,
            data_events,
            latest,
            window: RefCell::new(None),
            rows: RefCell::new(Vec::new()),
            errors: RefCell::new(Vec::new()),
        }
    }

    pub fn open(self: &Rc<SettingsPanel>, slot: &RefCell<Option<SettingsWindow>>) {
        if slot.borrow().is_none() {
            NORMAL_WINDOW.store(true, Ordering::Relaxed);
            let created = SettingsWindow::new();
            NORMAL_WINDOW.store(false, Ordering::Relaxed);
            match created {
                Ok(window) => {
                    self.attach(&window);
                    *slot.borrow_mut() = Some(window);
                }
                Err(error) => {
                    eprintln!("settings: {error}");
                    return;
                }
            }
        }
        let prices = self.settings.borrow().prices.clone();
        self.refresh(self.models_from_latest(), &prices);
        self.set_status("");
        if let Some(window) = slot.borrow().as_ref() {
            let _ = window.show();
        }
    }

    fn attach(self: &Rc<SettingsPanel>, window: &SettingsWindow) {
        *self.window.borrow_mut() = Some(window.as_weak());
        let for_edit = Rc::clone(self);
        window.on_field_edited(move |row, field, text| {
            for_edit.edit(row, field, text.to_string());
        });
        let for_reset = Rc::clone(self);
        window.on_reset_row(move |row| {
            for_reset.reset_row(row);
        });
        let for_save = Rc::clone(self);
        window.on_save(move || {
            for_save.save();
        });
        let for_position = Rc::clone(self);
        window.on_reset_position(move || {
            for_position.reset_position();
        });
        let for_close = window.as_weak();
        window.on_dismiss(move || {
            if let Some(window) = for_close.upgrade() {
                let _ = window.hide();
            }
        });
    }

    fn shown(&self) -> Option<SettingsWindow> {
        self.window.borrow().as_ref().and_then(Weak::upgrade)
    }

    fn push(&self) {
        let Some(window) = self.shown() else {
            return;
        };
        let rows = self.rows.borrow();
        let errors = self.errors.borrow();
        let views: Vec<PriceRowView> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| PriceRowView {
                model: SharedString::from(row.model.as_str()),
                builtin: SharedString::from(row.builtin.as_str()),
                unpriced: row.unpriced,
                placeholders: shared_texts(&row.placeholders),
                fields: shared_texts(&row.fields),
                error: SharedString::from(
                    errors.get(index).map(String::as_str).unwrap_or_default(),
                ),
            })
            .collect();
        window.set_rows(ModelRc::from(Rc::new(VecModel::from(views))));
    }

    fn set_status(&self, text: &str) {
        if let Some(window) = self.shown() {
            window.set_status(SharedString::from(text));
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

    fn refresh(&self, models_seen: BTreeSet<String>, prices: &BTreeMap<String, ModelPrice>) {
        *self.rows.borrow_mut() = price_rows(&models_seen, prices, &PriceTable::embedded());
        *self.errors.borrow_mut() = Vec::new();
        self.push();
    }

    fn edit(&self, row: i32, field: i32, text: String) {
        let (Ok(row), Ok(field)) = (usize::try_from(row), usize::try_from(field)) else {
            return;
        };
        let mut rows = self.rows.borrow_mut();
        let Some(target) = rows.get_mut(row) else {
            return;
        };
        if let Some(value) = target.fields.get_mut(field) {
            *value = text;
        }
    }

    fn reset_row(&self, row: i32) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        {
            let mut rows = self.rows.borrow_mut();
            let Some(target) = rows.get_mut(index) else {
                return;
            };
            target.fields = [const { String::new() }; FIELDS];
        }
        if let Some(message) = self.errors.borrow_mut().get_mut(index) {
            message.clear();
        }
        self.push();
    }

    fn save(&self) {
        let rows = self.rows.borrow().clone();
        let overrides = match collect_overrides(&rows) {
            Ok(overrides) => overrides,
            Err(messages) => {
                *self.errors.borrow_mut() = messages;
                self.push();
                self.set_status("Fix the marked fields");
                return;
            }
        };
        let Some(path) = self.save_to.as_deref() else {
            self.set_status("Not saved: settings.toml has an error; fix it by hand first");
            return;
        };
        match config::save_prices(path, &overrides) {
            Ok(()) => {
                self.settings.borrow_mut().prices = overrides.clone();
                let _ = self.data_events.send(DataEvent::Prices(overrides.clone()));
                self.refresh(self.models_from_latest(), &overrides);
                self.set_status("Saved");
            }
            Err(error) => self.set_status(&format!("Not saved: {error}")),
        }
    }

    fn reset_position(&self) {
        let position = Position::default();
        let save_failure = self
            .save_to
            .as_deref()
            .and_then(|path| config::save_position(path, &position).err());
        if let Some(error) = save_failure {
            self.set_status(&format!("Not saved: {error}"));
            return;
        }
        self.settings.borrow_mut().position = position.clone();
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, &position, scale);
        }
        self.set_status("The island is back at the top center");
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

    fn row_with(model: &str, fields: [&str; FIELDS]) -> PriceRow {
        PriceRow {
            model: model.to_string(),
            builtin: String::new(),
            unpriced: false,
            placeholders: ["0"; FIELDS].map(str::to_string),
            fields: fields.map(str::to_string),
        }
    }

    #[test]
    fn an_exact_model_lists_one_row_with_table_placeholders_and_empty_fields() {
        let rows = price_rows(
            &seen(&["claude-opus-5", "<synthetic>"]),
            &BTreeMap::new(),
            &PriceTable::embedded(),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "claude-opus-5");
        assert_eq!(rows[0].builtin, "5 / 25");
        assert!(!rows[0].unpriced);
        assert_eq!(rows[0].placeholders, ["5", "25", "0.5", "6.25", "10"]);
        assert_eq!(rows[0].fields, [""; FIELDS]);
    }

    #[test]
    fn a_family_only_model_builtin_text_names_the_family() {
        let rows = price_rows(
            &seen(&["claude-opus-9-test"]),
            &BTreeMap::new(),
            &PriceTable::embedded(),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].builtin, "≈ opus: 4 / 20");
        assert!(!rows[0].unpriced);
    }

    #[test]
    fn an_unseen_model_shows_no_price_is_marked_and_has_zero_placeholders() {
        let rows = price_rows(
            &seen(&["qwen3.8-flash-next"]),
            &BTreeMap::new(),
            &PriceTable::embedded(),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].builtin, "no price");
        assert!(rows[0].unpriced);
        assert_eq!(rows[0].placeholders, ["0"; FIELDS]);
    }

    #[test]
    fn an_overridden_model_not_in_the_logs_gets_a_row_with_its_values() {
        let overrides = BTreeMap::from([("my-model".to_string(), price(1.0, 2.0, 0.1, 1.25, 2.0))]);
        let rows = price_rows(&BTreeSet::new(), &overrides, &PriceTable::embedded());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model, "my-model");
        assert_eq!(rows[0].builtin, "no price");
        assert_eq!(rows[0].fields, ["1", "2", "0.1", "1.25", "2"]);
    }

    #[test]
    fn rows_are_sorted_across_seen_models_and_overrides() {
        let overrides = BTreeMap::from([("c".to_string(), price(1.0, 0.0, 0.0, 0.0, 0.0))]);
        let rows = price_rows(&seen(&["b", "a"]), &overrides, &PriceTable::embedded());
        let models: Vec<&str> = rows.iter().map(|row| row.model.as_str()).collect();
        assert_eq!(models, ["a", "b", "c"]);
    }

    #[test]
    fn an_all_empty_row_saves_no_override() {
        let rows = [row_with("m", ["", "", "", "", ""])];
        assert_eq!(collect_overrides(&rows), Ok(BTreeMap::new()));
    }

    #[test]
    fn a_row_with_one_value_fills_the_other_fields_with_zero() {
        let rows = [row_with("m", ["3", "", "", "", ""])];
        let overrides = collect_overrides(&rows).expect("the row is valid");
        assert_eq!(overrides["m"], price(3.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn a_row_accepts_comma_decimals_in_every_field() {
        let rows = [row_with("m", ["1,5", "15", "0.15", "1.875", "3"])];
        let overrides = collect_overrides(&rows).expect("the row is valid");
        assert_eq!(overrides["m"], price(1.5, 15.0, 0.15, 1.875, 3.0));
    }

    #[test]
    fn a_negative_field_names_the_row_and_the_first_bad_field() {
        let rows = [
            row_with("a", ["", "", "", "", ""]),
            row_with("b", ["", "", "", "", "-1"]),
        ];
        assert_eq!(
            collect_overrides(&rows),
            Err(vec![String::new(), "Cache write 1h: negative".to_string()])
        );
    }

    #[test]
    fn a_non_numeric_field_names_output() {
        let rows = [row_with("m", ["", "abc", "", "", ""])];
        assert_eq!(
            collect_overrides(&rows),
            Err(vec!["Output: not a number".to_string()])
        );
    }
}
