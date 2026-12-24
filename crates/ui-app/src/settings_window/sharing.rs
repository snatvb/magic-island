use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;

use magic_island_domain::session::Provider;
use magic_island_protocol::{DataEvent, MachineCopy};
use magic_island_settings::{
    CHOICES, Settings, SharedBook, SharedNews, SharedParts, differs_from, is_same_machine,
    taken_from, undated_entries,
};
use magic_island_ui_kit::palette as ring_palette;

use super::groups::SettingsFile;
use super::share_question::Question;
use super::{PriceRow, SettingsPanel, state};
use crate::{AppPage, AppWindow, ShareQuestionView};

pub trait ShareControl {
    fn now(&self) -> i64;
    fn stored_book(&self) -> SharedBook;
    fn store_book(&self, book: &SharedBook);
    fn share(&self, news: SharedNews);
    fn take_news(&self) -> bool;
    fn copies(&self) -> Vec<MachineCopy>;
}

#[derive(Default)]
pub(super) struct Sharing {
    book: RefCell<Option<SharedBook>>,
    parts: Cell<SharedParts>,
    seen: RefCell<Option<Settings>>,
    is_unsaved: Cell<bool>,
    prices_wait: Cell<bool>,
    file_was_lost: Cell<bool>,
    own_prices_win: Cell<bool>,
    question: RefCell<Option<Question>>,
}

fn with_prices_of(machine: &MachineCopy, settings: Settings) -> Settings {
    match machine.prices.clone() {
        Some(theirs) => Settings {
            prices: theirs.prices,
            model_groups: theirs.groups,
            ..settings
        },
        None => settings,
    }
}

impl SettingsPanel {
    pub(super) fn bind_sharing(self: &Rc<Self>, window: &AppWindow) {
        let for_settings = Rc::clone(self);
        state(window).on_share_settings_toggled(move |on| {
            for_settings.switch_sharing(SharedParts::SETTINGS, on);
        });
        let for_prices = Rc::clone(self);
        state(window).on_share_prices_toggled(move |on| {
            for_prices.switch_sharing(SharedParts::PRICES, on);
        });
        let for_take = Rc::clone(self);
        state(window).on_prices_wanted(move |machine| for_take.offer_prices_of(&machine));
        let for_answer = Rc::clone(self);
        state(window).on_share_answered(move |index| for_answer.answer(index));
        let for_cancel = Rc::clone(self);
        state(window).on_share_cancelled(move || for_cancel.forget_question());
    }

    pub fn keep_shared(&self) {
        self.take_wanted_icon();
        let (control, sharing) = (&self.machines.control, &self.machines.sharing);
        let parts = SharedParts::of(&self.settings.borrow().sync);
        let switched = sharing.parts.get() != parts;
        if parts.is_empty() {
            if switched {
                sharing.parts.set(parts);
                control.share(SharedNews::default());
            }
            return;
        }
        let retried = sharing.is_unsaved.get();
        let waited = self.has_unsaved_rows.get()
            || sharing.file_was_lost.get()
            || sharing.own_prices_win.get()
            || (sharing.prices_wait.get() && !self.has_an_unfinished_row());
        let news = control.take_news() || retried || waited;
        let edited = sharing.seen.borrow().as_ref() != Some(&*self.settings.borrow());
        if !switched && !news && !edited {
            return;
        }
        match self.read_settings_file() {
            SettingsFile::Lost => return sharing.file_was_lost.set(true),
            SettingsFile::Broken if retried || self.has_unsaved_rows.get() => {
                return sharing.is_unsaved.set(true);
            }
            SettingsFile::Broken | SettingsFile::Read(_) => {}
        }
        sharing.parts.set(parts);
        if self.has_unsaved_rows.get() {
            self.autosave();
        }
        let settings = self.settings.borrow().clone();
        let before = self.opened_book();
        let mut book = before.clone();
        if sharing.file_was_lost.take() {
            book.forget_lost(&settings, parts);
        }
        let (copies, now) = (control.copies(), control.now());
        book.observe(&settings, parts, now);
        if sharing.own_prices_win.take() {
            for copy in &copies {
                book.merge(&copy.shared.entries, SharedParts::PRICES);
            }
            book.observe(&settings, parts, now);
        }
        let own = book.clone();
        let arriving = self.parts_that_may_arrive(parts);
        for copy in &copies {
            book.merge(&copy.shared.entries, arriving);
        }
        sharing.prices_wait.set(arriving != parts);
        let settled = book.settle(&settings, parts);
        let saved = self.adopt(settled);
        sharing.is_unsaved.set(saved.is_err());
        match saved {
            Ok(()) if retried && !self.has_unsaved_rows.get() => self.set_status("✓ Saved", true),
            Ok(()) => {}
            Err(error) => {
                book = own;
                if !retried {
                    self.show_unsaved(&error);
                }
            }
        }
        if switched || book != before {
            control.store_book(&book);
            let entries = book.entries(parts);
            control.share(SharedNews { parts, entries });
        }
        *sharing.book.borrow_mut() = Some(book);
        *sharing.seen.borrow_mut() = Some(self.settings.borrow().clone());
    }

