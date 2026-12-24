use crate::IslandWindow;
use crate::bridge::{CollapsedView, ExpandedView, IslandOdometers, PanelLimits};
use magic_island_ui_kit::test_platform::{
    install, render_last_window, render_last_window_to_buffer,
};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 200;
const SEPARATOR_PX: f32 = 1.0;
const POSITION_TOLERANCE_PX: f32 = 0.01;
const PANEL_X_PX: f32 = 350.0;

struct Scene {
    island: IslandWindow,
    odometers: IslandOdometers,
}

#[derive(Debug)]
struct PillOnScreen {
    amount_x: f32,
    amount_y: f32,
    ring_x: f32,
    amount_ink: Vec<(u8, u8, u8)>,
}

fn pill(amount: &str) -> CollapsedView {
    CollapsedView {
        running: false,
        amount: amount.to_string(),
        speed: String::new(),
        count: 0,
        providers: Vec::new(),
        ring_visible: true,
        has_inner: false,
        outer_ring: None,
        inner_ring: None,
        ..Default::default()
    }
}

fn empty_panel() -> ExpandedView {
    ExpandedView {
        rows: Vec::new(),
        speed_column: false,
        share_column: false,
        empty_text: String::new(),
        machines: Vec::new(),
        limits: PanelLimits::default(),
        today: "$0.00".to_string(),
        week: "$0.00".to_string(),
        month: "$0.00".to_string(),
        shares_visible: false,
        model_slices: Vec::new(),
        model_legend: Vec::new(),
        agent_slices: Vec::new(),
        agent_legend: Vec::new(),
        model_total: String::new(),
        agent_total: String::new(),
        model_sweeps: Vec::new(),
        agent_sweeps: Vec::new(),
        share_legend_rows: 0,
    }
}

fn island_at(h_align: f32, v_align: f32) -> Scene {
    install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_h_align(h_align);
    island.set_v_align(v_align);
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &pill("9999"));
    render_last_window(WIDTH, HEIGHT);
    Scene { island, odometers }
}

fn expand(scene: &Scene) {
    scene.island.set_expansion(1.0);
    scene.odometers.show_expanded(&scene.island, &empty_panel());
    render_last_window(WIDTH, HEIGHT);
}

fn pixel_at(buffer: &[slint::Rgb8Pixel], x: usize, y: usize) -> (u8, u8, u8) {
    let pixel = buffer[y * WIDTH as usize + x];
    (pixel.r, pixel.g, pixel.b)
}

fn pill_on_screen(island: &IslandWindow) -> PillOnScreen {
    let buffer = render_last_window_to_buffer(WIDTH, HEIGHT);
    let left = island.get_amount_x().round() as usize;
    let right = (island.get_amount_x() + island.get_amount_digit_width() * 4.0).ceil() as usize;
    let top = island.get_amount_y().round() as usize;
    let bottom = top + island.get_amount_digit_height().ceil() as usize;
    let mut amount_ink = Vec::new();
    for y in top..bottom {
        for x in left..right {
            amount_ink.push(pixel_at(&buffer, x, y));
        }
    }
    PillOnScreen {
        amount_x: island.get_amount_x(),
        amount_y: island.get_amount_y(),
        ring_x: island.get_ring_x(),
        amount_ink,
    }
}

#[test]
fn the_pill_row_keeps_its_place_and_its_paint_while_the_island_expands() {
    for (h_align, v_align) in [
        (0.0, 0.0),
        (0.5, 0.0),
        (1.0, 0.0),
        (0.0, 1.0),
        (0.5, 1.0),
        (1.0, 1.0),
    ] {
        let scene = island_at(h_align, v_align);
        let collapsed = pill_on_screen(&scene.island);
        expand(&scene);
        let expanded = pill_on_screen(&scene.island);
        let case = format!("h-align {h_align}, v-align {v_align}");
        assert!(
            (expanded.amount_x - collapsed.amount_x).abs() < POSITION_TOLERANCE_PX,
            "{case}: amount moved in x from {} to {}",
            collapsed.amount_x,
            expanded.amount_x
        );
        assert!(
            (expanded.amount_y - collapsed.amount_y).abs() < POSITION_TOLERANCE_PX,
            "{case}: amount moved in y from {} to {}",
            collapsed.amount_y,
            expanded.amount_y
        );
        assert!(
            (expanded.ring_x - collapsed.ring_x).abs() < POSITION_TOLERANCE_PX,
            "{case}: ring moved in x from {} to {}",
            collapsed.ring_x,
            expanded.ring_x
        );
        assert!(
            expanded
                .amount_ink
                .iter()
                .any(|&(r, g, b)| r != 0 || g != 0 || b != 0),
            "{case}: the pill row paints nothing while expanded"
        );
        assert_eq!(
            expanded.amount_ink, collapsed.amount_ink,
            "{case}: the pill row changed its paint while expanded"
        );
    }
}

#[test]
fn the_expanded_island_is_the_pill_row_then_a_separator_then_the_panel() {
    let scene = island_at(0.5, 0.0);
    expand(&scene);
    let island = &scene.island;
    let expected = island.get_collapsed_height() + SEPARATOR_PX + island.get_panel_height();
    assert!(
        (island.get_expanded_height() - expected).abs() < POSITION_TOLERANCE_PX,
        "expanded height {} is not collapsed {} + separator {SEPARATOR_PX} + panel {}",
        island.get_expanded_height(),
        island.get_collapsed_height(),
        island.get_panel_height()
    );
}

#[test]
fn no_line_is_drawn_between_the_pill_row_and_the_panel() {
    for v_align in [0.0, 1.0] {
        let scene = island_at(0.5, v_align);
        expand(&scene);
        let island = &scene.island;
        let buffer = render_last_window_to_buffer(WIDTH, HEIGHT);
        let x = (island.get_island_x() + PANEL_X_PX).round() as usize;
        let row_height = island.get_collapsed_height();
        let line_top = if v_align < 0.5 {
            island.get_island_y() + row_height
        } else {
            island.get_island_y() + island.get_island_height() - row_height - SEPARATOR_PX
        };
        let line = line_top.round() as usize;
        let on_line = pixel_at(&buffer, x, line);
        assert_eq!(
            on_line,
            pixel_at(&buffer, x, line - 2),
            "v-align {v_align}: a line above the panel"
        );
        assert_eq!(
            on_line,
            pixel_at(&buffer, x, line + 2),
            "v-align {v_align}: a line below the pill row"
        );
    }
}
