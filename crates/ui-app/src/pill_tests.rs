use crate::{
    AppFont, AppPage, AppWindow, LimitChipView, LimitSwitchRowView, PillProbe, SettingsState,
};
use magic_island_ui_kit::test_platform::BUNDLED_FAMILY;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, Rgb8Pixel, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const PAGE: (usize, usize) = (880, 1100);
const GREEN: (u8, u8, u8) = (0x30, 0xd1, 0x58);
const FILL: (u8, u8, u8) = (0x2c, 0x2c, 0x2e);
const SWITCH_LEFT_EDGE: usize = 700;
const CHIP_TEXT: (u8, u8, u8) = (0, 0, 0);

struct Blob {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
}

fn same(pixel: Rgb8Pixel, (r, g, b): (u8, u8, u8), tolerance: u8) -> bool {
    pixel.r.abs_diff(r) <= tolerance
        && pixel.g.abs_diff(g) <= tolerance
        && pixel.b.abs_diff(b) <= tolerance
}

fn flood(pixels: &[Rgb8Pixel], seed: (usize, usize), colour: (u8, u8, u8)) -> Blob {
    let (width, height) = PAGE;
    let mut blob = Blob {
        left: seed.0,
        right: seed.0,
        top: seed.1,
        bottom: seed.1,
    };
    let mut seen = vec![false; width * height];
    let mut stack = vec![seed];
    seen[seed.1 * width + seed.0] = true;
    while let Some((x, y)) = stack.pop() {
        blob.left = blob.left.min(x);
        blob.right = blob.right.max(x);
        blob.top = blob.top.min(y);
        blob.bottom = blob.bottom.max(y);
        let neighbours = [
            (x > 0).then(|| (x - 1, y)),
            (x + 1 < width).then(|| (x + 1, y)),
            (y > 0).then(|| (x, y - 1)),
            (y + 1 < height).then(|| (x, y + 1)),
        ];
        for (nx, ny) in neighbours.into_iter().flatten() {
            if !seen[ny * width + nx] && same(pixels[ny * width + nx], colour, 4) {
                seen[ny * width + nx] = true;
                stack.push((nx, ny));
            }
        }
    }
    blob
}

fn first_chip_pixel(
    pixels: &[Rgb8Pixel],
    colour: (u8, u8, u8),
    rows: std::ops::RangeInclusive<usize>,
) -> (usize, usize) {
    let (width, _) = PAGE;
    rows.flat_map(|y| (0..width.min(SWITCH_LEFT_EDGE)).map(move |x| (x, y)))
        .find(|&(x, y)| same(pixels[y * width + x], colour, 4))
        .expect("colour not drawn")
}

fn chip(id: &str, label: &str, shown: bool) -> LimitChipView {
    LimitChipView {
        id: id.into(),
        label: label.into(),
        shown,
    }
}

fn measured_chip(pixels: &[Rgb8Pixel], blob: &Blob) -> (usize, usize, usize) {
    let width = blob.right - blob.left + 1;
    let height = blob.bottom - blob.top + 1;
    let text_left = (blob.top + 5..=blob.bottom - 5)
        .flat_map(|y| (blob.left + 6..=blob.right - 6).map(move |x| (x, y)))
        .find(|&(x, y)| same(pixels[y * PAGE.0 + x], CHIP_TEXT, 60))
        .map(|(x, _)| x - blob.left)
        .expect("no label drawn");
    (width, height, text_left)
}

#[test]
fn limit_chips_keep_their_measured_geometry() {
    let _window = limit_card(&[chip("a", "5h", true), chip("b", "Opus 7d", false)]);
    let pixels = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        PAGE.0 as u32,
        PAGE.1 as u32,
    );
    let on = flood(&pixels, first_chip_pixel(&pixels, GREEN, 280..=440), GREEN);
    assert_eq!(measured_chip(&pixels, &on), (36, 28, 12));
    let off = flood(
        &pixels,
        first_chip_pixel(&pixels, FILL, on.top..=on.bottom),
        FILL,
    );
    assert_eq!(off.right - off.left + 1, 67);
    assert_eq!(off.bottom - off.top + 1, 28);
}

