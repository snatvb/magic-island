use crate::{AboutProbe, AppPage, AppWindow, DropdownProbe, SegmentedProbe, SwitchProbe};
use magic_island_ui_kit::test_platform::last_window;
use slint::ComponentHandle;
use slint::Rgb8Pixel;
use slint::platform::PointerEventButton;
use slint::platform::WindowAdapter;
use slint::platform::WindowEvent;
use slint::platform::software_renderer::MinimalSoftwareWindow;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

type Rgb = (u8, u8, u8);
type Size = (u32, u32);
type Area = (u32, u32, u32, u32);

const TOLERANCE: u8 = 2;
const GROUND: Rgb = (0, 0, 0);
const CARD: Rgb = (28, 28, 30);
const FILL: Rgb = (44, 44, 46);
const SEPARATOR: Rgb = (56, 56, 58);
const PRESSED: Rgb = (72, 72, 74);
const HOVER_FILL: Rgb = (22, 22, 23);
const HOVER_SEPARATOR: Rgb = (50, 50, 52);
const HOVER_CARD: Rgb = (36, 36, 38);
const BLUE: Rgb = (10, 132, 255);
const GREEN: Rgb = (48, 209, 88);

const PROBE_SIZE: Size = (420, 260);
const SEG_SIZE: Size = (320, 140);
const SWITCH_SIZE: Size = (380, 220);
const APP_SIZE: Size = (880, 660);

fn settle() {
    magic_island_ui_kit::test_platform::finish_animations();
}

fn move_to(window: &slint::Window, at: (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerMoved {
        position: slint::LogicalPosition::new(at.0, at.1),
    });
    settle();
}

fn press_at(window: &slint::Window, at: (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    settle();
}

fn hold_at(window: &slint::Window, at: (f32, f32)) {
    move_to(window, at);
    press_at(window, at);
}

fn release_at(window: &slint::Window, at: (f32, f32)) {
    window.dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    settle();
}

fn tap(window: &slint::Window, at: (f32, f32)) {
    move_to(window, at);
    window.dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(at.0, at.1),
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    settle();
}

fn painted(size: Size) -> Vec<Rgb8Pixel> {
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(size.0, size.1)
}

fn painted_window(window: &Rc<MinimalSoftwareWindow>, size: Size) -> Vec<Rgb8Pixel> {
    let mut buffer = vec![Rgb8Pixel::default(); (size.0 * size.1) as usize];
    magic_island_ui_kit::test_platform::redraw_into(window, &mut buffer, size.0, size.1);
    buffer
}

fn pixel(data: &[Rgb8Pixel], size: Size, at: (u32, u32)) -> Rgb {
    let p = &data[(at.1 * size.0 + at.0) as usize];
    (p.r, p.g, p.b)
}

fn same(actual: Rgb, expected: Rgb) -> bool {
    actual.0.abs_diff(expected.0) <= TOLERANCE
        && actual.1.abs_diff(expected.1) <= TOLERANCE
        && actual.2.abs_diff(expected.2) <= TOLERANCE
}

fn assert_pixel(data: &[Rgb8Pixel], size: Size, at: (u32, u32), expected: Rgb) {
    let actual = pixel(data, size, at);
    assert!(
        same(actual, expected),
        "the pixel at {at:?} is {actual:?}, expected {expected:?}"
    );
}

fn count_colour(data: &[Rgb8Pixel], size: Size, area: Area, colour: Rgb) -> usize {
    let (x0, y0, width, height) = area;
    (y0..y0 + height)
        .flat_map(|y| (x0..x0 + width).map(move |x| (x, y)))
        .filter(|at| same(pixel(data, size, *at), colour))
        .count()
}

fn brightest(data: &[Rgb8Pixel], size: Size, area: Area) -> u8 {
    let (x0, y0, width, height) = area;
    (y0..y0 + height)
        .flat_map(|y| (x0..x0 + width).map(move |x| (x, y)))
        .map(|at| {
            let p = &data[(at.1 * size.0 + at.0) as usize];
            p.r.max(p.g).max(p.b)
        })
        .max()
        .unwrap_or(0)
}

fn knob_span(data: &[Rgb8Pixel], width: u32, y: u32, from: u32, to: u32) -> (u32, u32) {
    let mut lit = (from..to).filter(|x| {
        let p = &data[(y * width + x) as usize];
        p.r > 200 && p.g > 200 && p.b > 200
    });
    let first = lit.clone().next().expect("no knob pixels in the track");
    let last = lit.next_back().expect("no knob pixels in the track");
    (first, last)
}

fn scaled(colour: Rgb, factor: f32) -> Rgb {
    (
        (colour.0 as f32 * factor).round() as u8,
        (colour.1 as f32 * factor).round() as u8,
        (colour.2 as f32 * factor).round() as u8,
    )
}

fn segmented_probe() -> SegmentedProbe {
    magic_island_ui_kit::test_platform::install();
    SegmentedProbe::new().expect("the segmented probe on the software platform")
}

fn about_probe() -> AboutProbe {
    magic_island_ui_kit::test_platform::install();
    AboutProbe::new().expect("the about probe on the software platform")
}

fn switch_probe() -> SwitchProbe {
    magic_island_ui_kit::test_platform::install();
    SwitchProbe::new().expect("the switch probe on the software platform")
}

fn app_window() -> AppWindow {
    magic_island_ui_kit::test_platform::install();
    AppWindow::new().expect("the app window on the software platform")
}

const SEG_FIRST: (u32, u32) = (34, 36);
const SEG_SECOND: (u32, u32) = (126, 36);
const SEG_SECOND_HELD: (f32, f32) = (126.0, 36.0);
const DIM_SECOND: (u32, u32) = (126, 104);
const DIM_SECOND_HELD: (f32, f32) = (126.0, 104.0);
const AWAY: (f32, f32) = (410.0, 250.0);

#[test]
fn an_unselected_segment_lightens_on_hover_and_darkens_on_press() {
    let probe = segmented_probe();
    probe.set_selected(0);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, FILL);

    move_to(probe.window(), SEG_SECOND_HELD);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, HOVER_SEPARATOR);

    press_at(probe.window(), SEG_SECOND_HELD);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, SEPARATOR);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_SECOND, FILL);
}

