use super::*;
use std::fmt::Debug;

pub(super) const OPUS: &str = "claude-opus-5-5";
pub(super) const HAIKU: &str = "claude-haiku-5-5";

pub(super) fn cust(input: f64, output: f64, cr: f64, w5: f64, w1: f64) -> PriceOverride {
    PriceOverride::Custom {
        price: price(input, output, cr, w5, w1),
        based_on: None,
    }
}

pub(super) fn cust_unset() -> PriceOverride {
    PriceOverride::Custom {
        price: ModelPrice::default(),
        based_on: None,
    }
}

pub(super) fn custb(price: ModelPrice, based: &str) -> PriceOverride {
    PriceOverride::Custom {
        price,
        based_on: Some(based.to_string()),
    }
}

pub(super) fn lnk(target: &str) -> PriceOverride {
    PriceOverride::Linked {
        model: target.to_string(),
    }
}

pub(super) fn haiku_copy(above: u64, tier_input: f64) -> PriceOverride {
    PriceOverride::Custom {
        price: ModelPrice {
            long_context: Some(Box::new(Tier {
                above_prompt_tokens: above,
                price: price(tier_input, 2.5, 0.05, 0.625, 1.0),
            })),
            ..price(0.1, 0.5, 0.01, 0.125, 0.2)
        },
        based_on: Some(HAIKU.to_string()),
    }
}

pub(super) struct Case {
    pub(super) panel: Rc<SettingsPanel>,
    pub(super) events: mpsc::Receiver<DataEvent>,
    pub(super) path: PathBuf,
    pub(super) failures: Vec<String>,
}

impl Case {
    pub(super) fn index(&self, model: &str) -> usize {
        row_of(&self.panel, model)
    }

    pub(super) fn row(&self, model: &str) -> PriceRow {
        self.panel.rows.borrow()[self.index(model)].clone()
    }

    pub(super) fn view(&self, model: &str) -> PriceRowView {
        self.panel
            .views
            .row_data(self.index(model))
            .unwrap_or_else(|| panic!("{model} has no view"))
    }

    pub(super) fn settle(&self) {
        self.panel.pending.stop();
        self.panel.autosave();
    }

    pub(super) fn edit(&self, model: &str, field: usize, text: &str) {
        self.panel
            .edit(self.index(model) as i32, field as i32, text.to_string());
        self.settle();
    }

    pub(super) fn tier_edit(&self, model: &str, field: usize, text: &str) {
        self.panel
            .tier_edit(self.index(model) as i32, field as i32, text.to_string());
        self.settle();
    }

    pub(super) fn pick(&self, model: &str, option: &str) {
        let index = self.index(model);
        let choice = self.panel.rows.borrow()[index]
            .based_options
            .iter()
            .position(|candidate| candidate == option)
            .unwrap_or_else(|| panic!("{model} dropdown has no {option}"));
        self.panel.target_chosen(index as i32, choice as i32);
    }

    pub(super) fn source(&self, model: &str, source: PriceSource) {
        self.panel.choose_source(self.index(model) as i32, source);
    }

    pub(super) fn expect<T: PartialEq + Debug>(&mut self, what: &str, expected: T, actual: T) {
        if expected != actual {
            self.failures
                .push(format!("{what}: expected {expected:?}, got {actual:?}"));
        }
    }

    pub(super) fn expect_disk(&mut self, model: &str, expected: &PriceOverride) {
        let on_disk = prices_on_disk(&self.path).get(model).cloned();
        self.expect(&format!("disk {model}"), Some(expected.clone()), on_disk);
    }

    pub(super) fn expect_disk_gone(&mut self, model: &str) {
        let on_disk = prices_on_disk(&self.path);
        self.expect(
            &format!("disk {model} removed"),
            false,
            on_disk.contains_key(model),
        );
    }

    pub(super) fn expect_tag(&mut self, model: &str, expected: &str) {
        let tag = self.view(model).tag.to_string();
        self.expect("tag", expected.to_string(), tag);
    }

    pub(super) fn expect_tone(&mut self, model: &str, expected: TagTone) {
        let tone = self.view(model).tag_tone;
        self.expect("tag tone", expected, tone);
    }

    pub(super) fn expect_source(&mut self, model: &str, expected: PriceSource) {
        let source = self.view(model).source;
        self.expect("source", expected, source);
    }

    pub(super) fn expect_relink(&mut self, model: &str, expected: bool) {
        let view = self.view(model);
        let shown = view.origin && view.source == PriceSource::Custom;
        self.expect("relink shown", expected, shown);
    }

    pub(super) fn expect_line(&mut self, model: &str, expected: &str) {
        let line = self.row(model).builtin;
        self.expect("second line", expected.to_string(), line);
    }

    pub(super) fn expect_fields(&mut self, model: &str, expected: [&str; FIELDS]) {
        let fields = self.row(model).fields.to_vec();
        self.expect("fields", expected.map(str::to_string).to_vec(), fields);
    }

    pub(super) fn expect_selected(&mut self, model: &str, expected: &str) {
        let view = self.view(model);
        let options = view
            .target_options
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>();
        let chosen = options
            .get(usize::try_from(view.target_selected).unwrap_or(0))
            .cloned()
            .unwrap_or_default();
        self.expect("dropdown selection", expected.to_string(), chosen);
    }

    pub(super) fn expect_events(&mut self, expected: usize) {
        let sent = self.events.try_iter().count();
        self.expect("DataEvent::Prices count", expected, sent);
    }

    pub(super) fn expect_error(&mut self, model: &str, expected: &str) {
        let error = self.view(model).error.to_string();
        self.expect("error text", expected.to_string(), error);
    }
}

#[test]
fn the_settings_window_grid_matches_the_answers() {
    let mut failures = Vec::new();
    for cell in super::link_grid_cells::cells() {
        let scratch = Scratch::new(&format!("link-grid-{}", cell.name));
        let path = scratch.file(cell.file);
        let (panel, events) = started_island(&path, Some(path.clone()), cell.models);
        panel.rebuild();
        let mut case = Case {
            panel,
            events,
            path,
            failures: Vec::new(),
        };
        (cell.run)(&mut case);
        for failure in case.failures {
            failures.push(format!("{}: {failure}", cell.name));
        }
    }
    assert!(
        failures.is_empty(),
        "grid failures:\n{}",
        failures.join("\n")
    );
}
