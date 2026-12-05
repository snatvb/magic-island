use std::error::Error;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Utc};
use magic_island_core::island::IslandSnapshot;

use super::backdrop::{backdrop, centred_left, under_notch};
use super::canvas::Canvas;
use super::invented::{self, STILL_AGENTS, STILL_NOW, VIDEO_START, at};
use super::png::{write_rgb, write_rgba};
use super::stage::Stage;
use super::usage_page::UsagePage;

const SCALE: f32 = 2.0;
const USAGE_TOP_LOGICAL: f32 = 136.0;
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
    let usage = UsagePage::new(SCALE);
    let report = invented::usage_page(running_now, &STILL_AGENTS, &prices);
    usage.show(&running, running_now, report);
    settle(&stage, &running, running_now, 0.0, usage_clock);
    let island = stage.render(frame);
    let window = usage.render();
    let mut background = composed(&island);
    let left = centred_left(background.width, window.width);
    let top = (USAGE_TOP_LOGICAL * SCALE).round() as u32;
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
    let mut background = backdrop(SCALE);
    under_notch(&mut background, island, SCALE);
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
