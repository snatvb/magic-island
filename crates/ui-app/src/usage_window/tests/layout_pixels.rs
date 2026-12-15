use super::*;
#[test]
fn the_totals_row_is_six_even_columns_in_one_line_at_the_wide_size() {
    let (window, buffer) = window_at(&report(), 712 + SIDEBAR, 760);
    let x0 = window.get_totals_x().round() as usize;
    let y0 = window.get_totals_y().round() as usize;
    let width = window.get_totals_width().round() as usize;
    let height = window.get_totals_height().round() as usize;
    assert!(
        height < 60,
        "the totals row wraps at 712 px: {height} px tall"
    );
    let lit = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let column = width / 6;
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for part in 0..6 {
        let to = if part == 5 {
            width
        } else {
            (part + 1) * column
        };
        let lit_columns: Vec<usize> = (part * column..to)
            .filter(|&x| (y0..y0 + height).any(|y| lit(x0 + x, y)))
            .collect();
        assert!(
            lit_columns.len() >= 20,
            "column {part} of the totals row has only {} lit columns of text",
            lit_columns.len()
        );
        edges.push((lit_columns[0], lit_columns[lit_columns.len() - 1]));
    }
    for pair in edges.windows(2) {
        assert!(
            pair[1].0 > pair[0].1,
            "totals columns overlap at 712 px: {edges:?}"
        );
    }
}

#[test]
fn the_totals_row_wraps_into_two_rows_of_three_at_the_minimum_width() {
    let (window, buffer) = window_at(&report(), 560 + SIDEBAR, 760);
    let x0 = window.get_totals_x().round() as usize;
    let y0 = window.get_totals_y().round() as usize;
    let width = window.get_totals_width().round() as usize;
    let height = window.get_totals_height().round() as usize;
    assert!(
        (66..=90).contains(&height),
        "the totals row is not two rows of three at 560 px: {height} px tall"
    );
    let lit = |x: usize, y: usize| {
        let pixel = &buffer[y * (560 + SIDEBAR) + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let column = width / 3;
    let half = height / 2;
    for line in 0..2 {
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for part in 0..3 {
            let to = if part == 2 {
                width
            } else {
                (part + 1) * column
            };
            let top = y0 + line * half;
            let lit_columns: Vec<usize> = (part * column..to)
                .filter(|&x| (top..top + half).any(|y| lit(x0 + x, y)))
                .collect();
            assert!(
                lit_columns.len() >= 20,
                "row {line} column {part} of the totals has only {} lit columns of text",
                lit_columns.len()
            );
            edges.push((lit_columns[0], lit_columns[lit_columns.len() - 1]));
        }
        for pair in edges.windows(2) {
            assert!(
                pair[1].0 > pair[0].1,
                "totals columns overlap in row {line} at 560 px: {edges:?}"
            );
        }
    }
    let rightmost = (0..width)
        .rev()
        .find(|&x| (y0..y0 + height).any(|y| lit(x0 + x, y)))
        .unwrap_or(0);
    assert!(
        rightmost >= column * 2 + column * 2 / 5,
        "the last totals value stops at x={rightmost}, so it is cut off"
    );
}

fn lit_bands(
    buffer: &[slint::Rgb8Pixel],
    width: usize,
    height: usize,
    x0: usize,
    x1: usize,
) -> Vec<(usize, usize)> {
    let mut bands: Vec<(usize, usize)> = Vec::new();
    for y in 0..height {
        if !(x0..x1).any(|x| {
            let pixel = &buffer[y * width + x];
            pixel.r.max(pixel.g).max(pixel.b) > 60
        }) {
            continue;
        }
        match bands.last_mut() {
            Some(band) if y <= band.1 + 1 => band.1 = y,
            _ => bands.push((y, y)),
        }
    }
    bands
}

fn runs(
    y0: usize,
    y1: usize,
    x0: usize,
    x1: usize,
    lit: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for x in x0..x1 {
        if !(y0..=y1).any(|y| lit(x, y)) {
            continue;
        }
        match out.last_mut() {
            Some(run) if x <= run.1 + 2 => run.1 = x,
            _ => out.push((x, x)),
        }
    }
    out
}

#[test]
fn the_total_is_drawn_whole_inside_the_scroll_area() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let white = |x: usize, y: usize| {
        let p = &buffer[y * (712 + SIDEBAR) + x];
        p.r > 200 && p.g > 200 && p.b > 200
    };
    let stray = (185..212).any(|y| (SIDEBAR..SIDEBAR + 20).any(|x| white(x, y)));
    assert!(!stray, "text is painted inside the left padding");
    let first = runs(185, 212, SIDEBAR + 20, SIDEBAR + 260, white)
        .into_iter()
        .next()
        .expect("nothing is drawn in the total row");
    assert!(
        first.1 - first.0 >= 10,
        "the first glyph of the total is only {} px wide, so the dollar sign is cut off",
        first.1 - first.0
    );
}

#[test]
fn the_agent_rows_carry_a_dot_in_their_colour() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let orange = |x: usize, y: usize| {
        let p = &buffer[y * (712 + SIDEBAR) + x];
        p.r > 150 && p.g > 60 && p.g < 180 && p.b < 140
    };
    let stray = (220..310).any(|y| (SIDEBAR..SIDEBAR + 20).any(|x| orange(x, y)));
    assert!(!stray, "the dot is painted inside the left padding");
    let dot = runs(220, 310, SIDEBAR + 20, SIDEBAR + 36, orange);
    assert!(
        !dot.is_empty(),
        "no orange dot left of the agent name in rows 220..310"
    );
    let report_with_models = report();
    state(&window).set_breakdown_choice(1);
    render(&window, &report_with_models);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let has_dot = (420..620).any(|y| {
        (SIDEBAR + 20..SIDEBAR + 30).any(|x| {
            let p = &buffer[y * (712 + SIDEBAR) + x];
            (p.r > 150 && p.g > 60 && p.g < 180 && p.b < 140)
                || (p.b > 150 && p.b as i16 - p.r as i16 > 100)
        })
    });
    assert!(has_dot, "no agent-coloured dot left of the model names");
}