    pub(super) fn note_a_lost_file(&self) {
        self.machines.sharing.file_was_lost.set(true);
    }

    fn parts_that_may_arrive(&self, parts: SharedParts) -> SharedParts {
        SharedParts {
            prices: parts.prices && !self.has_an_unfinished_row(),
            ..parts
        }
    }

    fn has_an_unfinished_row(&self) -> bool {
        if self.pending.running() {
            return true;
        }
        let shows_prices = self
            .shown()
            .is_some_and(|window| window.get_page() == AppPage::Prices);
        let built_from = self.built_from.borrow();
        let has_an_error = || self.errors.borrow().iter().any(|error| !error.is_empty());
        let has_no_price_yet = |row: &PriceRow| row.added && !built_from.contains_key(&row.model);
        shows_prices && (has_an_error() || self.rows.borrow().iter().any(has_no_price_yet))
    }

    fn opened_book(&self) -> SharedBook {
        let opened = self.machines.sharing.book.borrow().clone();
        opened.unwrap_or_else(|| self.machines.control.stored_book())
    }

    fn switch_sharing(&self, parts: SharedParts, on: bool) {
        let machines = if on {
            self.machines_unlike_this_one(parts)
        } else {
            Vec::new()
        };
        if !machines.is_empty() {
            self.ask(Question::Whose { parts, machines });
            return;
        }
        if on {
            let mut book = self.opened_book();
            book.forget_lost(&self.settings.borrow(), parts);
            *self.machines.sharing.book.borrow_mut() = Some(book);
        }
        self.turn_sharing(parts, on);
    }

    fn turn_sharing(&self, parts: SharedParts, on: bool) {
        self.change_sync(|sync| {
            if parts.settings {
                sync.share_settings = on;
            }
            if parts.prices {
                sync.share_prices = on;
            }
        });
        self.keep_shared();
        self.refresh_machines();
    }

    fn machines_unlike_this_one(&self, parts: SharedParts) -> Vec<MachineCopy> {
        let settings = self.settings.borrow();
        let copies = self.machines.control.copies().into_iter();
        let unlike = copies.filter(|copy| {
            if parts.prices {
                copy.differing_prices > 0
            } else {
                differs_from(&settings, &copy.shared.entries, parts)
            }
        });
        unlike.collect()
    }

    fn offer_prices_of(&self, machine: &str) {
        let mut copies = self.machines.control.copies().into_iter();
        if let Some(copy) = copies.find(|copy| is_same_machine(&copy.name, machine)) {
            self.ask(Question::TakePrices(copy));
        }
    }

    fn ask(&self, question: Question) {
        let own_name = self.settings.borrow().sync.name.clone().unwrap_or_default();
        self.show_question(question.view(&own_name));
        *self.machines.sharing.question.borrow_mut() = Some(question);
    }

    pub(super) fn forget_question(&self) {
        self.machines.sharing.question.take();
        self.show_question(ShareQuestionView::default());
    }

    fn show_question(&self, view: ShareQuestionView) {
        if let Some(window) = self.shown() {
            state(&window).set_share_question(view);
        }
    }

    fn answer(&self, index: i32) {
        let question = self.machines.sharing.question.take();
        self.forget_question();
        match (question, usize::try_from(index)) {
            (Some(Question::TakePrices(machine)), Ok(0)) => {
                self.take_prices_of(&self.newest(machine, SharedParts::PRICES));
            }
            (Some(Question::Whose { parts, machines }), Ok(chosen)) => {
                let newest = |machine| self.newest(machine, parts);
                let machines: Vec<MachineCopy> = machines.into_iter().map(newest).collect();
                self.start_from(chosen, parts, &machines);
            }
            _ => {}
        }
    }