#[test]
fn a_selected_segment_ignores_hover_and_darkens_on_press() {
    let probe = segmented_probe();
    probe.set_selected(0);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, CARD);

    move_to(probe.window(), (34.0, 36.0));
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, CARD);

    press_at(probe.window(), (34.0, 36.0));
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, SEPARATOR);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SEG_SIZE), SEG_SIZE, SEG_FIRST, CARD);
}

#[test]
fn a_dimmed_segment_ignores_hover_and_press() {
    let probe = segmented_probe();
    probe.set_selected(0);
    probe.set_dimmed(true);
    let rest = painted(SEG_SIZE);
    let rest = pixel(&rest, SEG_SIZE, DIM_SECOND);
    assert!(
        rest.0 > 8 && rest.0 < 30,
        "the dimmed control is not drawn: {rest:?}"
    );

    move_to(probe.window(), DIM_SECOND_HELD);
    assert_eq!(pixel(&painted(SEG_SIZE), SEG_SIZE, DIM_SECOND), rest);

    press_at(probe.window(), DIM_SECOND_HELD);
    assert_eq!(pixel(&painted(SEG_SIZE), SEG_SIZE, DIM_SECOND), rest);

    release_at(probe.window(), AWAY);
    assert_eq!(pixel(&painted(SEG_SIZE), SEG_SIZE, DIM_SECOND), rest);
}

const TAB_FIRST: (u32, u32) = (138, 28);
const TAB_SECOND: (u32, u32) = (138, 64);

#[test]
fn an_unselected_sidebar_tab_fills_from_black_through_grey_on_the_press() {
    let window = app_window();
    window.set_page(AppPage::Usage);
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_SECOND, GROUND);

    move_to(window.window(), (138.0, 64.0));
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_SECOND, HOVER_FILL);

    press_at(window.window(), (138.0, 64.0));
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_SECOND, FILL);

    release_at(window.window(), (700.0, 600.0));
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_SECOND, GROUND);
}

#[test]
fn a_selected_sidebar_tab_ignores_hover_and_darkens_on_press() {
    let window = app_window();
    window.set_page(AppPage::Usage);
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_FIRST, CARD);

    move_to(window.window(), (138.0, 28.0));
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_FIRST, CARD);

    press_at(window.window(), (138.0, 28.0));
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_FIRST, FILL);

    release_at(window.window(), (700.0, 600.0));
    assert_pixel(&painted(APP_SIZE), APP_SIZE, TAB_FIRST, CARD);
}

const BUTTON_CENTRE: (f32, f32) = (220.0, 36.0);

