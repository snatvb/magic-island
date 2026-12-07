use magic_island_core::settings::{
    Choice, LIMIT_RING, LimitRingMode, OUTER_RING, OuterRing, SHARE_WINDOW, ShareWindow, TIME_MARK,
    TimeMark,
};

use super::super::{SettingsPanel, state};

impl SettingsPanel {
    pub(in super::super) fn set_limit_ring(&self, mode: LimitRingMode) {
        self.choose(&LIMIT_RING, mode, |rings, mode| {
            rings.switches.speed.choices().set(&LIMIT_RING, mode);
        });
        if let Some(window) = self.shown() {
            state(&window).set_limit_ring(i32::from(mode.index()));
            state(&window).set_outer_ring_dimmed(mode != LimitRingMode::Both);
        }
        self.redraw_collapsed();
    }

    pub(in super::super) fn set_outer_ring(&self, outer: OuterRing) {
        self.choose(&OUTER_RING, outer, |rings, outer| {
            rings.switches.speed.choices().set(&OUTER_RING, outer);
        });
        if let Some(window) = self.shown() {
            state(&window).set_outer_ring(i32::from(outer.index()));
        }
        self.redraw_collapsed();
    }

    pub(in super::super) fn set_time_mark(&self, mark: TimeMark) {
        self.choose(&TIME_MARK, mark, |rings, mark| {
            rings.switches.speed.choices().set(&TIME_MARK, mark);
        });
        if let Some(window) = self.shown() {
            state(&window).set_time_mark(i32::from(mark.index()));
        }
        self.redraw_collapsed();
    }

    pub(in super::super) fn set_share_window(&self, window: ShareWindow) {
        self.choose(&SHARE_WINDOW, window, |rings, window| {
            rings.switches.speed.choices().set(&SHARE_WINDOW, window);
        });
        if let Some(shown) = self.shown() {
            state(&shown).set_share_window(i32::from(window.index()));
        }
        self.wake_data_loop();
        self.redraw_rings();
    }
}
