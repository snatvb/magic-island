use super::*;
use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};

#[test]
fn the_two_share_pairs_split_the_panel_width_evenly() {
    let island = shares_window(
        &[
            ("opus", 1014.4),
            ("qwen3.8-flash-next", 9.51),
            ("sonnet", 3.96),
            ("haiku", 3.0),
        ],
        &[("Claude", 1021.0), ("OpenCode", 9.51)],
    );
    let models = island.get_model_pair_width();
    let agents = island.get_agent_pair_width();
    assert!(models > 0.0, "the model pair was given no width");
    assert!(agents > 0.0, "the agent pair was given no width");
    assert!(
        (models - agents).abs() < 0.01,
        "the model pair took {models}px and the agent pair {agents}px: the halves must be equal"
    );
}

#[test]
fn the_real_share_row_splits_the_panel_the_way_the_probe_measures_it() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let footer_rows_height = 16.0;
    let above_footer =
        (island.get_island_y() + island.get_expanded_height() - 4.0 * footer_rows_height) as usize;
    let mut xs: Vec<usize> = Vec::new();
    for (index, pixel) in buffer.iter().enumerate() {
        if index / 640 >= above_footer {
            continue;
        }
        let brightest = pixel
            .r
            .max(pixel.g)
            .max(pixel.b)
            .saturating_sub(pixel.r.min(pixel.g).min(pixel.b));
        if brightest > 40 {
            xs.push(index % 640);
        }
    }
    xs.sort_unstable();
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    for x in xs {
        match clusters.last_mut() {
            Some(last) if x - *last.last().unwrap() <= 40 => last.push(x),
            _ => clusters.push(vec![x]),
        }
    }
    let means: Vec<f64> = clusters
        .iter()
        .map(|cluster| cluster.iter().sum::<usize>() as f64 / cluster.len() as f64)
        .collect();
    assert_eq!(
        clusters.len(),
        2,
        "the two coloured share rings did not form two clusters: {means:?} from {clusters:?}",
    );
    let expected_half = (420.0 - 2.0 * 14.0 - 12.0) / 2.0;
    let expected_distance = expected_half + 12.0;
    let distance = means[1] - means[0];
    assert!(
        (distance - expected_distance).abs() < 3.0,
        "the rings the user sees are {distance}px apart, half the panel content plus \
         the spacing is {expected_distance}px: the row in the panel and the measured \
         probe row are not the same row"
    );
}

#[test]
fn the_details_link_sits_above_the_footer_numbers() {
    let _island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let rows_where = |test: &dyn Fn(&slint::Rgb8Pixel) -> bool| -> Vec<usize> {
        (0..200)
            .filter(|y| (0..640).any(|x| test(&buffer[y * 640 + x])))
            .collect()
    };
    let blue = rows_where(&|pixel| {
        pixel.b > 150
            && pixel.b.saturating_sub(pixel.r) > 90
            && pixel.b.saturating_sub(pixel.g) > 50
    });
    let white = rows_where(&|pixel| pixel.r > 220 && pixel.g > 220 && pixel.b > 220);
    let details_bottom = *blue.last().expect("the Details link is drawn");
    let lowest_text = *white.last().expect("the footer numbers are drawn");
    assert!(
        lowest_text > details_bottom,
        "the footer numbers (lowest white row {lowest_text}) must be below 'Details ›' (down to row {details_bottom})"
    );
}

#[test]
fn a_pointer_click_on_the_details_link_opens_details() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let blue: Vec<(usize, usize)> = buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            (300..520).contains(&(index % 640))
                && pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        })
        .map(|(index, _)| (index % 640, index / 640))
        .collect();
    assert!(blue.len() >= 40, "no blue 'Details ›' link is drawn");
    let centre_x = blue.iter().map(|(x, _)| *x).sum::<usize>() as f32 / blue.len() as f32;
    let centre_y = blue.iter().map(|(_, y)| *y).sum::<usize>() as f32 / blue.len() as f32;
    let opened = Rc::new(Cell::new(0));
    let counter = Rc::clone(&opened);
    island.on_open_details(move || {
        counter.set(counter.get() + 1);
    });
    let position = slint::LogicalPosition::new(centre_x, centre_y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(
        opened.get(),
        1,
        "a click on the 'Details ›' link at ({centre_x}, {centre_y}) did not reach it"
    );
}

