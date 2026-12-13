use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use magic_island_domain::compare::CompareQuery;
use magic_island_island::compare::CompareReport;
use magic_island_pricing::PriceTable;
use magic_island_settings::Settings;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::chart::{PlotSize, chart_view, hover_index, plot_image, point_share};
use crate::usage_window::PERIODS;
use crate::{AppPage, AppWindow, CompareState};
use magic_island_protocol::DataEvent;

mod view;

fn state(window: &AppWindow) -> CompareState<'_> {
    window.global::<CompareState>()
}

pub struct CompareShared {
    window: Option<slint::Weak<AppWindow>>,
    report: Option<CompareReport>,
    query: Option<CompareQuery>,
    sender: Option<Sender<DataEvent>>,
    against: Vec<String>,
    model: Option<String>,
    used: Vec<String>,
    saved: Option<Vec<String>>,
    prices: PriceTable,
    search: String,
}

impl Default for CompareShared {
    fn default() -> Self {
        CompareShared {
            window: None,
            report: None,
            query: None,
            sender: None,
            against: Vec::new(),
            model: None,
            used: Vec::new(),
            saved: None,
            prices: PriceTable::embedded(),
            search: String::new(),
        }
    }
}

pub type CompareHandle = Arc<Mutex<CompareShared>>;

pub fn compare_handle() -> CompareHandle {
    Arc::new(Mutex::new(CompareShared::default()))
}

pub struct ComparePanel {
    handle: CompareHandle,
    settings: Rc<RefCell<Settings>>,
    settings_file: Option<PathBuf>,
}

impl ComparePanel {
    pub fn new(
        handle: CompareHandle,
        settings: Rc<RefCell<Settings>>,
        settings_file: Option<PathBuf>,
    ) -> Rc<ComparePanel> {
        Rc::new(ComparePanel {
            handle,
            settings,
            settings_file,
        })
    }

    pub fn attach_sender(&self, sender: Sender<DataEvent>) {
        self.handle.lock().unwrap().sender = Some(sender);
    }

    pub fn open(&self, window: &AppWindow) {
        {
            let mut shared = self.handle.lock().unwrap();
            shared.window = Some(window.as_weak());
            shared.saved = self.settings.borrow().compare_against.clone();
            shared.against = shared.saved.clone().unwrap_or_default();
            shared.prices = price_table(&self.settings.borrow());
        }
        self.register_plot(window);
        self.request(window);
    }

    pub fn open_with(&self, window: &AppWindow, model: String, period: i32) {
        {
            let mut shared = self.handle.lock().unwrap();
            shared.window = Some(window.as_weak());
            shared.saved = self.settings.borrow().compare_against.clone();
            shared.against = shared.saved.clone().unwrap_or_default();
            shared.prices = price_table(&self.settings.borrow());
            shared.model = Some(model);
        }
        state(window).set_period(period.clamp(0, 2));
        self.register_plot(window);
        window.set_page(AppPage::Compare);
        self.request(window);
    }

