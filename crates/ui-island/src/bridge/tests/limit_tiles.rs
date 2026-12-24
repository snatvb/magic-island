use super::machine_limits::{others, own, seen};
use super::*;
use magic_island_island::{LimitGroup, OtherLimits};
use magic_island_settings::MachineIcon;

const NOW: &str = "2026-12-23T12:00:00Z";
const PANEL: (u32, u32) = (420, 200);
const FIRST_LINE_CENTRE_Y: f32 = 82.0;
const LINE_STEP_PX: f32 = 30.0;

fn tiles_of(groups: Vec<LimitGroup>, other: Vec<OtherLimits>) -> Vec<LimitTileView> {
    limit_tiles(&panel_limits(&seen(groups, other), utc(NOW)).groups)
}

fn failing(provider: Provider, kinds: &[LimitKind]) -> LimitGroup {
    LimitGroup {
        problem: Some("no answer".to_string()),
        ..own(provider, kinds)
    }
}

fn drawn(tile: &LimitTileView) -> String {
    let lead = match (tile.machine_icon.as_str(), tile.provider.as_str()) {
        ("", "") => String::new(),
        ("", provider) => format!("{provider} "),
        (machine, provider) => format!("{machine}/{provider} "),
    };
    match tile.problem.as_str() {
        "" => format!("{lead}{}", tile.bar.label),
        problem => format!("{lead}! {problem}"),
    }
}

fn lines_of(groups: Vec<LimitGroup>, other: Vec<OtherLimits>) -> Vec<String> {
    let tiles = tiles_of(groups, other);
    let line = |index: i32| {
        let on_line = tiles.iter().filter(|tile| tile.line == index);
        let columns = on_line.clone().map(|tile| tile.column);
        assert!(columns.eq(0..on_line.clone().count() as i32));
        on_line.map(drawn).collect::<Vec<_>>().join(" | ")
    };
    (0..tile_lines(&tiles)).map(line).collect()
}

#[test]
fn groups_fill_lines_of_three_and_a_group_is_split_only_when_it_is_longer() {
    use LimitKind::{FiveHour, Month, SevenDay};
    use Provider::{Antigravity, Claude, Codex, Grok};
    let fable = || LimitKind::SevenDayModel("fable".to_string());
    let opus = || LimitKind::SevenDayModel("opus".to_string());
    for (groups, expected) in [
        (vec![], vec![]),
        (vec![own(Claude, &[FiveHour])], vec!["claude 5h"]),
        (
            vec![
                own(Claude, &[FiveHour, SevenDay, fable()]),
                own(Codex, &[Month]),
                own(Antigravity, &[SevenDay]),
                own(Grok, &[Month]),
            ],
            vec![
                "claude 5h | 7d | Fable 7d",
                "codex 30d | antigravity 7d | grok 30d",
            ],
        ),
        (
            vec![
                own(Claude, &[FiveHour, SevenDay]),
                own(Codex, &[FiveHour, SevenDay]),
                own(Grok, &[Month]),
            ],
            vec!["claude 5h | 7d", "codex 5h | 7d | grok 30d"],
        ),
        (
            vec![
                own(Claude, &[FiveHour, SevenDay, fable(), opus()]),
                own(Codex, &[Month]),
            ],
            vec!["claude 5h | 7d | Fable 7d", "Opus 7d | codex 30d"],
        ),
    ] {
        assert_eq!(lines_of(groups, Vec::new()), expected);
    }
}

#[test]
fn a_problem_takes_its_own_line_and_nothing_joins_the_line_before_it() {
    use LimitKind::Month;
    use Provider::{Claude, Codex, Grok};
    for (groups, expected) in [
        (
            vec![failing(Codex, &[]), own(Grok, &[Month])],
            vec!["codex ! no answer", "grok 30d"],
        ),
        (
            vec![
                own(Claude, &[Month]),
                failing(Codex, &[Month]),
                own(Grok, &[Month]),
            ],
            vec!["claude 30d | codex 30d", "codex ! no answer", "grok 30d"],
        ),
    ] {
        assert_eq!(lines_of(groups, Vec::new()), expected);
    }
}