#[test]
fn the_refresh_link_is_drawn_left_of_the_details_link() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let blue = |x: usize, y: usize| {
        let pixel = &buffer[y * 640 + x];
        pixel.b > 150
            && pixel.b.saturating_sub(pixel.r) > 90
            && pixel.b.saturating_sub(pixel.g) > 50
    };
    let count = (40..200)
        .flat_map(|y| (100..300).map(move |x| (x, y)))
        .filter(|(x, y)| blue(*x, *y))
        .count();
    assert!(
        count >= 40,
        "the row shows no blue '↻ Refresh' link on the left ({count} blue pixels)"
    );
    assert!(
        island.get_refresh_link_x() < island.get_island_x() + 190.0,
        "the Refresh link sits in the right half at {}",
        island.get_refresh_link_x()
    );
    assert_eq!(
        island.get_refresh_cursor(),
        MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
    );
}

#[test]
fn a_pointer_click_on_the_refresh_link_refreshes() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let blue: Vec<(usize, usize)> = buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            (100..300).contains(&(index % 640))
                && pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        })
        .map(|(index, _)| (index % 640, index / 640))
        .collect();
    assert!(blue.len() >= 40, "no blue '↻ Refresh' link is drawn");
    let centre_x = blue.iter().map(|(x, _)| *x).sum::<usize>() as f32 / blue.len() as f32;
    let centre_y = blue.iter().map(|(_, y)| *y).sum::<usize>() as f32 / blue.len() as f32;
    let refreshed = Rc::new(Cell::new(0));
    let counter = Rc::clone(&refreshed);
    island.on_refresh(move || {
        counter.set(counter.get() + 1);
    });
    let position = slint::LogicalPosition::new(centre_x, centre_y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    window.dispatch_event(WindowEvent::PointerExited);
    assert_eq!(
        refreshed.get(),
        1,
        "a click on the '↻ Refresh' link at ({centre_x}, {centre_y}) did not reach it"
    );
}

