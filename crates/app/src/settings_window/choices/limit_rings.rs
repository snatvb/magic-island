use std::sync::atomic::Ordering;

use magic_island_core::settings::{
    Choice, LIMIT_RING, LimitRingMode, OUTER_RING, OuterRing, SHARE_WINDOW, ShareWindow, TIME_MARK,
    TimeMark,
};

use super::super::{SettingsPanel, state};

impl SettingsPanel {
    pub(in super::super) fn set_limit_ring(&self, mode: LimitRingMode) {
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

    pub(in super::super) fn set_outer_ring(&self, outer: OuterRing) {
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

    pub(in super::super) fn set_time_mark(&self, mark: TimeMark) {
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

    pub(in super::super) fn set_share_window(&self, window: ShareWindow) {
        self.choose(&SHARE_WINDOW, window, |rings, window| {
            rings
                .switches
                .share_window
                .store(window.index(), Ordering::Relaxed);
        });
        if let Some(shown) = self.shown() {
            state(&shown).set_share_window(i32::from(window.index()));
        }
        self.redraw_rings();
    }
}