fn limit_card(chips: &[LimitChipView]) -> AppWindow {
    magic_island_ui_kit::test_platform::install();
    let window = AppWindow::new().expect("settings window on the software platform");
    window.global::<AppFont>().set_family(BUNDLED_FAMILY.into());
    window.set_page(AppPage::Appearance);
    let row = LimitSwitchRowView {
        provider: "claude".into(),
        name: "Claude".into(),
        shown: true,
        chips: ModelRc::from(Rc::new(VecModel::from(chips.to_vec()))),
    };
    window
        .global::<SettingsState>()
        .set_limit_switch_rows(ModelRc::from(Rc::new(VecModel::from(vec![row]))));
    window
}

const PLAIN_CENTRE: (f32, f32) = (20.0, 24.0);
const TOGGLE_CENTRE: (f32, f32) = (20.0, 64.0);

fn probe() -> PillProbe {
    magic_island_ui_kit::test_platform::install();
    PillProbe::new().expect("pill probe on the software platform")
}

fn tap_at(probe: &PillProbe, (x, y): (f32, f32)) {
    let window = probe.window();
    let position = LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    slint::platform::update_timers_and_animations();
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Plain,
    Toggle,
}

fn clicks_on(kind: Kind, enabled: bool) -> u32 {
    let probe = probe();
    let fired = Rc::new(Cell::new(0));
    let counter = fired.clone();
    match kind {
        Kind::Plain => {
            probe.set_pill_enabled(enabled);
            probe.on_pill_clicked(move || counter.set(counter.get() + 1));
            tap_at(&probe, PLAIN_CENTRE);
        }
        Kind::Toggle => {
            probe.set_toggle_enabled(enabled);
            probe.on_toggle_fired(move || counter.set(counter.get() + 1));
            tap_at(&probe, TOGGLE_CENTRE);
        }
    }
    fired.get()
}

#[test]
fn disabled_pills_fire_nothing_and_enabled_ones_fire_once() {
    let rows = [
        (Kind::Plain, false, 0),
        (Kind::Plain, true, 1),
        (Kind::Toggle, false, 0),
        (Kind::Toggle, true, 1),
    ];
    for (kind, enabled, expected) in rows {
        assert_eq!(
            clicks_on(kind, enabled),
            expected,
            "{kind:?} enabled={enabled}"
        );
    }
}

#[test]
fn a_pill_is_as_wide_as_its_text_and_padding() {
    let probe = probe();
    probe.set_pill_text("5h".into());
    let short = probe.get_plain_width();
    probe.set_pill_text("Opus 7d".into());
    let long = probe.get_plain_width();
    assert!(short < long, "{short} is not narrower than {long}");
    assert!(short > 22.0, "{short} has no room for the padding");
}

const REMOVABLE_CENTRE_Y: f32 = 104.0;
const REMOVABLE_TEXT_X: f32 = 25.0;
const REMOVE_MARK_INSET: f32 = 17.0;
const ADD_CENTRE: (f32, f32) = (20.0, 144.0);
const INVALID_RED: (u8, u8, u8) = (0xff, 0x45, 0x3a);

#[derive(Clone, Copy, Debug)]
enum Spot {
    Text,
    Mark,
}

fn counter() -> (Rc<Cell<u32>>, impl Fn() + 'static) {
    let count = Rc::new(Cell::new(0));
    let handle = count.clone();
    (count, move || handle.set(handle.get() + 1))
}

fn count_colour(pixels: &[Rgb8Pixel], colour: (u8, u8, u8)) -> usize {
    pixels
        .iter()
        .filter(|pixel| same(**pixel, colour, 4))
        .count()
}

fn type_keys(probe: &PillProbe, keys: &[char]) {
    for key in keys {
        let text = slint::SharedString::from(*key);
        probe
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        probe
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }
    slint::platform::update_timers_and_animations();
}

