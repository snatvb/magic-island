use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use magic_island_core::period::Period;
use magic_island_core::settings::{
    Choice, ISLAND_SPEED_DEFAULT, IslandSpeedMode, LimitsFrom, ROW_SPEED_DEFAULT, Settings,
    ShareWindow, SpeedWindow, SpeedWindows,
};

#[derive(Clone, Debug)]
pub struct SpeedWindowSwitches {
    island: Arc<AtomicU8>,
    row: Arc<AtomicU8>,
    mode: Arc<AtomicU8>,
    shown: Arc<AtomicBool>,
    period: Arc<AtomicU8>,
    limits_from: Arc<AtomicU8>,
    share_window: Arc<AtomicU8>,
}

impl SpeedWindowSwitches {
    pub fn new(island: SpeedWindow, row: SpeedWindow) -> SpeedWindowSwitches {
        SpeedWindowSwitches {
            island: Arc::new(AtomicU8::new(island.index())),
            row: Arc::new(AtomicU8::new(row.index())),
            mode: Arc::new(AtomicU8::new(IslandSpeedMode::default().index())),
            shown: Arc::new(AtomicBool::new(false)),
            period: Arc::new(AtomicU8::new(Period::default().index())),
            limits_from: Arc::new(AtomicU8::new(LimitsFrom::default().index())),
            share_window: Arc::new(AtomicU8::new(ShareWindow::default().index())),
        }
    }

    pub fn from_settings(settings: &Settings) -> SpeedWindowSwitches {
        SpeedWindowSwitches {
            island: Arc::new(AtomicU8::new(settings.island_speed_window.index())),
            row: Arc::new(AtomicU8::new(settings.row_speed_window.index())),
            mode: Arc::new(AtomicU8::new(settings.island_speed_mode.index())),
            shown: Arc::new(AtomicBool::new(settings.show_speed)),
            period: Arc::new(AtomicU8::new(settings.period.index())),
            limits_from: Arc::new(AtomicU8::new(settings.limits_from.index())),
            share_window: Arc::new(AtomicU8::new(settings.share_window.index())),
        }
    }

    pub fn island(&self) -> SpeedWindow {
        SpeedWindow::from_index_or(self.island.load(Ordering::Relaxed), ISLAND_SPEED_DEFAULT)
    }

    pub fn row(&self) -> SpeedWindow {
        SpeedWindow::from_index_or(self.row.load(Ordering::Relaxed), ROW_SPEED_DEFAULT)
    }

    pub fn mode(&self) -> IslandSpeedMode {
        IslandSpeedMode::from_index(self.mode.load(Ordering::Relaxed))
    }

    pub fn set_mode(&self, mode: IslandSpeedMode) {
        self.mode.store(mode.index(), Ordering::Relaxed);
    }

    pub fn set_island(&self, window: SpeedWindow) {
        self.island.store(window.index(), Ordering::Relaxed);
    }

    pub fn set_row(&self, window: SpeedWindow) {
        self.row.store(window.index(), Ordering::Relaxed);
    }

    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.store(shown, Ordering::Relaxed);
    }

    pub fn period(&self) -> Period {
        Period::from_index_or(self.period.load(Ordering::Relaxed), Period::default())
    }

    pub fn set_period(&self, period: Period) {
        self.period.store(period.index(), Ordering::Relaxed);
    }

    pub fn limits_from(&self) -> LimitsFrom {
        LimitsFrom::from_index_or(
            self.limits_from.load(Ordering::Relaxed),
            LimitsFrom::default(),
        )
    }

    pub fn set_limits_from(&self, source: LimitsFrom) {
        self.limits_from.store(source.index(), Ordering::Relaxed);
    }

    pub fn share_window(&self) -> ShareWindow {
        ShareWindow::from_index(self.share_window.load(Ordering::Relaxed))
    }

    pub fn set_share_window(&self, window: ShareWindow) {
        self.share_window.store(window.index(), Ordering::Relaxed);
    }

    pub fn windows(&self) -> SpeedWindows {
        SpeedWindows {
            island: self.island(),
            row: self.row(),
        }
    }
}

impl From<SpeedWindows> for SpeedWindowSwitches {
    fn from(windows: SpeedWindows) -> SpeedWindowSwitches {
        SpeedWindowSwitches::new(windows.island, windows.row)
    }
}

impl Default for SpeedWindowSwitches {
    fn default() -> SpeedWindowSwitches {
        SpeedWindowSwitches::from(SpeedWindows::default())
    }
}