#[test]
fn the_about_button_walks_fill_separator_pressed_and_back() {
    let probe = about_probe();
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), FILL);

    move_to(probe.window(), BUTTON_CENTRE);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), SEPARATOR);

    press_at(probe.window(), BUTTON_CENTRE);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), PRESSED);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, (220, 36), FILL);
}

const ROW_SAMPLE: (u32, u32) = (200, 142);
const PLAIN_ROW_SAMPLE: (u32, u32) = (200, 190);

#[test]
fn a_linked_about_row_steps_over_the_card_and_back() {
    let probe = about_probe();
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, CARD);

    move_to(probe.window(), (200.0, 142.0));
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, HOVER_CARD);

    press_at(probe.window(), (200.0, 142.0));
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, FILL);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(PROBE_SIZE), PROBE_SIZE, ROW_SAMPLE, CARD);
}

#[test]
fn an_unlinked_about_row_ignores_hover_and_press() {
    let probe = about_probe();
    let rest = pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE);
    assert!(
        same(rest, CARD),
        "the plain row is not on the card: {rest:?}"
    );

    move_to(probe.window(), (200.0, 190.0));
    assert_eq!(
        pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE),
        rest
    );

    press_at(probe.window(), (200.0, 190.0));
    assert_eq!(
        pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE),
        rest
    );

    release_at(probe.window(), AWAY);
    assert_eq!(
        pixel(&painted(PROBE_SIZE), PROBE_SIZE, PLAIN_ROW_SAMPLE),
        rest
    );
}

fn install_point(probe: &AboutProbe) -> (u32, u32) {
    (
        probe.get_install_right() as u32 - 4,
        (probe.get_install_y() + probe.get_install_height() / 2.0) as u32,
    )
}

#[test]
fn the_update_button_lightens_on_hover_and_darkens_on_press() {
    let probe = about_probe();
    let at = install_point(&probe);
    let held = (at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    let rest = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    assert!(
        same(rest, BLUE),
        "the button does not rest on blue: {rest:?}"
    );

    move_to(probe.window(), held);
    let hot = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    assert!(
        hot.0 >= rest.0 && hot.1 >= rest.1 && hot.2 >= rest.2,
        "hover darkened the button: {hot:?} over {rest:?}"
    );
    assert!(
        hot != rest,
        "hover left the button at its resting colour: {hot:?}"
    );

    press_at(probe.window(), held);
    let cold = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    let darker = scaled(rest, 1.0 / 1.15);
    assert!(
        same(cold, darker),
        "the pressed button is {cold:?}, expected the blue darkened by 15%: {darker:?}"
    );
}

#[test]
fn a_disabled_update_button_ignores_hover_and_press() {
    let probe = about_probe();
    let at = (
        probe.get_dead_right() as u32 - 4,
        (probe.get_dead_y() + probe.get_dead_height() / 2.0) as u32,
    );
    let held = (at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    let rest = pixel(&painted(PROBE_SIZE), PROBE_SIZE, at);
    assert!(
        same(rest, FILL),
        "the disabled button is not grey: {rest:?}"
    );

    move_to(probe.window(), held);
    assert_eq!(pixel(&painted(PROBE_SIZE), PROBE_SIZE, at), rest);

    press_at(probe.window(), held);
    assert_eq!(pixel(&painted(PROBE_SIZE), PROBE_SIZE, at), rest);

    release_at(probe.window(), AWAY);
    assert_eq!(pixel(&painted(PROBE_SIZE), PROBE_SIZE, at), rest);
}

#[test]
fn a_held_update_button_loses_the_press_colour_when_it_is_disabled() {
    let island = magic_island_ui_island::test_platform::island_in_bundled_font();
    island.set_notch_gap(320.0);
    island.set_loading(false);
    island.set_ring_visible(false);
    island.set_update_shown(true);
    island.set_update_enabled(true);
    island.set_update_label(slint::SharedString::from("Update 0.2.0"));
    island.set_expansion(1.0);
    let size: Size = (900, 300);
    let data = painted(size);
    let x0 = island.get_island_x().max(0.0) as u32;
    let x1 = (island.get_island_x() + island.get_island_width()).min(size.0 as f32 - 1.0) as u32;
    let blue: Vec<(u32, u32)> = (0..36u32)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let p = pixel(&data, size, (*x, *y));
            p.2 > 150 && p.2.saturating_sub(p.0) > 90 && p.2.saturating_sub(p.1) > 50
        })
        .collect();
    assert!(!blue.is_empty(), "the update button does not rest on blue");
    let left = blue.iter().map(|(x, _)| *x).min().expect("blue pixels");
    let right = blue.iter().map(|(x, _)| *x).max().expect("blue pixels");
    let top = blue.iter().map(|(_, y)| *y).min().expect("blue pixels");
    let bottom = blue.iter().map(|(_, y)| *y).max().expect("blue pixels");
    let sample = (right - 3, (top + bottom) / 2);
    let held = (
        (left + right) as f32 / 2.0 + 0.5,
        (top + bottom) as f32 / 2.0 + 0.5,
    );
    assert_pixel(&painted(size), size, sample, BLUE);

    move_to(island.window(), held);
    let hot = pixel(&painted(size), size, sample);
    let rest = BLUE;
    assert!(
        hot.0 >= rest.0 && hot.1 >= rest.1 && hot.2 >= rest.2 && hot != rest,
        "hover left the button at {hot:?}, expected brighter than {rest:?}"
    );

    press_at(island.window(), held);
    let cold = pixel(&painted(size), size, sample);
    let darker = scaled(BLUE, 1.0 / 1.15);
    assert!(
        same(cold, darker),
        "the pressed button is {cold:?}, expected the blue darkened by 15%: {darker:?}"
    );

    island.set_update_enabled(false);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_pixel(&painted(size), size, sample, FILL);
}