#[test]
fn agent_names_are_drawn_not_elided_at_the_real_window_size() {
    let window = shown(report());
    state(&window).set_loading(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        620,
    );
    let white = |x: usize, y: usize| {
        let pixel = &buffer[y * (712 + SIDEBAR) + x];
        pixel.r > 200 && pixel.g > 200 && pixel.b > 200
    };
    let longest = runs(180, 360, SIDEBAR + 38, SIDEBAR + 100, white)
        .into_iter()
        .map(|(from, to)| to - from)
        .max()
        .unwrap_or(0);
    assert!(
        longest >= 35,
        "the longest white text run in the agent name column is {longest} px, so names are elided"
    );
}

#[test]
fn the_agents_list_stays_packed_under_the_total_in_a_tall_window() {
    let mut report = report();
    report.complete = true;
    let window = fresh_window();
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        1100,
    );
    let bands: Vec<(usize, usize)> =
        lit_bands(&buffer, 712 + SIDEBAR, 1100, SIDEBAR + 58, SIDEBAR + 78)
            .into_iter()
            .filter(|band| band.0 >= 180)
            .collect();
    assert!(
        bands.len() >= 3,
        "only {} text bands cross the agent-name column below the top bar",
        bands.len()
    );
    let total = bands[0];
    let first_agent = bands[2];
    assert!(
        first_agent.0.saturating_sub(total.1) <= 80,
        "the first agent row starts at y={} while the total ends at y={}",
        first_agent.0,
        total.1
    );
}

#[test]
fn each_legend_amount_sits_next_to_its_label() {
    let (window, buffer) = window_at(&month_report(), 712 + SIDEBAR, 700);
    let x0 = window.get_types_x().round() as usize;
    let y0 = window.get_legend_y().round() as usize;
    let lit: Vec<usize> = (x0..x0 + 160)
        .filter(|&x| (y0..y0 + 20).any(|y| brightness(&buffer[y * (712 + SIDEBAR) + x]) > 60))
        .collect();
    let mut groups: Vec<(usize, usize)> = Vec::new();
    for x in lit {
        match groups.last_mut() {
            Some(group) if x <= group.1 + 4 => group.1 = x,
            _ => groups.push((x, x)),
        }
    }
    assert!(
        groups.len() >= 3,
        "the first legend item shows no swatch, label and amount: {groups:?}"
    );
    let gap = groups[2].0 - groups[1].1;
    assert!(
        gap <= 12,
        "the amount starts {gap} px after its label: {groups:?}"
    );
}

#[test]
fn nothing_is_drawn_under_the_scroll_bar_at_any_width() {
    let fluent_scroll_bar = 14.0;
    for width in [(560usize + SIDEBAR), 712 + SIDEBAR, (1060 + SIDEBAR)] {
        let (window, buffer) = window_at(&month_report(), width, 700);
        let bar_left = window.get_scroll_right() - fluent_scroll_bar;
        for (part, right) in [
            ("the content", window.get_content_right()),
            ("the period switch", window.get_period_switch_right()),
        ] {
            assert!(
                right <= bar_left,
                "{part} ends at {right} under the scroll bar from {bar_left} at width {width}"
            );
        }
        let strip_under_bar = (110..180).any(|y| {
            (bar_left.floor() as usize..width).any(|x| brightness(&buffer[y * width + x]) > 30)
        });
        assert!(
            !strip_under_bar,
            "the limits strip reaches under the scroll bar at width {width}"
        );
    }
}
