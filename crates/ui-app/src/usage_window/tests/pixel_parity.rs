use super::*;

pub(super) fn full_render(report: &UsageReport, hovered: Option<usize>) -> Vec<slint::Rgb8Pixel> {
    full_render_scrolled(report, hovered, 0.0, &[])
}

pub(super) fn full_render_scrolled(
    report: &UsageReport,
    hovered: Option<usize>,
    scroll: f32,
    limits: &[LimitGroup],
) -> Vec<slint::Rgb8Pixel> {
    let (window, panel) = attached(report, 1);
    push_limits(&panel.handle, limits, clock());
    state(&window).set_scroll_y(scroll);
    let_the_scrollbar_fade();
    magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, SCREEN_HEIGHT);
    if let Some(index) = hovered {
        pointer_to(&window, over_point(&window, index, report.points.len()));
    }
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(SCREEN_WIDTH, SCREEN_HEIGHT)
}

pub(super) struct ReusedScreen {
    pub(super) window: AppWindow,
    pub(super) panel: Rc<UsagePanel>,
    pub(super) screen: Rc<slint::platform::software_renderer::MinimalSoftwareWindow>,
    pub(super) pixels: Vec<slint::Rgb8Pixel>,
}

impl ReusedScreen {
    pub(super) fn open(report: &UsageReport) -> ReusedScreen {
        magic_island_ui_kit::test_platform::install();
        magic_island_ui_kit::test_platform::reuse_the_buffer_of_the_next_window();
        let (window, panel) = attached(report, 1);
        let screen =
            magic_island_ui_kit::test_platform::last_window().expect("the reused-buffer window");
        let mut shown = ReusedScreen {
            window,
            panel,
            screen,
            pixels: vec![slint::Rgb8Pixel::default(); (SCREEN_WIDTH * SCREEN_HEIGHT) as usize],
        };
        shown.redraw();
        shown
    }

    pub(super) fn redraw(&mut self) {
        let_the_scrollbar_fade();
        magic_island_ui_kit::test_platform::redraw_into(
            &self.screen,
            &mut self.pixels,
            SCREEN_WIDTH,
            SCREEN_HEIGHT,
        );
    }

    pub(super) fn wheel(&mut self, delta_y: f32) {
        let (x, y) = (
            self.window.get_chart_x() - 200.0,
            self.window.get_chart_y() + 20.0,
        );
        self.window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: slint::LogicalPosition::new(x, y),
                delta_x: 0.0,
                delta_y,
            });
        self.redraw();
    }
}

#[test]
fn a_scrolled_chart_matches_a_full_render() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    for scroll in [37.0, 13.0, 160.0, 90.0, 0.0] {
        state(&screen.window).set_scroll_y(scroll);
        screen.redraw();
        assert_same_pixels(
            &screen.pixels,
            &full_render_scrolled(&report, None, scroll, &[]),
            &format!("scrolled to {scroll}"),
        );
    }
}

#[test]
fn a_chart_scrolled_by_the_wheel_matches_a_full_render() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    for delta in [-40.0, -40.0, 25.0] {
        screen.wheel(delta);
        let scroll = screen.window.get_scrolled_by();
        assert_same_pixels(
            &screen.pixels,
            &full_render_scrolled(&report, None, scroll, &[]),
            &format!("after a wheel step of {delta} to {scroll}"),
        );
    }
    assert!(
        screen.window.get_scrolled_by() > 0.0,
        "the wheel does not scroll"
    );
}

#[test]
fn the_chart_matches_a_full_render_after_a_refresh() {
    let report = ridge_report();
    let mut screen = ReusedScreen::open(&report);
    state(&screen.window).set_scroll_y(37.0);
    screen.redraw();
    screen.panel.refresh();
    screen.redraw();
    deliver(&screen.panel.handle, report.clone());
    screen.redraw();
    assert_same_pixels(
        &screen.pixels,
        &full_render(&report, None),
        "after a refresh",
    );
}

fn let_the_scrollbar_fade() {
    magic_island_ui_kit::test_platform::finish_animations();
    magic_island_ui_kit::test_platform::finish_animations();
}

pub(super) fn assert_same_pixels(
    partial: &[slint::Rgb8Pixel],
    full: &[slint::Rgb8Pixel],
    when: &str,
) {
    let width = SCREEN_WIDTH as usize;
    let differing: Vec<(usize, usize)> = (0..partial.len())
        .filter(|&at| partial[at] != full[at])
        .map(|at| (at % width, at / width))
        .collect();
    let Some(&(x, y)) = differing.first() else {
        return;
    };
    let right = differing.iter().map(|pixel| pixel.0).max().unwrap_or(x);
    let bottom = differing.iter().map(|pixel| pixel.1).max().unwrap_or(y);
    panic!(
        "{when}: {} pixels differ from a full render, first at ({x}, {y}) {:?} vs {:?}, up to ({right}, {bottom})",
        differing.len(),
        partial[y * width + x],
        full[y * width + x]
    );
}

#[test]
fn a_partly_repainted_chart_matches_a_full_render() {
    let report = ridge_report();
    let count = report.points.len();
    magic_island_ui_kit::test_platform::install();
    magic_island_ui_kit::test_platform::reuse_the_buffer_of_the_next_window();
    let (window, _panel) = attached(&report, 1);
    let screen =
        magic_island_ui_kit::test_platform::last_window().expect("the reused-buffer window");
    let mut pixels = vec![slint::Rgb8Pixel::default(); (SCREEN_WIDTH * SCREEN_HEIGHT) as usize];
    let redraw = |pixels: &mut Vec<slint::Rgb8Pixel>| {
        magic_island_ui_kit::test_platform::redraw_into(
            &screen,
            pixels,
            SCREEN_WIDTH,
            SCREEN_HEIGHT,
        );
    };
    redraw(&mut pixels);
    for index in [3, 4, 9, 10, 20, 21, 12] {
        pointer_to(&window, over_point(&window, index, count));
        redraw(&mut pixels);
    }
    assert_same_pixels(&pixels, &full_render(&report, Some(12)), "while hovered");
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerExited);
    redraw(&mut pixels);
    assert_same_pixels(
        &pixels,
        &full_render(&report, None),
        "after the pointer left",
    );
    state(&window).invoke_tab_chosen(0);
    redraw(&mut pixels);
    state(&window).invoke_tab_chosen(1);
    redraw(&mut pixels);
    assert_same_pixels(&pixels, &full_render(&report, None), "after a tab switch");
}
