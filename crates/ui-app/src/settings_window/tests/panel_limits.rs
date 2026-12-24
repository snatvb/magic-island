use super::*;
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{LimitBar, LimitGroup};
use magic_island_settings::HiddenLimits;

pub(super) struct Rig {
    pub(super) island: IslandWindow,
    pub(super) window: AppWindow,
    pub(super) panel: Rc<SettingsPanel>,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
    pub(super) path: PathBuf,
    _scratch: Scratch,
}

fn fable() -> LimitKind {
    LimitKind::SevenDayModel("fable".to_string())
}

fn bar(kind: LimitKind) -> LimitBar {
    LimitBar {
        kind,
        remaining_percent: 50.0,
        time_left_percent: 50.0,
        verdict: PaceVerdict::OnTrack,
        resets_at: None,
    }
}

fn claude_and_codex() -> Vec<LimitGroup> {
    vec![
        LimitGroup::new(
            Provider::Claude,
            vec![
                bar(LimitKind::FiveHour),
                bar(LimitKind::SevenDay),
                bar(fable()),
            ],
        ),
        LimitGroup::new(
            Provider::Codex,
            vec![bar(LimitKind::FiveHour), bar(LimitKind::SevenDay)],
        ),
    ]
}

fn snapshot_of(groups: Vec<LimitGroup>) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups: groups,
        ..snapshot_with(&[])
    }
}

pub(super) fn rig(name: &str, file_text: Option<&str>, groups: Vec<LimitGroup>) -> Rig {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let scratch = Scratch::new(name);
    let path = match file_text {
        Some(text) => scratch.file(text),
        None => scratch.dir.join("settings.toml"),
    };
    let loaded = magic_island_store::load_settings(Some(&path));
    let switches = bridge::DisplaySwitches::new(SpeedWindowSwitches::default());
    *switches.hidden_limits.borrow_mut() = loaded.settings.panel_limits.clone();
    let latest = Arc::new(Mutex::new(Some(snapshot_of(groups))));
    let (events, _received) = mpsc::channel();
    let panel = panel_on_island(
        IslandParts {
            island: island.as_weak(),
            placed: Rc::new(Cell::new(None)),
            switches,
            clock: fixed_clock(),
            odometers: Rc::new(bridge::IslandOdometers::default()),
        },
        Rc::new(RefCell::new(loaded.settings)),
        Some(path.clone()),
        events,
        latest.clone(),
    );
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Appearance);
    panel.attach(&window);
    Rig {
        island,
        window,
        panel,
        latest,
        path,
        _scratch: scratch,
    }
}

fn chips(rig: &Rig) -> Vec<(String, Vec<(String, bool)>)> {
    state(&rig.window)
        .get_limit_switch_rows()
        .iter()
        .map(|row| {
            (
                format!("{} {}", row.name, row.on),
                row.chips
                    .iter()
                    .map(|chip| (chip.label.to_string(), chip.shown))
                    .collect(),
            )
        })
        .collect()
}

fn panel_bars(island: &IslandWindow) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for tile in island.get_limit_tiles().iter() {
        if !tile.provider.is_empty() {
            groups.push((tile.provider.to_string(), Vec::new()));
        }
        let (_, bars) = groups.last_mut().expect("the first tile names its agent");
        bars.push(tile.bar.label.to_string());
    }
    groups
}