const FIELD_SAMPLE: (u32, u32) = (255, 44);
const FIELD_HELD: (f32, f32) = (255.0, 44.0);
const FIELD_TAP: (f32, f32) = (160.0, 36.0);
const POPUP_SIZE: Size = (240, 92);
const ROW_SAMPLE_POINT: (u32, u32) = (214, 46);
const ROW_HELD: (f32, f32) = (214.0, 46.0);

fn options(count: usize) -> slint::ModelRc<slint::SharedString> {
    let labels: Vec<slint::SharedString> = (0..count)
        .map(|index| slint::SharedString::from(format!("Font {index}")))
        .collect();
    slint::ModelRc::new(slint::VecModel::from(labels))
}

fn dropdown_probe() -> DropdownProbe {
    magic_island_ui_kit::test_platform::install();
    let probe = DropdownProbe::new().expect("the dropdown probe on the software platform");
    probe.set_options(options(3));
    probe.set_selected(0);
    probe
}

#[test]
fn the_closed_dropdown_field_walks_fill_separator_pressed_and_back() {
    let probe = dropdown_probe();
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, FILL);

    move_to(probe.window(), FIELD_HELD);
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, SEPARATOR);

    press_at(probe.window(), FIELD_HELD);
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, PRESSED);

    release_at(probe.window(), (300.0, 340.0));
    assert!(!probe.get_open(), "releasing outside opened the popup");
    assert_pixel(&painted((320, 360)), (320, 360), FIELD_SAMPLE, FILL);
}

#[test]
fn a_dropdown_row_fills_on_hover_and_darkens_on_press() {
    let probe = dropdown_probe();
    tap(probe.window(), FIELD_TAP);
    assert!(probe.get_open(), "the popup did not open");
    let popup = last_window().expect("the popup is its own window");

    move_to(popup.window(), ROW_HELD);
    assert_pixel(
        &painted_window(&popup, POPUP_SIZE),
        POPUP_SIZE,
        ROW_SAMPLE_POINT,
        FILL,
    );

    press_at(popup.window(), ROW_HELD);
    assert_pixel(
        &painted_window(&popup, POPUP_SIZE),
        POPUP_SIZE,
        ROW_SAMPLE_POINT,
        SEPARATOR,
    );
}

const REFRESH_SIZE: Size = (872, 620);

#[test]
fn the_round_refresh_button_walks_fill_separator_pressed_and_back() {
    let window = app_window();
    window.set_page(AppPage::Usage);
    let usage = window.global::<crate::UsageState>();
    usage.set_loading(false);
    painted(REFRESH_SIZE);
    let at = (
        window.get_refresh_x() as u32 + 24,
        window.get_refresh_y() as u32 + 24,
    );
    let held = (at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, FILL);

    move_to(window.window(), held);
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, SEPARATOR);

    press_at(window.window(), held);
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, PRESSED);

    release_at(window.window(), (700.0, 600.0));
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, FILL);
}