#[test]
fn every_other_machine_starts_a_line_and_its_groups_wear_its_icon() {
    use LimitKind::{FiveHour, SevenDay};
    use Provider::{Claude, Codex};
    let lines = lines_of(
        vec![own(Claude, &[FiveHour])],
        vec![
            others("mac", Claude, &[FiveHour, SevenDay]),
            others("mac", Codex, &[SevenDay]),
            others("nas", Codex, &[SevenDay]),
        ],
    );
    assert_eq!(
        lines,
        [
            "claude 5h",
            "laptop/claude 5h | 7d | laptop/codex 7d",
            "laptop/codex 7d",
        ]
    );
}

#[test]
fn tiles_are_as_wide_as_the_fullest_line_lets_them_be() {
    use LimitKind::{FiveHour, SevenDay};
    let two = vec![own(Provider::Claude, &[FiveHour, SevenDay])];
    for (groups, columns) in [
        (Vec::new(), 1),
        (vec![failing(Provider::Codex, &[])], 1),
        (two, 2),
    ] {
        assert_eq!(tile_columns(&tiles_of(groups, Vec::new())), columns);
    }
}

fn island_with(groups: Vec<LimitGroup>, other: Vec<OtherLimits>) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_loading(false);
    island.set_expansion(1.0);
    let view = expanded_view(
        &seen(groups, other),
        utc(NOW),
        ShareRings::Off,
        SharePeriod::Today,
        false,
    );
    show_expanded(&island, &view);
    settle_island();
    island
}

fn pixels_of(island: &IslandWindow) -> Vec<slint::Rgb8Pixel> {
    assert_eq!(island.get_expanded_width(), PANEL.0 as f32);
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(PANEL.0, PANEL.1)
}

#[test]
fn a_problem_is_as_wide_as_the_panel_whatever_stands_above_it() {
    use LimitKind::{FiveHour, Month, SevenDay};
    let three = own(Provider::Claude, &[FiveHour, SevenDay, Month]);
    let island = island_with(vec![three, failing(Provider::Codex, &[])], Vec::new());
    let pixels = pixels_of(&island);
    let ground = |pixel: &&slint::Rgb8Pixel| (pixel.r, pixel.g, pixel.b) == (0x2a, 0x20, 0x0b);
    let widest = pixels
        .chunks(PANEL.0 as usize)
        .map(|row| row.iter().filter(ground).count())
        .max();
    assert!(widest > Some(PANEL.0 as usize * 3 / 4), "{widest:?}");
}

#[test]
fn each_line_of_tiles_makes_the_island_higher_by_the_same_step() {
    use LimitKind::{FiveHour, Month, SevenDay};
    let first = || own(Provider::Claude, &[FiveHour, SevenDay]);
    let second = || own(Provider::Codex, &[FiveHour, SevenDay]);
    let height = |groups| island_with(groups, Vec::new()).get_expanded_height();
    let one_line = height(vec![first()]);
    let joined = height(vec![first(), own(Provider::Grok, &[Month])]);
    let two_lines = height(vec![first(), second()]);
    assert_eq!(
        (joined - one_line, two_lines - one_line),
        (0.0, LINE_STEP_PX)
    );
}

#[test]
fn a_tile_under_the_cursor_tells_when_it_resets_and_the_others_do_not_change() {
    use LimitKind::{FiveHour, SevenDay};
    let island = island_with(
        vec![own(Provider::Claude, &[FiveHour, SevenDay])],
        Vec::new(),
    );
    let halves = |pixels: Vec<slint::Rgb8Pixel>| {
        let middle = PANEL.0 as usize / 2;
        let rows = pixels.chunks(PANEL.0 as usize);
        let split: (Vec<_>, Vec<_>) = rows
            .map(|row| (row[..middle].to_vec(), row[middle..].to_vec()))
            .unzip();
        split
    };
    let before = halves(pixels_of(&island));
    let position = slint::LogicalPosition::new(PANEL.0 as f32 * 0.75, FIRST_LINE_CENTRE_Y);
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    let hovered = halves(pixels_of(&island));
    assert!(before.0 == hovered.0, "the tile beside the cursor changed");
    assert!(
        before.1 != hovered.1,
        "the tile under the cursor kept its percent"
    );
    window.dispatch_event(WindowEvent::PointerExited);
    assert!(before == halves(pixels_of(&island)));
}