fn stored(path: &Path) -> HiddenLimits {
    Settings::from_toml(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .panel_limits
}

fn owned(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn chip_row(label: &str, chips: &[(&str, bool)]) -> (String, Vec<(String, bool)>) {
    (
        label.to_string(),
        chips
            .iter()
            .map(|(chip, shown)| (chip.to_string(), *shown))
            .collect(),
    )
}

#[test]
fn the_card_lists_each_agent_with_its_windows_as_chips() {
    let rig = rig("limit-chips", Some("zebra = 1\n"), claude_and_codex());
    assert_eq!(
        chips(&rig),
        [
            chip_row(
                "Claude true",
                &[("5h", true), ("7d", true), ("Fable 7d", true)]
            ),
            chip_row("Codex true", &[("5h", true), ("7d", true)]),
            chip_row("Antigravity true", &[]),
            chip_row("Grok Build true", &[]),
        ]
    );
}

#[test]
fn a_chip_click_hides_its_bar_in_the_open_panel_and_saves_only_its_table() {
    let rig = rig("limit-chip-click", Some("zebra = 1\n"), claude_and_codex());
    state(&rig.window).invoke_limit_window_toggled("claude:7d:fable".into());
    assert_eq!(
        panel_bars(&rig.island),
        [
            ("claude".to_string(), owned(&["5h", "7d"])),
            ("codex".to_string(), owned(&["5h", "7d"])),
        ]
    );
    assert_eq!(chips(&rig)[0].1[2], ("Fable 7d".to_string(), false));
    assert_eq!(state(&rig.window).get_status(), "✓ Saved");
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(text.contains("zebra = 1"), "{text}");
    assert_eq!(
        stored(&rig.path).hidden_windows,
        ["claude:7d:fable".to_string()].into()
    );
}

#[test]
fn the_limits_switch_turns_the_agent_limits_off_and_keeps_its_chips() {
    let rig = rig(
        "limit-agent-switch",
        Some("zebra = 1\n"),
        claude_and_codex(),
    );
    state(&rig.window).invoke_agent_limits_toggled("codex".into());
    assert!(!rig.panel.speed.limits_shown(Provider::Codex));
    let claude_alone = vec![claude_and_codex().remove(0)];
    *rig.latest.lock().unwrap() = Some(snapshot_of(claude_alone.clone()));
    rig.panel.limits_arrived(&claude_alone);
    assert_eq!(
        chips(&rig)[1],
        chip_row("Codex false", &[("5h", true), ("7d", true)])
    );
    assert_eq!(stored(&rig.path), HiddenLimits::default());
    state(&rig.window).invoke_agent_limits_toggled("codex".into());
    assert!(rig.panel.speed.limits_shown(Provider::Codex));
    assert_eq!(chips(&rig)[1].0, "Codex true");
}

#[test]
fn turning_off_the_last_chip_takes_the_agent_out_of_the_panel_with_its_limits_still_on() {
    let rig = rig("limit-last-chip", Some("zebra = 1\n"), claude_and_codex());
    state(&rig.window).invoke_limit_window_toggled("codex:5h".into());
    state(&rig.window).invoke_limit_window_toggled("codex:7d".into());
    assert_eq!(
        panel_bars(&rig.island),
        [("claude".to_string(), owned(&["5h", "7d", "Fable 7d"]))]
    );
    assert_eq!(
        chips(&rig)[1],
        chip_row("Codex true", &[("5h", false), ("7d", false)])
    );
    assert!(rig.panel.speed.limits_shown(Provider::Codex));
    assert!(stored(&rig.path).hidden_agents.contains("codex"));
}

#[test]
fn a_missing_settings_file_is_created_with_the_hidden_window() {
    let rig = rig("limit-missing-file", None, claude_and_codex());
    state(&rig.window).invoke_limit_window_toggled("codex:5h".into());
    assert_eq!(
        stored(&rig.path).hidden_windows,
        ["codex:5h".to_string()].into()
    );
}

#[test]
fn a_broken_file_says_the_panel_limits_were_not_saved_but_the_panel_follows() {
    let half_typed = "session_filters = []\n[prices.other\n";
    let rig = rig("limit-broken-file", Some(half_typed), claude_and_codex());
    state(&rig.window).invoke_limit_window_toggled("claude:5h".into());
    let status = state(&rig.window).get_status().to_string();
    assert!(status.starts_with("Not saved:"), "{status}");
    assert!(status.contains("panel limits"), "{status}");
    assert!(!state(&rig.window).get_status_ok());
    assert_eq!(std::fs::read_to_string(&rig.path).unwrap(), half_typed);
    assert_eq!(
        panel_bars(&rig.island)[0],
        ("claude".to_string(), owned(&["7d", "Fable 7d"]))
    );
}

#[test]
fn the_card_follows_limits_that_arrive_while_it_is_open() {
    let rig = rig("limit-arrive", Some("zebra = 1\n"), Vec::new());
    assert!(chips(&rig).iter().all(|(_, windows)| windows.is_empty()));
    let groups = claude_and_codex();
    *rig.latest.lock().unwrap() = Some(snapshot_of(groups.clone()));
    rig.panel.limits_arrived(&groups);
    assert_eq!(
        chips(&rig)[1],
        chip_row("Codex true", &[("5h", true), ("7d", true)])
    );
}

#[test]
fn an_agent_hidden_by_an_older_version_comes_back_with_one_chip() {
    let file = "[panel_limits]\nhidden_agents = [\"codex\"]\n";
    let rig = rig("limit-hidden-before", Some(file), claude_and_codex());
    assert_eq!(
        chips(&rig)[1],
        chip_row("Codex true", &[("5h", false), ("7d", false)])
    );
    state(&rig.window).invoke_limit_window_toggled("codex:7d".into());
    assert_eq!(
        panel_bars(&rig.island)[1],
        ("codex".to_string(), owned(&["7d"]))
    );
}

#[test]
fn hiding_every_agent_empties_the_limits_block_without_calling_limits_unavailable() {
    let rig = rig("limit-all-hidden", Some("zebra = 1\n"), claude_only());
    state(&rig.window).invoke_limit_window_toggled("claude:5h".into());
    state(&rig.window).invoke_limit_window_toggled("claude:7d".into());
    assert!(panel_bars(&rig.island).is_empty());
    assert!(rig.island.get_limits_reported());
}

const PAGE: (u32, u32) = (880, 1100);
const SWITCH_LEFT_EDGE: usize = 700;

struct Blob {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

impl Blob {
    fn centre(&self) -> (f32, f32) {
        (
            (self.left + self.right) as f32 / 2.0,
            (self.top + self.bottom) as f32 / 2.0,
        )
    }
}

fn page_pixels() -> Vec<slint::Rgb8Pixel> {
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(PAGE.0, PAGE.1)
}

fn is_green(pixel: &slint::Rgb8Pixel) -> bool {
    pixel.r.abs_diff(0x30) <= 4 && pixel.g.abs_diff(0xd1) <= 4 && pixel.b.abs_diff(0x58) <= 4
}

fn green_blob(pixels: &[slint::Rgb8Pixel], wanted: impl Fn(usize) -> bool) -> Blob {
    let width = PAGE.0 as usize;
    let seed = pixels
        .iter()
        .enumerate()
        .position(|(index, pixel)| is_green(pixel) && wanted(index % width))
        .expect("no green pixels found");
    blob_at(pixels, seed)
}

fn blob_at(pixels: &[slint::Rgb8Pixel], seed: usize) -> Blob {
    let width = PAGE.0 as usize;
    let mut blob = Blob {
        left: usize::MAX,
        right: 0,
        top: usize::MAX,
        bottom: 0,
    };
    let mut seen = vec![false; pixels.len()];
    let mut stack = vec![seed];
    seen[seed] = true;
    while let Some(index) = stack.pop() {
        let (x, y) = (index % width, index / width);
        blob.left = blob.left.min(x);
        blob.right = blob.right.max(x);
        blob.top = blob.top.min(y);
        blob.bottom = blob.bottom.max(y);
        for next in green_neighbours(pixels, index) {
            if !seen[next] {
                seen[next] = true;
                stack.push(next);
            }
        }
    }
    blob
}

fn green_neighbours(pixels: &[slint::Rgb8Pixel], index: usize) -> Vec<usize> {
    let width = PAGE.0 as usize;
    let (x, y) = (index % width, index / width);
    let mut found = Vec::with_capacity(4);
    let candidates = [
        (x > 0).then(|| index - 1),
        (x + 1 < width).then(|| index + 1),
        (y > 0).then(|| index - width),
        (index + width < pixels.len()).then(|| index + width),
    ];
    for candidate in candidates.into_iter().flatten() {
        if is_green(&pixels[candidate]) {
            found.push(candidate);
        }
    }
    found
}

fn first_chip_point(pixels: &[slint::Rgb8Pixel]) -> (f32, f32) {
    let chips = green_blob(pixels, |x| x < SWITCH_LEFT_EDGE);
    (chips.left as f32 + 5.0, chips.centre().1)
}

fn first_limits_switch(pixels: &[slint::Rgb8Pixel]) -> Blob {
    let width = PAGE.0 as usize;
    let chip_row = first_chip_point(pixels).1 as usize * width;
    let seed = (chip_row + SWITCH_LEFT_EDGE..chip_row + width)
        .find(|index| is_green(&pixels[*index]))
        .expect("no green switch in the row of the first chip");
    blob_at(pixels, seed)
}

fn knob_x(pixels: &[slint::Rgb8Pixel], switch: &Blob) -> f32 {
    let width = PAGE.0 as usize;
    let (mut sum, mut count) = (0usize, 0usize);
    for y in switch.top..=switch.bottom {
        for x in switch.left..=switch.right {
            let pixel = pixels[y * width + x];
            if pixel.r > 250 && pixel.g > 250 && pixel.b > 250 {
                sum += x;
                count += 1;
            }
        }
    }
    assert!(count > 50, "the switch knob is not drawn ({count} pixels)");
    sum as f32 / count as f32
}

fn claude_only() -> Vec<LimitGroup> {
    vec![LimitGroup::new(
        Provider::Claude,
        vec![bar(LimitKind::FiveHour), bar(LimitKind::SevenDay)],
    )]
}

#[test]
fn a_click_on_a_chip_hides_that_window() {
    let rig = rig("limit-click-chip", Some("zebra = 1\n"), claude_only());
    let (x, y) = first_chip_point(&page_pixels());
    click(&rig.window, x, y);
    assert_eq!(
        panel_bars(&rig.island),
        [("claude".to_string(), owned(&["7d"]))]
    );
}

#[test]
fn a_click_on_the_limits_switch_turns_the_agent_limits_off() {
    let rig = rig("limit-click-switch", Some("zebra = 1\n"), claude_only());
    let (x, y) = first_limits_switch(&page_pixels()).centre();
    click(&rig.window, x, y);
    assert!(!rig.panel.speed.limits_shown(Provider::Claude));
    assert_eq!(chips(&rig)[0].0, "Claude false");
}

#[test]
fn a_click_on_a_dimmed_chip_changes_nothing() {
    let rig = rig("limit-click-dimmed", Some("zebra = 1\n"), claude_only());
    let pixels = page_pixels();
    let chip = first_chip_point(&pixels);
    let (x, y) = first_limits_switch(&pixels).centre();
    click(&rig.window, x, y);
    magic_island_ui_kit::test_platform::finish_animations();
    let _ = page_pixels();
    click(&rig.window, chip.0, chip.1);
    assert_eq!(stored(&rig.path), HiddenLimits::default());
    assert_eq!(
        chips(&rig)[0],
        chip_row("Claude false", &[("5h", true), ("7d", true)])
    );
}

#[test]
fn the_limits_switch_slides_instead_of_jumping() {
    let rig = rig("limit-switch-slides", Some("zebra = 1\n"), claude_only());
    let pixels = page_pixels();
    let switch = first_limits_switch(&pixels);
    let on = knob_x(&pixels, &switch);
    let (x, y) = switch.centre();
    let clicked_at = magic_island_ui_kit::offscreen::now();
    magic_island_ui_kit::offscreen::set_virtual_time(clicked_at);
    click(&rig.window, x, y);
    magic_island_ui_kit::offscreen::set_virtual_time(
        clicked_at + std::time::Duration::from_millis(60),
    );
    slint::platform::update_timers_and_animations();
    let halfway = knob_x(&page_pixels(), &switch);
    magic_island_ui_kit::test_platform::finish_animations();
    let off = knob_x(&page_pixels(), &switch);
    assert!(on - off > 10.0, "on {on}, off {off}");
    assert!(
        halfway > off + 2.0 && halfway < on - 2.0,
        "the knob jumped: on {on}, at 60 ms {halfway}, off {off}"
    );
}
