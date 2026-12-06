mod update_check;

use std::rc::Rc;
use std::sync::atomic::Ordering;

use magic_island_core::period::Period;
use magic_island_core::settings::{
    Choice, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSize, IslandSpeedMode, LIMIT_RING,
    LIMITS_FROM, LimitRingMode, LimitsFrom, OUTER_RING, OuterRing, PERIOD, ROW_SPEED_WINDOW,
    SHARE_PERIOD, SHARE_RINGS, Settings, SharePeriod, ShareRings, SpeedWindow, Stored, TIME_MARK,
    TimeMark, labels,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{SettingsPanel, ShareRingsHandle, state};
use crate::config;
use crate::data::DataEvent;
use crate::font;
use crate::island_size;
use crate::placement::replace_from_settings;
use crate::platform::{ISLAND_SIZES, font_families};
use crate::{AppFont, AppWindow};

pub(super) fn speed_dimming(settings: &Settings) -> (bool, bool, bool) {
    let off = !settings.show_speed;
    (off, off, off)
}

impl SettingsPanel {
    pub(super) fn bind_choices(self: &Rc<Self>, window: &AppWindow) {
        self.bind_choice(
            window,
            &PERIOD,
            |window, value| state(window).set_period(value),
            |window, options| state(window).set_period_options(options),
            |window, callback| state(window).on_period_changed(callback),
            SettingsPanel::set_period,
        );
        self.bind_choice(
            window,
            &SHARE_RINGS,
            |window, value| state(window).set_share_rings(value),
            |window, options| state(window).set_share_rings_options(options),
            |window, callback| state(window).on_share_rings_changed(callback),
            SettingsPanel::set_share_rings,
        );
        state(window)
            .set_share_period_dimmed(self.settings.borrow().share_rings == ShareRings::Off);
        self.bind_choice(
            window,
            &SHARE_PERIOD,
            |window, value| state(window).set_share_period(value),
            |window, options| state(window).set_share_period_options(options),
            |window, callback| state(window).on_share_period_changed(callback),
            SettingsPanel::set_share_period,
        );
        self.bind_choice(
            window,
            &LIMITS_FROM,
            |window, value| state(window).set_limits_from(value),
            |window, options| state(window).set_limits_from_options(options),
            |window, callback| state(window).on_limits_from_changed(callback),
            SettingsPanel::set_limits_from,
        );
        self.bind_choice(
            window,
            &LIMIT_RING,
            |window, value| state(window).set_limit_ring(value),
            |window, options| state(window).set_limit_ring_options(options),
            |window, callback| state(window).on_limit_ring_changed(callback),
            SettingsPanel::set_limit_ring,
        );
        state(window)
            .set_outer_ring_dimmed(self.settings.borrow().limit_ring != LimitRingMode::Both);
        self.bind_choice(
            window,
            &OUTER_RING,
            |window, value| state(window).set_outer_ring(value),
            |window, options| state(window).set_outer_ring_options(options),
            |window, callback| state(window).on_outer_ring_changed(callback),
            SettingsPanel::set_outer_ring,
        );
        self.bind_choice(
            window,
            &TIME_MARK,
            |window, value| state(window).set_time_mark(value),
            |window, options| state(window).set_time_mark_options(options),
            |window, callback| state(window).on_time_mark_changed(callback),
            SettingsPanel::set_time_mark,
        );
        state(window).set_show_speed(i32::from(self.settings.borrow().show_speed));
        let for_speed = Rc::clone(self);
        state(window).on_show_speed_changed(move |index| {
            for_speed.set_show_speed(index != 0);
        });
        self.bind_choice(
            window,
            &ISLAND_SPEED_MODE,
            |window, value| state(window).set_island_speed_mode(value),
            |window, options| state(window).set_island_speed_mode_options(options),
            |window, callback| state(window).on_island_speed_mode_changed(callback),
            SettingsPanel::set_island_speed_mode,
        );
        self.repaint_speed_dimming(window);
        self.bind_choice(
            window,
            &ISLAND_SPEED_WINDOW,
            |window, value| state(window).set_island_window(value),
            |window, options| state(window).set_island_window_options(options),
            |window, callback| state(window).on_island_window_changed(callback),
            SettingsPanel::set_island_speed_window,
        );
        self.bind_choice(
            window,
            &ROW_SPEED_WINDOW,
            |window, value| state(window).set_row_window(value),
            |window, options| state(window).set_row_window_options(options),
            |window, callback| state(window).on_row_window_changed(callback),
            SettingsPanel::set_row_speed_window,
        );
        self.bind_island_size(window);
        self.bind_font(window);
        self.bind_rings(window);
        self.bind_update_check(window);
    }

    fn bind_choice<C: Choice>(
        self: &Rc<Self>,
        window: &AppWindow,
        stored: &'static Stored<C>,
        set_selected: fn(&AppWindow, i32),
        set_options: fn(&AppWindow, ModelRc<SharedString>),
        register: impl FnOnce(&AppWindow, Box<dyn FnMut(i32)>),
        on_choice: fn(&SettingsPanel, C),
    ) {
        set_options(window, options_model(labels::<C>()));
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
        if let Some(island) = self.island.upgrade() {
            island.global::<AppFont>().set_family(text);
        }
    }

    pub(crate) fn apply_font_to_window(&self, window: &AppWindow) {
        let Some(island) = self.island.upgrade() else {
            return;
        };
        window
            .global::<AppFont>()
            .set_family(island.global::<AppFont>().get_family());
    }

    fn save_font_choice(&self, family: Option<&str>) {
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_font(path, family));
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
        let Some(island) = self.island.upgrade() else {
            return;
        };
        let settings = self.settings.borrow();
        let Some(scale) = island_size::apply(&island, &settings) else {
            return;
        };
        replace_from_settings(&island, &self.placed, &settings.position, scale);
    }

    fn save_island_size_choice(&self, size: IslandSize) {
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_island_size(path, size));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
    }

    pub(super) fn set_share_rings(&self, rings: ShareRings) {
        self.rings
            .switches
            .rings
            .store(rings.index(), Ordering::Relaxed);
        self.settings.borrow_mut().share_rings = rings;
        self.save_share_choices();
        if let Some(window) = self.shown() {
            state(&window).set_share_rings(i32::from(rings.index()));
            state(&window).set_share_period_dimmed(rings == ShareRings::Off);
        }
        self.redraw_rings();
    }

    pub(super) fn set_share_period(&self, period: SharePeriod) {
        self.rings
            .switches
            .period
            .store(period.index(), Ordering::Relaxed);
        self.settings.borrow_mut().share_period = period;
        self.save_share_choices();
        if let Some(window) = self.shown() {
            state(&window).set_share_period(i32::from(period.index()));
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

    pub(super) fn set_limit_ring(&self, mode: LimitRingMode) {
        self.choose(&LIMIT_RING, mode, |rings, mode| {
            rings
                .switches
                .limit_ring
                .store(mode.index(), Ordering::Relaxed);
        });
        if let Some(window) = self.shown() {
            state(&window).set_limit_ring(i32::from(mode.index()));
            state(&window).set_outer_ring_dimmed(mode != LimitRingMode::Both);
        }
        self.redraw_collapsed();
    }

    pub(super) fn set_outer_ring(&self, outer: OuterRing) {
        self.choose(&OUTER_RING, outer, |rings, outer| {
            rings
                .switches
                .outer_ring
                .store(outer.index(), Ordering::Relaxed);
        });
        if let Some(window) = self.shown() {
            state(&window).set_outer_ring(i32::from(outer.index()));
        }
        self.redraw_collapsed();
    }

    pub(super) fn set_time_mark(&self, mark: TimeMark) {
        self.choose(&TIME_MARK, mark, |rings, mark| {
            rings
                .switches
                .time_mark
                .store(mark.index(), Ordering::Relaxed);
        });
        if let Some(window) = self.shown() {
            state(&window).set_time_mark(i32::from(mark.index()));
        }
        self.redraw_collapsed();
    }

    fn set_show_speed(&self, show_speed: bool) {
        self.rings.switches.speed.set_shown(show_speed);
        self.settings.borrow_mut().show_speed = show_speed;
        self.save_show_speed_choice();
        if let Some(window) = self.shown() {
            state(&window).set_show_speed(i32::from(show_speed));
            self.repaint_speed_dimming(&window);
        }
        self.wake_data_loop();
        self.redraw_collapsed();
        self.redraw_rings();
    }

    fn repaint_speed_dimming(&self, window: &AppWindow) {
        let (mode_dimmed, island_dimmed, row_dimmed) = speed_dimming(&self.settings.borrow());
        state(window).set_island_speed_mode_dimmed(mode_dimmed);
        state(window).set_island_window_dimmed(island_dimmed);
        state(window).set_row_window_dimmed(row_dimmed);
    }

    pub(super) fn set_island_speed_mode(&self, mode: IslandSpeedMode) {
        self.choose(&ISLAND_SPEED_MODE, mode, |rings, mode| {
            rings.switches.speed.set_mode(mode);
        });
        if let Some(window) = self.shown() {
            state(&window).set_island_speed_mode(i32::from(mode.index()));
            self.repaint_speed_dimming(&window);
        }
        self.wake_data_loop();
        self.redraw_collapsed();
    }

    fn set_period(&self, period: Period) {
        self.choose(&PERIOD, period, |rings, period| {
            rings.switches.speed.set_period(period);
        });
        if let Some(window) = self.shown() {
            state(&window).set_period(i32::from(self.rings.switches.speed.period().index()));
        }
        self.wake_data_loop();
    }

    fn set_limits_from(&self, source: LimitsFrom) {
        self.choose(&LIMITS_FROM, source, |rings, source| {
            rings.switches.speed.set_limits_from(source);
        });
        if let Some(window) = self.shown() {
            state(&window).set_limits_from(i32::from(source.index()));
        }
        self.wake_data_loop();
    }

    fn set_island_speed_window(&self, speed: SpeedWindow) {
        self.choose(&ISLAND_SPEED_WINDOW, speed, |rings, speed| {
            rings.switches.speed.set_island(speed);
        });
        if let Some(window) = self.shown() {
            state(&window).set_island_window(i32::from(speed.index()));
        }
        self.wake_data_loop();
    }

    fn set_row_speed_window(&self, speed: SpeedWindow) {
        self.choose(&ROW_SPEED_WINDOW, speed, |rings, speed| {
            rings.switches.speed.set_row(speed);
        });
        if let Some(window) = self.shown() {
            state(&window).set_row_window(i32::from(speed.index()));
        }
        self.wake_data_loop();
    }

    fn wake_data_loop(&self) {
        let _ = self.data_events.send(DataEvent::ViewChanged);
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