#[test]
fn the_remove_mark_removes_and_the_text_does_not() {
    for (spot, expected) in [(Spot::Text, 0), (Spot::Mark, 1)] {
        let probe = probe();
        let (fired, on_removed) = counter();
        probe.on_removable_removed(on_removed);
        let x = match spot {
            Spot::Text => REMOVABLE_TEXT_X,
            Spot::Mark => 10.0 + probe.get_removable_width() - REMOVE_MARK_INSET,
        };
        tap_at(&probe, (x, REMOVABLE_CENTRE_Y));
        assert_eq!(fired.get(), expected, "{spot:?}");
    }
}

#[test]
fn the_add_pill_fires_clicked() {
    let probe = probe();
    let (fired, on_clicked) = counter();
    probe.on_add_clicked(on_clicked);
    tap_at(&probe, ADD_CENTRE);
    assert_eq!(fired.get(), 1);
}

#[test]
fn the_input_pill_is_accepted_on_enter_with_the_typed_text() {
    let probe = probe();
    let accepted = Rc::new(RefCell::new(Vec::new()));
    let sink = accepted.clone();
    probe.on_input_accepted(move |text| sink.borrow_mut().push(text.to_string()));
    type_keys(&probe, &['3', '0', char::from(Key::Return)]);
    assert_eq!(*accepted.borrow(), ["30".to_string()]);
}

#[test]
fn escape_cancels_the_input_pill() {
    let probe = probe();
    let (cancelled, on_cancelled) = counter();
    probe.on_input_cancelled(on_cancelled);
    type_keys(&probe, &['3', char::from(Key::Escape)]);
    assert_eq!(cancelled.get(), 1);
}

#[test]
fn an_invalid_input_pill_draws_a_red_border() {
    let probe = probe();
    probe.set_input_invalid(false);
    let valid = magic_island_ui_kit::test_platform::render_last_window_to_buffer(320, 240);
    assert_eq!(count_colour(&valid, INVALID_RED), 0);
    probe.set_input_invalid(true);
    let invalid = magic_island_ui_kit::test_platform::render_last_window_to_buffer(320, 240);
    assert!(
        count_colour(&invalid, INVALID_RED) > 0,
        "no red border drawn"
    );
}

const SEPARATOR: (u8, u8, u8) = (0x38, 0x38, 0x3a);
const MARK_RING_OFFSET_Y: f32 = 6.0;
const PROBE: (u32, u32) = (320, 240);

fn hover_at(probe: &PillProbe, (x, y): (f32, f32)) {
    let position = LogicalPosition::new(x, y);
    probe
        .window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    magic_island_ui_kit::test_platform::finish_animations();
}

fn probe_pixel((x, y): (f32, f32)) -> Rgb8Pixel {
    let pixels = magic_island_ui_kit::test_platform::render_last_window_to_buffer(PROBE.0, PROBE.1);
    pixels[y as usize * PROBE.0 as usize + x as usize]
}

#[test]
fn a_pill_dims_under_the_pointer_and_the_remove_mark_gets_a_ring() {
    let probe = probe();
    assert_eq!(probe.get_toggle_opacity(), 1.0);
    hover_at(&probe, TOGGLE_CENTRE);
    assert!(probe.get_toggle_opacity() < 1.0);

    let mark = (
        10.0 + probe.get_removable_width() - REMOVE_MARK_INSET,
        REMOVABLE_CENTRE_Y,
    );
    let ring = (mark.0, mark.1 - MARK_RING_OFFSET_Y);
    assert!(same(probe_pixel(ring), FILL, 3));
    hover_at(&probe, mark);
    assert!(same(probe_pixel(ring), SEPARATOR, 3));
}

#[test]
fn losing_focus_cancels_the_input_pill() {
    let probe = probe();
    let (cancelled, on_cancelled) = counter();
    probe.on_input_cancelled(on_cancelled);
    probe
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(false));
    slint::platform::update_timers_and_animations();
    assert_eq!(cancelled.get(), 1);
}