#[test]
fn new_numbers_do_not_take_the_reset_time_from_under_the_cursor() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let show_after = |minutes: i64| {
        let now = utc(NOW) + chrono::TimeDelta::minutes(minutes);
        let snapshot = seen(
            Vec::new(),
            vec![others("mac", Provider::Claude, &[LimitKind::FiveHour])],
        );
        let view = expanded_view(&snapshot, now, ShareRings::Off, SharePeriod::Today, false);
        odometers.show_expanded(&island, &view);
        settle_island();
        pixels_of(&island)
    };
    show_after(0);
    let position = slint::LogicalPosition::new(PANEL.0 as f32 / 2.0, FIRST_LINE_CENTRE_Y);
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    let hovered = show_after(5);
    window.dispatch_event(WindowEvent::PointerExited);
    assert!(hovered != pixels_of(&island));
}

#[test]
fn a_press_on_a_tile_still_drags_the_island() {
    let island = island_with(
        vec![own(Provider::Claude, &[LimitKind::FiveHour])],
        Vec::new(),
    );
    let calls = Rc::new(RefCell::new(Vec::new()));
    let (pressed, moved, released) = (Rc::clone(&calls), Rc::clone(&calls), Rc::clone(&calls));
    island.on_drag_pressed(move || pressed.borrow_mut().push("pressed"));
    island.on_drag_moved(move || moved.borrow_mut().push("moved"));
    island.on_drag_released(move || released.borrow_mut().push("released"));
    let position = slint::LogicalPosition::new(PANEL.0 as f32 / 2.0, FIRST_LINE_CENTRE_Y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    let further = slint::LogicalPosition::new(position.x + 5.0, position.y);
    window.dispatch_event(WindowEvent::PointerMoved { position: further });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: further,
        button,
    });
    assert_eq!(*calls.borrow(), ["pressed", "moved", "released"]);
}

#[test]
fn the_icon_of_another_machine_is_drawn_before_its_agent() {
    let drawn_with = |icon: MachineIcon| {
        let mut other = others("mac", Provider::Claude, &[LimitKind::FiveHour]);
        other.icon = icon;
        pixels_of(&island_with(Vec::new(), vec![other]))
    };
    assert!(drawn_with(MachineIcon::Laptop) == drawn_with(MachineIcon::Laptop));
    assert!(drawn_with(MachineIcon::Laptop) != drawn_with(MachineIcon::Server));
}

#[test]
fn the_icon_of_an_agent_is_centred_on_the_label_and_the_bar_together() {
    const SCALE: usize = 2;
    let claude = own(Provider::Claude, &[LimitKind::FiveHour]);
    let island = island_with(vec![claude], Vec::new());
    let scale_factor = SCALE as f32;
    let window = island.window();
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
    let size = (PANEL.0 * SCALE as u32, PANEL.1 * SCALE as u32);
    let pixels = magic_island_ui_kit::test_platform::render_last_window_to_buffer(size.0, size.1);
    let line =
        (FIRST_LINE_CENTRE_Y as usize - 12) * SCALE..(FIRST_LINE_CENTRE_Y as usize + 12) * SCALE;
    let middle_of_ink = |columns: std::ops::Range<usize>| {
        let is_inked = |y: &usize| {
            (columns.start * SCALE..columns.end * SCALE).any(|x| {
                let pixel = pixels[y * size.0 as usize + x];
                pixel.r.max(pixel.g).max(pixel.b) > 60
            })
        };
        let first = line.clone().find(is_inked).expect("ink");
        let last = line.clone().rfind(is_inked).expect("ink");
        (first + last) as f32 / 2.0 / scale_factor
    };
    let (icon, right_part) = (middle_of_ink(14..26), middle_of_ink(32..100));
    assert!(
        (icon - right_part).abs() <= 0.5,
        "icon {icon}, right part {right_part}"
    );
}