#[test]
fn the_refresh_link_fades_on_hover_and_press() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let x = island.get_refresh_link_x();
    let y = island.get_refresh_link_y();
    let width = island.get_refresh_link_width();
    let height = island.get_refresh_link_height();
    let max_blue = || -> u8 {
        let buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let x0 = x.max(0.0) as usize;
        let y0 = y.max(0.0) as usize;
        let x1 = ((x + width).min(ISLAND_W as f32 - 1.0)) as usize;
        let y1 = ((y + height).min(ISLAND_H as f32 - 1.0)) as usize;
        (y0..=y1)
            .flat_map(|row| (x0..=x1).map(move |column| (column, row)))
            .map(|(column, row)| buffer[row * ISLAND_W as usize + column].b)
            .max()
            .expect("the refresh link box holds pixels")
    };
    let centre = slint::LogicalPosition::new(x + width / 2.0, y + height / 2.0);
    let window = island.window();
    let rest = max_blue();
    assert!(
        rest > 250,
        "the refresh link does not draw full blue at rest"
    );

    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    magic_island_ui_kit::test_platform::finish_animations();
    let hovered = max_blue();
    let hover_expected = (rest as f32 * 0.8).round() as u8;
    assert!(
        hovered.abs_diff(hover_expected) <= 3,
        "hovering the refresh link left the blue channel at {hovered}, expected {hover_expected}"
    );

    window.dispatch_event(WindowEvent::PointerPressed {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    magic_island_ui_kit::test_platform::finish_animations();
    let pressed = max_blue();
    let press_expected = (rest as f32 * 0.6).round() as u8;
    assert!(
        pressed.abs_diff(press_expected) <= 3,
        "pressing the refresh link left the blue channel at {pressed}, expected {press_expected}"
    );

    window.dispatch_event(WindowEvent::PointerReleased {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_eq!(max_blue(), rest);
}

#[test]
fn the_details_link_fades_on_hover_and_press() {
    let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
    let x = island.get_details_link_x();
    let y = island.get_details_link_y();
    let width = island.get_details_link_width();
    let height = island.get_details_link_height();
    let max_blue = || -> u8 {
        let buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let x0 = x.max(0.0) as usize;
        let y0 = y.max(0.0) as usize;
        let x1 = ((x + width).min(ISLAND_W as f32 - 1.0)) as usize;
        let y1 = ((y + height).min(ISLAND_H as f32 - 1.0)) as usize;
        (y0..=y1)
            .flat_map(|row| (x0..=x1).map(move |column| (column, row)))
            .map(|(column, row)| buffer[row * ISLAND_W as usize + column].b)
            .max()
            .expect("the details link box holds pixels")
    };
    let centre = slint::LogicalPosition::new(x + width / 2.0, y + height / 2.0);
    let window = island.window();
    let rest = max_blue();
    assert!(
        rest >= 240,
        "the details link does not draw its full blue at rest: {rest} at box ({x},{y},{width},{height})"
    );

    window.dispatch_event(WindowEvent::PointerMoved { position: centre });
    magic_island_ui_kit::test_platform::finish_animations();
    let hovered = max_blue();
    let hover_expected = (rest as f32 * 0.8).round() as u8;
    assert!(
        hovered.abs_diff(hover_expected) <= 3,
        "hovering the details link left the blue channel at {hovered}, expected {hover_expected}"
    );

    window.dispatch_event(WindowEvent::PointerPressed {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    magic_island_ui_kit::test_platform::finish_animations();
    let pressed = max_blue();
    let press_expected = (rest as f32 * 0.6).round() as u8;
    assert!(
        pressed.abs_diff(press_expected) <= 3,
        "pressing the details link left the blue channel at {pressed}, expected {press_expected}"
    );

    window.dispatch_event(WindowEvent::PointerReleased {
        position: centre,
        button: slint::platform::PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerExited);
    magic_island_ui_kit::test_platform::finish_animations();
    assert_eq!(max_blue(), rest);
}

#[test]
fn both_legends_show_every_name_in_full_at_the_real_panel_width() {
    let island = shares_window(
        &[("opus", 1014.4), ("sonnet", 3.96), ("haiku", 3.0)],
        &[("Claude", 1021.0), ("OpenCode", 9.51)],
    );
    assert!(
        island.get_model_names_width() >= island.get_model_names_preferred() - 0.01,
        "a model name is elided: the column is {}px, the widest name needs {}px",
        island.get_model_names_width(),
        island.get_model_names_preferred(),
    );
    assert!(
        island.get_agent_names_width() >= island.get_agent_names_preferred() - 0.01,
        "an agent name is elided: the column is {}px, the widest name needs {}px",
        island.get_agent_names_width(),
        island.get_agent_names_preferred(),
    );
}

#[test]
fn a_name_too_long_for_its_pair_is_elided_and_the_pair_keeps_its_half() {
    let island = shares_window(
        &[("a-model-with-a-very-long-name", 99_400.0), ("haiku", 0.04)],
        &[("Claude", 99_400.0)],
    );
    assert!(
        island.get_model_names_width() < island.get_model_names_preferred(),
        "the name column was given its full {}px",
        island.get_model_names_preferred(),
    );
    assert_eq!(island.get_model_pair_width(), island.get_agent_pair_width());
}

#[test]
fn the_amount_columns_take_no_more_room_than_their_widest_amount() {
    let island = shares_window(
        &[("opus", 1014.4), ("sonnet", 3.96), ("haiku", 3.0)],
        &[("Claude", 1021.0), ("OpenCode", 9.51)],
    );
    assert!(
        island.get_model_amounts_width() > 0.0,
        "the model amount column was given no width"
    );
    assert!(
        island.get_model_amounts_width() <= island.get_model_amounts_preferred() + 0.01,
        "the model amount column took {}px, its widest amount needs only {}px",
        island.get_model_amounts_width(),
        island.get_model_amounts_preferred(),
    );
    assert!(
        island.get_agent_amounts_width() <= island.get_agent_amounts_preferred() + 0.01,
        "the agent amount column took {}px, its widest amount needs only {}px",
        island.get_agent_amounts_width(),
        island.get_agent_amounts_preferred(),
    );
}

#[test]
fn equal_legend_rows_keep_the_panel_the_same_height_whatever_shows() {
    let wide = shares_window(
        &[
            ("opus", 9.0),
            ("sonnet", 8.0),
            ("haiku", 7.0),
            ("qwen", 6.0),
        ],
        &[("Claude", 30.0)],
    );
    assert_eq!(
        wide.get_share_legend_rows(),
        4,
        "show_expanded must push the largest legend length into the window"
    );
    let narrow = shares_window(&[("opus", 9.0), ("sonnet", 8.0)], &[("Claude", 30.0)]);
    assert_eq!(narrow.get_share_legend_rows(), 2);
    narrow.set_share_legend_rows(4);
    wide.set_share_legend_rows(4);
    assert_eq!(
        wide.get_expanded_height(),
        narrow.get_expanded_height(),
        "a two-name legend must reserve the same height as a four-name one"
    );
}
