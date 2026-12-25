use std::error::Error;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_pricing::PriceTable;
use magic_island_settings::MachineIcon;
use magic_island_sync::{Counted, Moment, Viewer};

use super::backdrop::{USAGE_SCENE_WIDTH, backdrop, centred_left};
use super::invented::{self, STILL_NOW, at};
use super::labs_page::{LABS_LOGICAL_HEIGHT, MachineNames, labs_page};
use super::png::write_rgb;
use super::stage::Stage;
use super::stills::{SCALE, settle, write_scene};
use super::window_frame::cast_shadow;

const WORK_PC: &str = "work-pc";
const MACBOOK: &str = "macbook";
const MINI_PC: &str = "mini";
const LABS_SCALE: f32 = 2.5;
const LABS_MARGIN_LOGICAL: f32 = 48.0;

pub fn render(dir: &Path) -> Result<(), Box<dyn Error>> {
    let now = at(STILL_NOW);
    let together = two_machines(now, &invented::prices());
    let stage = Stage::new(SCALE);
    let frame = stage.frame_size(&together, now);
    settle(&stage, &together, now, 1.0, Duration::ZERO);
    write_scene(dir, "05-machines", &stage.render(frame))?;
    render_labs(dir)
}

fn two_machines(now: DateTime<Utc>, prices: &PriceTable) -> IslandSnapshot {
    let moment = Moment {
        instant: Instant::now(),
        utc: now,
        today: now.date_naive(),
    };
    let limits = invented::macbook_limits(now)
        .into_iter()
        .map(|(provider, windows)| MachineLimits { provider, windows });
    let mut viewer = Viewer::new(WORK_PC, MachineIcon::Desktop, Counted::default());
    viewer.peer_joined(MACBOOK, MachineIcon::Laptop, moment);
    viewer.peer_limits(MACBOOK, limits.collect());
    viewer.peer_changed(MACBOOK, invented::macbook(now, prices), moment);
    viewer.own_changed(invented::work_pc(now, prices), moment)
}

fn render_labs(dir: &Path) -> Result<(), Box<dyn Error>> {
    let names = MachineNames {
        own: WORK_PC,
        laptop: MACBOOK,
        server: MINI_PC,
    };
    let page = labs_page(&names, LABS_SCALE);
    let height = LABS_LOGICAL_HEIGHT + 2.0 * LABS_MARGIN_LOGICAL;
    let mut background = backdrop(USAGE_SCENE_WIDTH, height, LABS_SCALE);
    let left = centred_left(background.width, page.width);
    let top = (LABS_MARGIN_LOGICAL * LABS_SCALE).round() as u32;
    cast_shadow(&mut background, &page, left, top, LABS_SCALE);
    background.place(&page, left, top);
    write_rgb(&dir.join("06-labs.png"), &background)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_domain::session::Provider;

    #[test]
    fn the_scene_has_two_agents_on_each_machine_and_the_limits_of_both() {
        let together = two_machines(at(STILL_NOW), &invented::prices());
        let machines: Vec<(&str, usize)> = together
            .machines
            .iter()
            .map(|machine| (machine.name.as_str(), machine.running))
            .collect();
        assert_eq!(machines, [(WORK_PC, 2), (MACBOOK, 2)]);
        assert!(together.month_usd > Some(together.week_usd));
        let own = together.limit_groups.iter().map(|group| group.provider);
        let others = together.other_limits.iter();
        let providers: Vec<Provider> = own
            .chain(others.map(|other| other.limits.provider))
            .collect();
        for provider in [
            Provider::Claude,
            Provider::Codex,
            Provider::Grok,
            Provider::Antigravity,
        ] {
            assert!(providers.contains(&provider), "{provider:?}: {providers:?}");
        }
    }
}