const REMOVE_AREA: Area = (318, 148, 36, 36);
const REMOVE_HELD: (f32, f32) = (334.0, 164.0);
const CROSS_INK: u8 = 100;
const OFF_TRACK: (u32, u32) = (60, 35);
const OFF_HELD: (f32, f32) = (45.5, 35.5);
const ON_TRACK: (u32, u32) = (31, 85);
const ON_HELD: (f32, f32) = (45.5, 85.5);
const OFF_ROW_Y: u32 = 35;
const ON_ROW_Y: u32 = 85;
const TRACK_FROM: u32 = 20;
const TRACK_TO: u32 = 72;

#[test]
fn the_removal_cross_darkens_under_the_press_and_keeps_its_ink() {
    let probe = switch_probe();
    let rest = painted(SWITCH_SIZE);
    let ink = brightest(&rest, SWITCH_SIZE, REMOVE_AREA);
    assert!(ink > CROSS_INK, "the cross is not drawn here: {ink}");
    assert_eq!(count_colour(&rest, SWITCH_SIZE, REMOVE_AREA, PRESSED), 0);

    move_to(probe.window(), REMOVE_HELD);
    let hovered = painted(SWITCH_SIZE);
    assert!(
        count_colour(&hovered, SWITCH_SIZE, REMOVE_AREA, SEPARATOR) > 100,
        "hovering the cross did not fill it with the separator"
    );

    press_at(probe.window(), REMOVE_HELD);
    let held = painted(SWITCH_SIZE);
    assert!(
        count_colour(&held, SWITCH_SIZE, REMOVE_AREA, PRESSED) > 100,
        "pressing the cross did not fill it with the pressed colour"
    );
    let kept = brightest(&held, SWITCH_SIZE, REMOVE_AREA);
    assert!(
        kept >= ink,
        "the cross faded under the press: its brightest pixel is {kept}, at rest it was {ink}"
    );
}

#[test]
fn the_off_switch_track_steps_to_the_separator_on_hover_and_press() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, FILL);

    move_to(probe.window(), OFF_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, SEPARATOR);

    press_at(probe.window(), OFF_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, SEPARATOR);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, OFF_TRACK, FILL);
}

#[test]
fn the_on_switch_track_brightens_on_hover_and_press() {
    let probe = switch_probe();
    probe.set_on_checked(true);
    let rest = pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK);
    assert!(
        same(rest, GREEN),
        "the switch does not rest on green: {rest:?}"
    );
    let lifted = scaled(rest, 1.1);

    move_to(probe.window(), ON_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK, lifted);

    press_at(probe.window(), ON_HELD);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK, lifted);

    release_at(probe.window(), AWAY);
    assert_pixel(&painted(SWITCH_SIZE), SWITCH_SIZE, ON_TRACK, GREEN);
}

fn knob_width(y: u32) -> u32 {
    let data = painted(SWITCH_SIZE);
    let (first, last) = knob_span(&data, SWITCH_SIZE.0, y, TRACK_FROM, TRACK_TO);
    assert!(
        first >= TRACK_FROM && last < TRACK_TO,
        "the knob left the track: {}..{} while the track is {TRACK_FROM}..{TRACK_TO}",
        first,
        last
    );
    last - first + 1
}

#[test]
fn the_off_switch_knob_widens_toward_the_centre_while_held() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    let rest = knob_width(OFF_ROW_Y);
    assert!(
        (i32::try_from(rest).expect("positive") - 27).abs() <= 2,
        "the resting knob is {rest} px wide, expected 27"
    );

    hold_at(probe.window(), OFF_HELD);
    let held = knob_width(OFF_ROW_Y);
    assert!(
        (i32::try_from(held).expect("positive") - 33).abs() <= 2,
        "the held knob is {held} px wide, expected 33"
    );
    assert!(held > rest + 3, "the knob did not widen: {rest} to {held}");
}

#[test]
fn the_on_switch_knob_widens_toward_the_centre_while_held() {
    let probe = switch_probe();
    probe.set_on_checked(true);
    let rest = knob_width(ON_ROW_Y);
    assert!(
        (i32::try_from(rest).expect("positive") - 27).abs() <= 2,
        "the resting knob is {rest} px wide, expected 27"
    );

    hold_at(probe.window(), ON_HELD);
    let held = knob_width(ON_ROW_Y);
    assert!(
        (i32::try_from(held).expect("positive") - 33).abs() <= 2,
        "the held knob is {held} px wide, expected 33"
    );
    assert!(held > rest + 3, "the knob did not widen: {rest} to {held}");
}

