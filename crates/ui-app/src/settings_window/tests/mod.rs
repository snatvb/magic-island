use super::*;
use crate::app_window::Page;
use crate::island_link_tests::{IslandParts, SyncOff, link_from, panel_on_island};
use crate::test_prices::test_prices;
use crate::{PriceSource, TagTone};
use chrono::{DateTime, Utc};
use magic_island_agent_opencode::{OpenCodeAnswer, OpenCodeStore};
use magic_island_island::{Collapsed, LimitRing, LimitRings, build_snapshot};
use magic_island_pricing::DEFAULT_TIER_THRESHOLD;
use magic_island_pricing::ModelPrice;
use magic_island_pricing::PriceOverride;
use magic_island_pricing::PriceSettings;
use magic_island_pricing::TokenUsage;
use magic_island_protocol::Clock;
use magic_island_protocol::SpeedWindowSwitches;
use magic_island_settings::{
    Choice, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING, LIMITS_FROM,
    LimitRingMode, LimitsFrom, OUTER_RING, OuterRing, PERIOD, Placement, Position,
    ROW_SPEED_WINDOW, SHARE_PERIOD, SHARE_RINGS, SharePeriod, ShareRings, SpeedWindow,
    SpeedWindows, TIME_MARK, TimeMark,
};
use magic_island_shared::screen::IslandSize;
use magic_island_ui_island::IslandWindow;
use magic_island_ui_island::bridge;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};
use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

const SIDEBAR_WIDTH: u32 = 160;
use std::sync::mpsc;

mod agents;
mod autosave;
mod choice_redraw;
mod choice_registry;
mod font;
mod group_cleanup;
mod group_join;
mod group_prices;
mod groups;
mod hand_edits;
mod island_redraw;
mod island_size;
mod limit_alerts;
mod link;
mod link_grid;
mod link_grid_cells;
mod machines;
mod notch;
mod opencode_add;
mod overrun;
mod panel_limits;
mod period;
mod price_list;
mod prices;
mod removal;
mod reset_share;
mod ring_preview;
mod rings;
mod segments;
mod speed_hold;
mod speed_window;
mod tiers;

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
        cache_read: Some(cache_read),
        cache_write_5m: Some(cache_write_5m),
        cache_write_1h: Some(cache_write_1h),
        long_context: None,
    }
}

fn seen(models: &[&str]) -> BTreeSet<String> {
    models.iter().map(|model| model.to_string()).collect()
}

fn custom_price(override_: &PriceOverride) -> &ModelPrice {
    match override_ {
        PriceOverride::Custom { price, .. } => price,
        other => panic!("expected a custom price, got {other:?}"),
    }
}

fn row_with(model: &str, custom: bool, fields: [&str; FIELDS]) -> PriceRow {
    PriceRow {
        model: model.to_string(),
        source: if custom {
            Source::Custom { origin: None }
        } else {
            Source::BuiltIn
        },
        builtin: String::new(),
        unpriced: false,
        priced_by_agent: false,
        added: false,
        removable: false,
        fields: fields.map(str::to_string),
        long_context: false,
        tier_threshold: DEFAULT_TIER_THRESHOLD.to_string(),
        tier_fields: ["0"; FIELDS].map(str::to_string),
        based_options: Vec::new(),
        members: Vec::new(),
        member_options: Vec::new(),
        joining: false,
    }
}

