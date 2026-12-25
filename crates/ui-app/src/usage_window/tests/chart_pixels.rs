use super::*;
use magic_island_ui_kit::test_platform::advance_time;
use std::time::Duration;
#[test]
fn the_chart_fills_its_column_and_the_last_point_is_drawn_at_its_edge() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let chart_x = window.get_chart_x();
    let chart_width = window.get_chart_width();
    assert!(
        chart_x + chart_width >= 674.0,
        "the chart ends at {} instead of the column edge before the scroll bar",
        chart_x + chart_width
    );
    let chart_x = chart_x.round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let right = (chart_x + chart_width.round() as usize) - 2;
    let drawn_at_the_edge = ((chart_y + 2)..(chart_y + 148)).any(|y| {
        let pixel = &buffer[y * (712 + SIDEBAR) + right];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    });
    assert!(
        drawn_at_the_edge,
        "nothing is drawn at the right edge of the widened chart"
    );
}

#[test]
fn the_dominant_layers_line_is_drawn_in_its_own_colour() {
    let mut report = report();
    report.points[1].providers = Some(vec![
        used(Provider::Claude, 60.0, 4_000_000),
        used(Provider::OpenCode, 0.31, 12_345),
    ]);
    report.points[2].providers = Some(vec![used(Provider::Claude, 5200.00, 300_000_000)]);
    let window = shown(report);
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let chart_x = window.get_chart_x().round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let chart_w = window.get_chart_width().round() as usize;
    let x = chart_x + chart_w - 4;
    let top = (chart_y + 2..chart_y + 140)
        .find(|&y| {
            let pixel = &buffer[y * (712 + SIDEBAR) + x];
            let high = pixel.r.max(pixel.g).max(pixel.b);
            let low = pixel.r.min(pixel.g).min(pixel.b);
            high > 60 && high.saturating_sub(low) > 40
        })
        .expect("the chart stays empty");
    let pixel = &buffer[top * (712 + SIDEBAR) + x];
    assert!(
        pixel.r > pixel.b,
        "the first lit pixel at x={x} is rgb({}, {}, {}), not the dominant layer's colour",
        pixel.r,
        pixel.g,
        pixel.b
    );
}

#[test]
fn the_chart_grows_with_the_window_and_is_drawn_to_its_right_edge() {
    let mut widths = Vec::new();
    for width in [(712usize + SIDEBAR), (1060 + SIDEBAR)] {
        let (window, buffer) = window_at(&month_report(), width, 700);
        let chart_x = window.get_chart_x().round() as usize;
        let chart_y = window.get_chart_y().round() as usize;
        let chart_width = window.get_chart_width().round() as usize;
        let right = chart_x + chart_width - 2;
        let drawn = (chart_y + 2..chart_y + 148).any(|y| {
            let pixel = &buffer[y * width + right];
            pixel.r > 120 && pixel.r > pixel.b
        });
        assert!(
            drawn,
            "the Claude line does not reach x={right} at width {width}"
        );
        widths.push(chart_width);
    }
    assert!(
        widths[1] >= widths[0] + 300,
        "the chart is {} px wide at 712 and {} px at 1060",
        widths[0],
        widths[1]
    );
}

