use std::error::Error;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use magic_island_core::island::IslandSnapshot;

use super::backdrop::{
    SCENE_HEIGHT, SCENE_WIDTH, USAGE_SCENE_HEIGHT, USAGE_SCENE_WIDTH, backdrop, centred_left,
    place_island,
};
use super::canvas::Canvas;
use super::invented::{self, STILL_AGENTS, STILL_NOW, VIDEO_START, at};
use super::png::{write_rgb, write_rgba};
use super::stage::Stage;
use super::usage_page::UsagePage;
use super::window_frame::cast_shadow;

const SCALE: f32 = 10.0 / 3.0;
const USAGE_SCALE: f32 = 2.5;
const USAGE_TOP_LOGICAL: f32 = 104.0;
const SETTLE_AFTER: Duration = Duration::from_secs(5);
const SCENE_SPACING: Duration = Duration::from_secs(10);

pub fn render(dir: &Path) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(dir.join("alpha"))?;
    let prices = invented::prices();
    let idle_now = at(VIDEO_START);
    let running_now = at(STILL_NOW);
    let idle = invented::snapshot(idle_now, &[], &prices);
    let running = invented::snapshot(running_now, &STILL_AGENTS, &prices);
    let stage = Stage::new(SCALE);
    let frame = stage.frame_size(&running, running_now);
    let scenes = [
        ("01-idle", &idle, idle_now, 0.0),
        ("02-running", &running, running_now, 0.0),
        ("03-panel", &running, running_now, 1.0),
    ];
    let usage_clock = SCENE_SPACING * scenes.len() as u32;
    for (index, (name, snapshot, now, expansion)) in scenes.into_iter().enumerate() {
        let clock = SCENE_SPACING * index as u32;
        settle(&stage, snapshot, now, expansion, clock);
        let island = stage.render(frame);
        write_scene(dir, name, &island)?;
    }
    render_usage(dir, &running, running_now, &prices, usage_clock)
}

fn render_usage(
    dir: &Path,
    running: &IslandSnapshot,
    now: DateTime<Utc>,
    prices: &magic_island_core::pricing::PriceTable,
    clock: Duration,
) -> Result<(), Box<dyn Error>> {
    let stage = Stage::new(USAGE_SCALE);
    let frame = stage.frame_size(running, now);
    settle(&stage, running, now, 0.0, clock);
    let island = stage.render(frame);
    let usage = UsagePage::new(USAGE_SCALE);
    usage.show(
        running,
        now,
        invented::usage_page(now, &STILL_AGENTS, prices),
    );
    let window = usage.render();
    let mut background = backdrop(USAGE_SCENE_WIDTH, USAGE_SCENE_HEIGHT, USAGE_SCALE);
    place_island(&mut background, &island, USAGE_SCALE);
    let left = centred_left(background.width, window.width);
    let top = (USAGE_TOP_LOGICAL * USAGE_SCALE).round() as u32;
    cast_shadow(&mut background, &window, left, top, USAGE_SCALE);
    background.place(&window, left, top);
    write_rgb(&dir.join("04-usage.png"), &background)?;
    write_rgba(&dir.join("alpha").join("04-usage.png"), &window)?;
    Ok(())
}

fn settle(
    stage: &Stage,
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    expansion: f32,
    clock: Duration,
) {
    stage.present(snapshot, now, expansion, clock);
    stage.present(snapshot, now, expansion, clock + SETTLE_AFTER);
}

fn composed(island: &Canvas) -> Canvas {
    let mut background = backdrop(SCENE_WIDTH, SCENE_HEIGHT, SCALE);
    place_island(&mut background, island, SCALE);
    background
}

fn write_scene(dir: &Path, name: &str, island: &Canvas) -> Result<(), Box<dyn Error>> {
    write_rgb(&dir.join(format!("{name}.png")), &composed(island))?;
    write_rgba(
        &dir.join("alpha").join(format!("{name}.png")),
        &island.cropped_to_content(),
    )?;
    Ok(())
}