    fn newest(&self, asked: MachineCopy, parts: SharedParts) -> MachineCopy {
        let mut copies = self.machines.control.copies().into_iter();
        let newer = copies.find(|copy| {
            let has_told = if parts.prices {
                copy.prices.is_some()
            } else {
                copy.shared.parts.settings
            };
            has_told && is_same_machine(&copy.name, &asked.name)
        });
        newer.unwrap_or(asked)
    }

    fn take_prices_of(&self, machine: &MachineCopy) {
        if let Err(error) = self.adopt(self.taken(machine, SharedParts::PRICES)) {
            return self.show_unsaved(&error);
        }
        let is_shared = self.settings.borrow().sync.share_prices;
        self.machines.sharing.own_prices_win.set(is_shared);
        let name = &machine.name;
        self.set_status(&format!("✓ Prices are taken from {name}"), true);
        self.keep_shared();
        self.refresh_machines();
    }

    fn start_from(&self, chosen: usize, parts: SharedParts, machines: &[MachineCopy]) {
        let before = self.settings.borrow().clone();
        if let Some(other) = chosen.checked_sub(1) {
            let Some(machine) = machines.get(other) else {
                return;
            };
            if let Err(error) = self.adopt(self.taken(machine, parts)) {
                return self.show_unsaved(&error);
            }
        }
        self.claim(parts, &before, machines);
        self.turn_sharing(parts, true);
    }

    fn claim(&self, parts: SharedParts, before: &Settings, machines: &[MachineCopy]) {
        let mut book = self.opened_book();
        book.merge(&undated_entries(before, parts), parts);
        for machine in self.machines.control.copies().iter().chain(machines) {
            book.merge(&machine.shared.entries, parts);
            let theirs = with_prices_of(machine, Settings::default());
            book.merge(&undated_entries(&theirs, SharedParts::PRICES), parts);
        }
        book.claim(&self.settings.borrow(), parts, self.machines.control.now());
        *self.machines.sharing.book.borrow_mut() = Some(book);
    }

    fn taken(&self, machine: &MachineCopy, parts: SharedParts) -> Settings {
        let settings = self.settings.borrow().clone();
        if parts.prices {
            with_prices_of(machine, settings)
        } else {
            taken_from(&settings, &machine.shared.entries, parts)
        }
    }

    fn show_unsaved(&self, error: &io::Error) {
        self.set_status(&format!("Not saved: {error}"), false);
    }

    fn adopt(&self, next: Settings) -> io::Result<()> {
        let before = self.settings.borrow().clone();
        if next == before {
            return Ok(());
        }
        if let Some(path) = self.settings_file.as_deref() {
            magic_island_store::save_shared(path, &before, &next)?;
        }
        *self.settings.borrow_mut() = next;
        self.show_adopted(&before);
        Ok(())
    }

    fn show_adopted(&self, before: &Settings) {
        let mut settings = self.settings.borrow().clone();
        for choice in CHOICES {
            let index = choice.index_in(&mut settings);
            self.speed.choices().set_index(choice.key(), index);
        }
        self.speed.set_shown(settings.show_speed);
        self.speed.set_agents(settings.agents.clone());
        self.island.set_hidden_limits(settings.panel_limits.clone());
        self.island
            .apply_palette(&ring_palette::for_settings(&settings));
        let window = self.shown();
        if let Some(window) = &window {
            state(window).set_show_speed(i32::from(settings.show_speed));
            self.show_rings(window);
        }
        self.refresh_choice_rows();
        self.show_grok_name();
        self.rename_limits_sources();
        self.refresh_limit_switches();
        self.limits_reported(&self.latest_limit_groups());
        if settings.prices != before.prices || settings.model_groups != before.model_groups {
            let _ = self
                .data_events
                .send(DataEvent::Prices(self.price_settings()));
            if window.is_some() {
                self.rebuild();
            }
        }
        self.wake_data_loop();
        self.redraw_collapsed();
        self.redraw_rings();
        self.recount_machines();
        let shown_again = |provider: &Provider| {
            settings.agents.limits_shown(*provider) && !before.agents.limits_shown(*provider)
        };
        if Provider::ALL.iter().any(shown_again) {
            self.request_limits_refresh();
        }
    }
}