#[test]
fn opencode_lies_on_the_baseline_where_it_spent_nothing() {
    let (window, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let chart_x = window.get_chart_x().round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let chart_width = window.get_chart_width().round() as usize;
    let blue = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.b as i16 - pixel.r as i16 > 100;
    let columns = (chart_x + 10..chart_x + chart_width / 2)
        .filter(|&x| (chart_y + 140..chart_y + 150).any(|y| blue(&buffer[y * (712 + SIDEBAR) + x])))
        .count();
    assert!(
        columns >= chart_width / 2 - 20,
        "the OpenCode line is on the baseline in only {columns} columns of the left half"
    );
}

#[test]
fn the_type_strip_is_one_bar_without_gaps_and_with_round_ends() {
    let (window, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let x0 = window.get_types_x().round() as usize;
    let y0 = window.get_types_y().round() as usize;
    let width = window.get_types_width().round() as usize;
    let middle = y0 + 5;
    let dark: Vec<usize> = (x0 + 6..x0 + width - 6)
        .filter(|&x| brightness(&buffer[middle * (712 + SIDEBAR) + x]) <= 60)
        .collect();
    assert!(dark.is_empty(), "the bar has dark gaps at x={dark:?}");
    assert!(
        brightness(&buffer[y0 * (712 + SIDEBAR) + x0]) <= 40,
        "the left end of the bar is square"
    );
    assert!(
        brightness(&buffer[y0 * (712 + SIDEBAR) + x0 + width - 1]) <= 40,
        "the right end of the bar is square"
    );
}

#[test]
fn a_lone_point_is_drawn_in_its_own_agents_colour_whole_at_the_edge() {
    let mut values: Vec<Option<(f64, f64)>> = vec![None; 29];
    values.push(Some((40.0, 0.0)));
    let lone = daily(&values);
    let layers = chart_layers(&lone, false, view());
    assert_eq!(
        layers.len(),
        1,
        "a Claude-only point grows an OpenCode layer"
    );
    assert_eq!(
        layers[0].stroke_commands.as_str(),
        "M984.0,0.0 L1000.0,0.0",
        "the lone point at the right edge is cut in half"
    );
    let (window, buffer) = window_at(&lone, 712 + SIDEBAR, 700);
    let chart_x = window.get_chart_x().round() as usize;
    let chart_y = window.get_chart_y().round() as usize;
    let chart_width = window.get_chart_width().round() as usize;
    let orange = |pixel: &slint::Rgb8Pixel| pixel.r > 150 && pixel.r > pixel.b + 60;
    let blue = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.b > pixel.r + 60;
    let right = chart_x + chart_width;
    let near_top: Vec<&slint::Rgb8Pixel> = (chart_y..chart_y + 4)
        .flat_map(|y| (right - 10..right).map(move |x| (x, y)))
        .map(|(x, y)| &buffer[y * (712 + SIDEBAR) + x])
        .collect();
    let orange_columns = (right - 10..right)
        .filter(|&x| (chart_y..chart_y + 4).any(|y| orange(&buffer[y * (712 + SIDEBAR) + x])))
        .count();
    assert!(
        orange_columns >= 5,
        "the lone Claude point is only {orange_columns} px wide in orange"
    );
    assert!(
        !near_top.iter().any(|pixel| blue(pixel)),
        "the lone Claude point carries a blue OpenCode mark"
    );
}

#[test]
fn a_chart_beside_many_agents_is_drawn_and_followed_down_to_its_bottom() {
    const LINE: usize = 712 + SIDEBAR;
    let (window, _panel) = attached(&with_agents(6, month_report()), 0);
    let draw = || {
        advance_time(Duration::from_millis(400));
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(LINE as u32, 700)
    };
    draw();
    let picture = draw();
    let height = window.get_chart_height();
    assert!(
        height > CHART_HEIGHT + 50.0,
        "the chart is {height} px tall"
    );
    let left = window.get_chart_x().round() as usize;
    let top = window.get_chart_y().round() as usize;
    let bottom = (window.get_chart_y() + height).round() as usize;
    let lit = |x: usize, y: usize| brightness(&picture[y * LINE + x]) > 60;
    let zero_is_at_the_bottom =
        (bottom - 8..bottom + 8).any(|y| (left - 48..left - 8).any(|x| lit(x, y)));
    assert!(zero_is_at_the_bottom, "no axis label at the bottom");
    let blue = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.b as i16 - pixel.r as i16 > 100;
    let on_the_baseline = (left + 10..left + 100)
        .filter(|&x| (bottom - 10..bottom).any(|y| blue(&picture[y * LINE + x])))
        .count();
    assert!(on_the_baseline > 80, "the curve ends above the bottom");
    let near_the_bottom = window.get_chart_y() + height - 5.0;
    let middle = window.get_chart_x() + window.get_chart_width() / 2.0;
    pointer_to(&window, (middle, near_the_bottom));
    assert!(state(&window).get_hovered());
    let hovered = draw();
    let line = left + window.get_line_x().round() as usize;
    let gaps = (top + 5..bottom - 5)
        .filter(|&y| brightness(&hovered[y * LINE + line]) < 100)
        .count();
    assert_eq!(gaps, 0, "the hover line has gaps");
    let centre_of_the_card = window.get_card_y() + window.get_card_height() / 2.0;
    assert!(
        (centre_of_the_card - height / 2.0).abs() <= 1.0,
        "{centre_of_the_card} of {height}"
    );
}
