use std::rc::Rc;

use magic_island_settings::{
    AnyChoice, CHOICES, Choice, CountedMachines, GROK_NAME, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW,
    LIMITS_FROM, LimitRingMode, LimitsFrom, MACHINES_LOOK, OUTER_RING, RING_CACHE_READS,
    ROW_SPEED_WINDOW, SHARE_PERIOD, SHARE_RINGS, Settings, ShareRings,
};
use magic_island_shared::screen::IslandSize;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{SettingsPanel, state};
use crate::{AppFont, AppWindow, ChoiceView};
use magic_island_protocol::DataEvent;
use magic_island_ui_kit::font_choice as font;
use magic_island_ui_kit::island_size;
use magic_island_ui_kit::platform::{ISLAND_SIZES, font_families};

pub(super) fn dimmed(key: &str, settings: &Settings) -> bool {
    if key == SHARE_PERIOD.key || key == RING_CACHE_READS.key {
        settings.share_rings == ShareRings::Off
    } else if key == OUTER_RING.key {
        settings.limit_ring != LimitRingMode::Both
    } else if key == MACHINES_LOOK.key {
        settings.machines_in_rows == CountedMachines::Own
    } else if [
        ISLAND_SPEED_MODE.key,
        ISLAND_SPEED_WINDOW.key,
        ROW_SPEED_WINDOW.key,
    ]
    .contains(&key)
    {
        !settings.show_speed
    } else {
        false
    }
}

fn registered(key: &str) -> Option<&'static dyn AnyChoice> {
    CHOICES.iter().copied().find(|choice| choice.key() == key)
}

fn option_labels(choice: &dyn AnyChoice, settings: &Settings) -> Vec<String> {
    if choice.key() != LIMITS_FROM.key {
        return choice.labels();
    }
    LimitsFrom::ALL
        .iter()
        .map(|source| source.shown_as(settings.grok_name).to_string())
        .collect()
}

fn choice_view(choice: &dyn AnyChoice, settings: &mut Settings) -> ChoiceView {
    ChoiceView {
        key: choice.key().into(),
        selected: i32::from(choice.index_in(settings)),
        options: options_model(option_labels(choice, settings)),
        dimmed: dimmed(choice.key(), settings),
    }
}

impl SettingsPanel {
    pub(super) fn bind_choices(self: &Rc<Self>, window: &AppWindow) {
        let mut settings = self.settings.borrow().clone();
        let views: Vec<ChoiceView> = CHOICES
            .iter()
            .map(|choice| choice_view(*choice, &mut settings))
            .collect();
        self.choice_views.set_vec(views);
        state(window).set_choices(ModelRc::from(self.choice_views.clone()));
        let for_choice = Rc::clone(self);
        state(window).on_choice_changed(move |key, index| {
            for_choice.choose_index(key.as_str(), index);
        });
        state(window).set_show_speed(i32::from(self.settings.borrow().show_speed));
        let for_speed = Rc::clone(self);
        state(window).on_show_speed_changed(move |index| {
            for_speed.set_show_speed(index != 0);
        });
        self.bind_island_size(window);
        self.bind_font(window);
        self.bind_rings(window);
    }

    pub(super) fn choose_index(&self, key: &str, index: i32) {
        let Some(choice) = registered(key) else {
            return;
        };
        let Ok(index) = u8::try_from(index) else {
            return;
        };
        if choice.word_at(index).is_none() {
            return;
        }
        choice.set_index(&mut self.settings.borrow_mut(), index);
        self.speed.choices().set_index(key, index);
        let changes = self.written_together(key, choice, index);
        self.save_choices_to_file(&changes);
        self.refresh_choice_rows();
        if key == GROK_NAME.key {
            self.show_grok_name();
            self.rename_limits_sources();
        }
        let refresh = choice.refresh();
        if refresh.wakes_data() {
            self.wake_data_loop();
        }
        if refresh.redraws() {
            self.redraw_collapsed();
            self.redraw_rings();
        }
        if refresh.recounts() {
            self.recount_machines();
        }
    }

