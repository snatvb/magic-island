use super::test_support::{TempDir, moved_position, path, read_back, tmp_files};
use super::*;
use std::fs;

use chrono::Utc;

use magic_island_settings::{
    Choice, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING, LimitRingMode,
    OUTER_RING, OuterRing, Position, ROW_SPEED_WINDOW, SHARE_PERIOD, SHARE_RINGS, SharePeriod,
    ShareRings, SpeedWindow, Stored,
};

mod atomic;
mod instance;
mod ledger;
mod save;
mod settings;