fn rows_for(models: &[&str]) -> Vec<PriceRow> {
    price_rows(
        &seen(models),
        &PriceSettings::default(),
        &test_prices(),
        &BTreeSet::new(),
    )
}

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "magic-island-k4-panel-{name}-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }

    fn file(&self, text: &str) -> PathBuf {
        let path = self.dir.join("settings.toml");
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn snapshot_with(models: &[&str]) -> IslandSnapshot {
    IslandSnapshot {
        period: magic_island_domain::period::Period::default(),
        collapsed: Collapsed::Idle { usd: Some(0.0) },
        live_tokens_per_second: None,
        combined: None,
        rows: Vec::new(),
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
        rings: LimitRings::default(),
        today_usd: 0.0,
        week_usd: 0.0,
        month_usd: None,
        today_models: Vec::new(),
        today_agents: Vec::new(),
        week_models: Vec::new(),
        week_agents: Vec::new(),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models: BTreeSet::new(),
        models_seen: models.iter().map(|model| model.to_string()).collect(),
        reported_models: BTreeSet::new(),
    }
}

fn fixed_clock() -> Clock {
    let at = DateTime::parse_from_rfc3339("2026-12-02T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    Box::new(move || at)
}

fn started_parts() -> IslandParts {
    IslandParts {
        island: slint::Weak::default(),
        placed: Rc::new(Cell::new(None)),
        switches: bridge::DisplaySwitches::new(SpeedWindowSwitches::from_settings(&Settings {
            share_rings: ShareRings::Money,
            share_period: SharePeriod::Week,
            limit_ring: LimitRingMode::Both,
            outer_ring: OuterRing::FiveHour,
            time_mark: TimeMark::On,
            ..Settings::default()
        })),
        clock: fixed_clock(),
        odometers: Rc::new(bridge::IslandOdometers::default()),
    }
}

fn started_island(
    path: &Path,
    settings_file: Option<PathBuf>,
    models: &[&str],
) -> (Rc<SettingsPanel>, mpsc::Receiver<DataEvent>) {
    started_island_priced(path, settings_file, models, test_prices())
}

fn started_island_priced(
    path: &Path,
    settings_file: Option<PathBuf>,
    models: &[&str],
    table: PriceTable,
) -> (Rc<SettingsPanel>, mpsc::Receiver<DataEvent>) {
    let loaded = magic_island_store::load_settings(Some(path));
    let (events, received) = mpsc::channel();
    let latest = Arc::new(Mutex::new(Some(snapshot_with(models))));
    let parts = started_parts();
    let speed = parts.switches.speed.clone();
    let panel = SettingsPanel::new(SettingsPanelParams {
        island: Rc::new(link_from(parts, &latest)),
        settings: Rc::new(RefCell::new(loaded.settings)),
        settings_file,
        data_events: events,
        latest,
        speed,
        table,
        machines: Rc::new(SyncOff),
    });
    (panel, received)
}

fn row_of(panel: &SettingsPanel, model: &str) -> usize {
    panel
        .rows
        .borrow()
        .iter()
        .position(|row| row.model == model)
        .unwrap_or_else(|| panic!("{model} has no row"))
}

fn type_into(panel: &SettingsPanel, model: &str, field: usize, text: &str) {
    let index = row_of(panel, model);
    panel.rows.borrow_mut()[index].fields[field] = text.to_string();
    panel.autosave();
}

fn switch_on(panel: &SettingsPanel, model: &str) {
    let index = row_of(panel, model);
    panel.rows.borrow_mut()[index].source = Source::Custom { origin: None };
    panel.autosave();
}

fn prices_on_disk(path: &Path) -> BTreeMap<String, PriceOverride> {
    Settings::from_toml(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .prices
}

const OPUS_OWN: &str = "[prices.\"acme-large-old\"]\ninput = 5.0\noutput = 25.0\ncache_read = 0.5\ncache_write_5m = 6.25\ncache_write_1h = 10.0\n";
const SONNET_OWN: &str = "[prices.\"acme-medium\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n";

fn hand_edit(path: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "{text}");
    std::fs::write(path, text.replace(from, to)).unwrap();
}

fn click(window: &AppWindow, x: f32, y: f32) {
    let position = slint::LogicalPosition::new(x, y);
    window
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    window.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    window.window().dispatch_event(WindowEvent::PointerExited);
}

fn segment_x(x: f32, width: f32, segments: f32, index: f32) -> f32 {
    x + width * (index + 0.5) / segments
}

const CONTROL_ROW_PX: f32 = 32.0;
const ROW_PROBE_STEP_PX: f32 = CONTROL_ROW_PX / 4.0;

fn find_row_y(from: f32, to: f32, mut clicking_reaches: impl FnMut(f32) -> bool) -> Option<f32> {
    let steps = ((to - from) / ROW_PROBE_STEP_PX) as usize;
    (0..steps)
        .map(|step| from + step as f32 * ROW_PROBE_STEP_PX)
        .find(|&y| clicking_reaches(y))
}

fn speed_mode_segment_x(window: &AppWindow, index: f32) -> f32 {
    segment_x(
        window.get_speed_mode_control_x(),
        window.get_speed_mode_control_width(),
        IslandSpeedMode::ALL.len() as f32,
        index,
    )
}

fn choice_row(window: &AppWindow, key: &str) -> ChoiceView {
    state(window)
        .get_choices()
        .iter()
        .find(|row| row.key.as_str() == key)
        .unwrap_or_else(|| panic!("{key} has no row"))
}

fn choice_selected(window: &AppWindow, key: &str) -> i32 {
    choice_row(window, key).selected
}

fn choice_dimmed(window: &AppWindow, key: &str) -> bool {
    choice_row(window, key).dimmed
}

fn choice_options(window: &AppWindow, key: &str) -> ModelRc<SharedString> {
    choice_row(window, key).options
}

fn set_choice_dimmed(window: &AppWindow, key: &str, dimmed: bool) {
    let rows = state(window).get_choices();
    let index = rows
        .iter()
        .position(|row| row.key.as_str() == key)
        .unwrap_or_else(|| panic!("{key} has no row"));
    let mut row = rows.row_data(index).expect("the row is there");
    row.dimmed = dimmed;
    rows.set_row_data(index, row);
}

fn price_settings(overrides: BTreeMap<String, PriceOverride>) -> PriceSettings {
    PriceSettings {
        prices: overrides,
        ..Default::default()
    }
}
mod critic;