    fn written_together(
        &self,
        key: &str,
        choice: &'static dyn AnyChoice,
        index: u8,
    ) -> Vec<(&'static dyn AnyChoice, u8)> {
        if key == SHARE_RINGS.key || key == SHARE_PERIOD.key {
            let settings = self.settings.borrow();
            let pair: [(&'static dyn AnyChoice, u8); 2] = [
                (&SHARE_RINGS, settings.share_rings.index()),
                (&SHARE_PERIOD, settings.share_period.index()),
            ];
            pair.to_vec()
        } else {
            vec![(choice, index)]
        }
    }

    fn save_choices_to_file(&self, changes: &[(&dyn AnyChoice, u8)]) {
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_choices(path, changes));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    pub(super) fn refresh_choice_rows(&self) {
        let mut settings = self.settings.borrow().clone();
        for row in 0..self.choice_views.row_count() {
            let Some(mut view) = self.choice_views.row_data(row) else {
                continue;
            };
            let Some(choice) = registered(view.key.as_str()) else {
                continue;
            };
            view.selected = i32::from(choice.index_in(&mut settings));
            view.dimmed = dimmed(choice.key(), &settings);
            self.choice_views.set_row_data(row, view);
        }
    }

    pub(super) fn rename_limits_sources(&self) {
        let settings = self.settings.borrow().clone();
        let row = self
            .choice_views
            .iter()
            .position(|view| view.key == LIMITS_FROM.key);
        let Some(row) = row else {
            return;
        };
        if let Some(mut view) = self.choice_views.row_data(row) {
            view.options = options_model(option_labels(&LIMITS_FROM, &settings));
            self.choice_views.set_row_data(row, view);
        }
    }

    fn bind_island_size(self: &Rc<Self>, window: &AppWindow) {
        state(window).set_island_size_options(options_model(island_size_labels()));
        if let Some(index) =
            offered_index(island_size::resolved(self.settings.borrow().island_size))
        {
            state(window).set_island_size(index);
        }
        let for_size = Rc::clone(self);
        state(window).on_island_size_changed(move |index| {
            if let Some(size) = island_size_at(index) {
                for_size.set_island_size(size);
            }
        });
    }

    fn bind_font(self: &Rc<Self>, window: &AppWindow) {
        let installed = font_families();
        state(window).set_font_options(options_model(font::option_labels(&installed)));
        state(window).set_font_index(font::selected_index(
            self.settings.borrow().font.as_deref(),
            &installed,
        ));
        let weak = window.as_weak();
        let for_font = Rc::clone(self);
        state(window).on_font_chosen(move |index| {
            if let Some(window) = weak.upgrade() {
                for_font.choose_font(&window, index);
            }
        });
    }

    fn choose_font(&self, window: &AppWindow, index: i32) {
        let options = font_options(window);
        let Some(saved) = font::saved_for_choice(index, &options) else {
            return;
        };
        let family = font::resolved(saved.as_deref(), font::installed(&options));
        self.settings.borrow_mut().font = saved.clone();
        self.save_font_choice(saved.as_deref());
        self.set_font_family(window, family.as_deref());
    }

    fn set_font_family(&self, window: &AppWindow, family: Option<&str>) {
        let text = font::slint_text(family);
        window.global::<AppFont>().set_family(text.clone());
        self.island.set_font_family(text);
    }

    pub(crate) fn apply_font_to_window(&self, window: &AppWindow) {
        if let Some(family) = self.island.font_family() {
            window.global::<AppFont>().set_family(family);
        }
    }

    fn save_font_choice(&self, family: Option<&str>) {
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_font(path, family));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    fn set_island_size(&self, size: IslandSize) {
        self.settings.borrow_mut().island_size = Some(size);
        self.save_island_size_choice(size);
        self.apply_island_size();
        if let (Some(window), Some(index)) = (self.shown(), offered_index(size)) {
            state(&window).set_island_size(index);
        }
        self.redraw_collapsed();
    }

    fn apply_island_size(&self) {
        self.island.apply_size(&self.settings.borrow());
    }

    fn save_island_size_choice(&self, size: IslandSize) {
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_island_size(path, size));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    pub(super) fn redraw_rings(&self) {
        self.island.redraw_rings();
    }

    fn set_show_speed(&self, show_speed: bool) {
        self.speed.set_shown(show_speed);
        self.settings.borrow_mut().show_speed = show_speed;
        self.save_show_speed_choice();
        if let Some(window) = self.shown() {
            state(&window).set_show_speed(i32::from(show_speed));
        }
        self.refresh_choice_rows();
        self.wake_data_loop();
        self.redraw_collapsed();
        self.redraw_rings();
    }

    pub(super) fn wake_data_loop(&self) {
        let _ = self.data_events.send(DataEvent::ViewChanged);
    }

    fn save_show_speed_choice(&self) {
        let settings = self.settings.borrow();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_show_speed(path, settings.show_speed));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    pub(super) fn redraw_collapsed(&self) {
        self.island.redraw_collapsed();
    }
}

pub(super) fn options_model(labels: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from(
        labels
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<SharedString>>(),
    )))
}

fn font_options(window: &AppWindow) -> Vec<String> {
    state(window)
        .get_font_options()
        .iter()
        .map(|option| option.to_string())
        .collect()
}

fn island_size_labels() -> Vec<String> {
    ISLAND_SIZES
        .iter()
        .map(|size| size.label().to_string())
        .collect()
}

fn offered_index(size: IslandSize) -> Option<i32> {
    let index = ISLAND_SIZES.iter().position(|offered| *offered == size)?;
    i32::try_from(index).ok()
}

fn island_size_at(index: i32) -> Option<IslandSize> {
    let position = usize::try_from(index).ok()?;
    ISLAND_SIZES.get(position).copied()
}