    pub fn attach(self: &Rc<Self>, window: &AppWindow) {
        let for_period = Rc::clone(self);
        state(window).on_period_chosen(move |index| {
            let Some(window) = for_period.window() else {
                return;
            };
            state(&window).set_period(index);
            for_period.request(&window);
        });
        let for_model = Rc::clone(self);
        state(window).on_model_chosen(move |index| {
            let Some(window) = for_model.window() else {
                return;
            };
            for_model.choose_model(&window, index);
        });
        let for_chip = Rc::clone(self);
        state(window).on_chip_removed(move |model| {
            let Some(window) = for_chip.window() else {
                return;
            };
            for_chip.remove_chip(&window, &model);
        });
        let for_edit = Rc::clone(self);
        state(window).on_edit_toggled(move || {
            if let Some(window) = for_edit.window() {
                for_edit.toggle_edit(&window);
            }
        });
        let for_checked = Rc::clone(self);
        state(window).on_edit_checked(move |index, on| {
            let Some(window) = for_checked.window() else {
                return;
            };
            for_checked.set_checked(&window, index, on);
        });
        let for_only = Rc::clone(self);
        state(window).on_edit_only(move |index| {
            let Some(window) = for_only.window() else {
                return;
            };
            for_only.only(&window, index);
        });
        let for_all = Rc::clone(self);
        state(window).on_edit_all(move || {
            if let Some(window) = for_all.window() {
                for_all.edit_all(&window);
            }
        });
        let for_none = Rc::clone(self);
        state(window).on_edit_none(move || {
            if let Some(window) = for_none.window() {
                for_none.edit_none(&window);
            }
        });
        let for_used = Rc::clone(self);
        state(window).on_edit_used(move || {
            if let Some(window) = for_used.window() {
                for_used.edit_used(&window);
            }
        });
        let for_search = Rc::clone(self);
        state(window).on_search_changed(move || {
            if let Some(window) = for_search.window() {
                for_search.refresh_search(&window);
            }
        });
        let for_hover = Rc::clone(self);
        state(window).on_hovered_at(move |x| {
            let Some(window) = for_hover.window() else {
                return;
            };
            for_hover.hover(&window, f64::from(x));
        });
        let for_hover_end = Rc::clone(self);
        state(window).on_hover_ended(move || {
            if let Some(window) = for_hover_end.window() {
                state(&window).set_hovered(false);
            }
        });
        let for_compare = Rc::clone(self);
        window.on_compare_from_usage(move |model, period| {
            let Some(window) = for_compare.window() else {
                return;
            };
            for_compare.open_with(&window, model.to_string(), period);
        });
    }

    fn window(&self) -> Option<AppWindow> {
        self.handle
            .lock()
            .unwrap()
            .window
            .as_ref()
            .and_then(slint::Weak::upgrade)
    }

    fn register_plot(&self, window: &AppWindow) {
        let view = chart_view(window);
        state(window).on_draw_plot(move |width, height, line, layers| {
            plot_image(
                PlotSize {
                    width: f64::from(width).round(),
                    height: f64::from(height).round(),
                    line: f64::from(line),
                },
                view,
                &layers.iter().collect::<Vec<_>>(),
            )
        });
    }

    fn request(&self, window: &AppWindow) {
        let query = {
            let shared = self.handle.lock().unwrap();
            CompareQuery {
                period: PERIODS[state(window).get_period().clamp(0, 2) as usize],
                model: shared.model.clone(),
                against: shared.against.clone(),
            }
        };
        send_query(&self.handle, window, query);
    }

    fn choose_model(&self, window: &AppWindow, index: i32) {
        let model = {
            let shared = self.handle.lock().unwrap();
            if index <= 0 {
                None
            } else {
                shared
                    .used
                    .get(usize::try_from(index).unwrap_or(0) - 1)
                    .cloned()
            }
        };
        {
            let mut shared = self.handle.lock().unwrap();
            shared.model = model;
        }
        state(window).set_model_index(index);
        self.request(window);
    }

    fn remove_chip(&self, window: &AppWindow, model: &str) {
        let against = {
            let mut shared = self.handle.lock().unwrap();
            shared.against.retain(|x| x != model);
            shared.against.clone()
        };
        self.commit(window, against);
    }

    fn toggle_edit(&self, window: &AppWindow) {
        let editing = !state(window).get_editing();
        state(window).set_editing(editing);
        if editing {
            self.refresh_edit(window);
        }
    }

