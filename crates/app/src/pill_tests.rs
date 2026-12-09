use crate::{AppPage, AppWindow, LimitChipView, LimitSwitchRowView, PillProbe, SettingsState};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, Rgb8Pixel, VecModel};
use std::cell::Cell;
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
    let pixels = crate::test_platform::render_last_window_to_buffer(PAGE.0 as u32, PAGE.1 as u32);
    let on = flood(&pixels, first_chip_pixel(&pixels, GREEN, 280..=440), GREEN);
    assert_eq!(measured_chip(&pixels, &on), (38, 28, 12));
    let off = flood(
        &pixels,
        first_chip_pixel(&pixels, FILL, on.top..=on.bottom),
        FILL,
    );
    assert_eq!(off.right - off.left + 1, 68);
    assert_eq!(off.bottom - off.top + 1, 28);
}

fn limit_card(chips: &[LimitChipView]) -> AppWindow {
    crate::test_platform::install();
    let window = AppWindow::new().expect("settings window on the software platform");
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
    crate::test_platform::install();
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