fn advance(ms: u64) {
    magic_island_ui_kit::offscreen::set_virtual_time(
        magic_island_ui_kit::offscreen::now() + Duration::from_millis(ms),
    );
    slint::platform::update_timers_and_animations();
}

fn white_span(data: &[Rgb8Pixel], y: u32, from: u32, to: u32) -> Option<(u32, u32)> {
    let mut lit = (from..to).filter(|x| {
        let p = &data[(y * SWITCH_SIZE.0 + x) as usize];
        p.r > 200 && p.g > 200 && p.b > 200
    });
    let first = lit.clone().next();
    let last = lit.next_back();
    match (first, last) {
        (Some(first), Some(last)) => Some((first, last)),
        _ => None,
    }
}

fn assert_knob_frames(
    row_y: u32,
    track_top: u32,
    track_bottom: u32,
    rest_edge: u32,
    pin_right: bool,
    when: &str,
) {
    for _ in 0..12 {
        advance(25);
        let data = painted(SWITCH_SIZE);
        for y in track_top..=track_bottom {
            for x in (TRACK_FROM - 10)..(TRACK_TO + 10) {
                let p = pixel(&data, SWITCH_SIZE, (x, y));
                if p.0 > 200 && p.1 > 200 && p.2 > 200 {
                    assert!(
                        (TRACK_FROM..TRACK_TO).contains(&x),
                        "a white knob pixel sat at ({x}, {y}) while the track is \
                         {TRACK_FROM}..{TRACK_TO}, {when}"
                    );
                }
            }
        }
        let (first, last) = white_span(&data, row_y, TRACK_FROM, TRACK_TO)
            .unwrap_or_else(|| panic!("the knob vanished from the row, {when}"));
        let edge = if pin_right { last } else { first };
        assert!(
            edge.abs_diff(rest_edge) <= 1,
            "the knob edge sat at {edge} while its rest position was {rest_edge}, {when}"
        );
    }
}

#[test]
fn the_on_switch_knob_stays_in_the_track_while_it_animates() {
    let probe = switch_probe();
    probe.set_on_checked(true);
    move_to(probe.window(), ON_HELD);
    let rest = painted(SWITCH_SIZE);
    let (_, rest_right) =
        white_span(&rest, ON_ROW_Y, TRACK_FROM, TRACK_TO).expect("the knob at rest");

    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(ON_HELD.0, ON_HELD.1),
        button: PointerEventButton::Left,
    });
    assert_knob_frames(ON_ROW_Y, 70, 100, rest_right, true, "after the press");

    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(ON_HELD.0, ON_HELD.1),
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerExited);
    assert_knob_frames(ON_ROW_Y, 70, 100, rest_right, true, "after the release");
}

#[test]
fn the_off_switch_knob_stays_in_the_track_while_it_animates() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    move_to(probe.window(), OFF_HELD);
    let rest = painted(SWITCH_SIZE);
    let (rest_left, _) =
        white_span(&rest, OFF_ROW_Y, TRACK_FROM, TRACK_TO).expect("the knob at rest");

    probe.window().dispatch_event(WindowEvent::PointerPressed {
        position: slint::LogicalPosition::new(OFF_HELD.0, OFF_HELD.1),
        button: PointerEventButton::Left,
    });
    assert_knob_frames(OFF_ROW_Y, 20, 50, rest_left, false, "after the press");

    probe.window().dispatch_event(WindowEvent::PointerReleased {
        position: slint::LogicalPosition::new(OFF_HELD.0, OFF_HELD.1),
        button: PointerEventButton::Left,
    });
    probe.window().dispatch_event(WindowEvent::PointerExited);
    assert_knob_frames(OFF_ROW_Y, 20, 50, rest_left, false, "after the release");
}

#[test]
fn a_press_and_release_on_the_switch_toggles_it_once() {
    let probe = switch_probe();
    probe.set_off_checked(false);
    let toggles = Rc::new(Cell::new(0));
    let last = Rc::new(Cell::new(false));
    let count = toggles.clone();
    let seen = last.clone();
    probe.on_off_toggled(move |value| {
        count.set(count.get() + 1);
        seen.set(value);
    });

    move_to(probe.window(), OFF_HELD);
    press_at(probe.window(), OFF_HELD);
    release_at(probe.window(), OFF_HELD);

    assert_eq!(toggles.get(), 1, "a press and release did not toggle once");
    assert!(last.get(), "the switch toggled off instead of on");
}