    fn set_checked(&self, window: &AppWindow, index: i32, on: bool) {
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

    fn only(&self, window: &AppWindow, index: i32) {
        let Some(model) = self.edit_model(window, index) else {
            return;
        };
        self.commit(window, vec![model]);
    }

    fn edit_all(&self, window: &AppWindow) {
        let against = {
            let shared = self.handle.lock().unwrap();
            shared
                .prices
                .offered_models(seen_models(shared.report.as_ref()))
                .into_iter()
                .collect()
        };
        self.commit(window, against);
    }

    fn edit_none(&self, window: &AppWindow) {
        self.commit(window, Vec::new());
    }

    fn edit_used(&self, window: &AppWindow) {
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

    fn refresh_search(&self, window: &AppWindow) {
        let search = state(window).get_search().to_string();
        self.handle.lock().unwrap().search = search;
        self.refresh_edit(window);
    }

    fn edit_model(&self, window: &AppWindow, index: i32) -> Option<String> {
        let row = state(window)
            .get_edit_rows()
            .row_data(usize::try_from(index).ok()?)?;
        Some(row.model.to_string())
    }

    fn commit(&self, window: &AppWindow, against: Vec<String>) {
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
        let rows = {
            let shared = self.handle.lock().unwrap();
            view::edit_rows(
                &shared.prices,
                &shared.search,
                &shared.against,
                shared.saved.as_deref().unwrap_or_default(),
                seen_models(shared.report.as_ref()),
            )
        };
        state(window).set_edit_rows(model(rows));
    }

    fn hover(&self, window: &AppWindow, share: f64) {
        let shared = self.handle.lock().unwrap();
        let Some(report) = shared.report.as_ref() else {
            return;
        };
        let count = report.cumulative.len();
        let index = hover_index(share, count);
        let tip = view::tip(report, index);
        state(window).set_hovered(tip.is_some());
        state(window).set_marker_share(point_share(index.max(0) as usize, count));
        let (title, rows, total) = tip.unwrap_or_default();
        state(window).set_tip_title(SharedString::from(title.as_str()));
        state(window).set_tip_rows(model(rows));
        state(window).set_tip_total(SharedString::from(total.as_str()));
    }
}

fn send_query(handle: &CompareHandle, window: &AppWindow, query: CompareQuery) {
    let mut shared = handle.lock().unwrap();
    state(window).set_loading(true);
    state(window).set_hovered(false);
    shared.query = Some(query.clone());
    if let Some(sender) = shared.sender.as_ref() {
        let _ = sender.send(DataEvent::CompareRequested(query));
    }
}

pub fn deliver(handle: &CompareHandle, report: CompareReport) {
    let mut shared = handle.lock().unwrap();
    let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) else {
        return;
    };
    if shared.query.as_ref() != Some(&report.query) {
        return;
    }
    let first_load = shared.saved.is_none()
        && report.query.against.is_empty()
        && !report.used_recently.is_empty();
    if first_load {
        shared.against = report.used_recently.clone();
        let query = CompareQuery {
            period: report.query.period,
            model: shared.model.clone(),
            against: shared.against.clone(),
        };
        drop(shared);
        send_query(handle, &window, query);
        return;
    }
    shared.report = Some(report.clone());
    shared.used = report.used.iter().map(|(id, _)| id.clone()).collect();
    let model_gone = shared
        .model
        .as_deref()
        .is_some_and(|model| !shared.used.contains(&model.to_string()));
    if model_gone {
        shared.model = None;
        state(&window).set_model_index(0);
        let query = CompareQuery {
            period: report.query.period,
            model: None,
            against: shared.against.clone(),
        };
        drop(shared);
        send_query(handle, &window, query);
        return;
    }
    let model_index = shared
        .model
        .as_deref()
        .and_then(|model| shared.used.iter().position(|id| id == model))
        .map_or(0, |position| position + 1);
    state(&window).set_model_index(i32::try_from(model_index).unwrap_or_default());
    state(&window).set_loading(false);
    state(&window).set_hovered(false);
    state(&window).set_report_shown(true);
    view::render(&window, &report);
}

fn seen_models(report: Option<&CompareReport>) -> Vec<String> {
    report
        .map(|report| {
            report
                .used
                .iter()
                .map(|(id, _)| id.clone())
                .chain(report.used_recently.iter().cloned())
                .collect()
        })
        .unwrap_or_default()
}

fn price_table(settings: &Settings) -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_overrides(settings.prices.clone());
    table
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

#[cfg(test)]
mod tests;
