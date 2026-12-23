use super::*;
#[test]
fn the_breakdown_shares_use_the_one_decimal_percent_format() {
    let window = shown(report());
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(opus.share.to_string(), "100.0 %");
    let qwen = state(&window)
        .get_breakdown()
        .row_data(1)
        .expect("the qwen row");
    assert_eq!(qwen.share.to_string(), "<0.1 %");
    state(&window).set_tab(1);
    render(&window, &report());
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(
        opus.share.to_string(),
        "100.0 %",
        "token shares must read like money shares"
    );
}

#[test]
fn the_breakdown_switches_between_models_and_days() {
    let window = shown(report());
    let labels: Vec<String> = (0..state(&window).get_breakdown().row_count())
        .map(|row| {
            state(&window)
                .get_breakdown()
                .row_data(row)
                .expect("a row")
                .leading
                .to_string()
        })
        .collect();
    assert_eq!(labels, ["opus", "qwen"].map(String::from));
    let first = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the first model");
    assert_eq!(first.amount.to_string(), "$5,610.20");
    assert_eq!(first.tokens.to_string(), "330M");
    state(&window).set_breakdown_choice(1);
    render(&window, &report());
    let days: Vec<String> = (0..state(&window).get_breakdown().row_count())
        .map(|row| {
            state(&window)
                .get_breakdown()
                .row_data(row)
                .expect("a row")
                .leading
                .to_string()
        })
        .collect();
    assert_eq!(days, ["Nov 29", "Nov 27"].map(String::from));
    assert_eq!(
        state(&window)
            .get_breakdown()
            .row_data(0)
            .expect("the newest day")
            .amount
            .to_string(),
        "$5,200.31"
    );
}

#[test]
fn model_dots_take_shades_of_their_agent_and_keep_them_under_a_search() {
    let mut report = report();
    let mut haiku = report.models[0].clone();
    haiku.label = "haiku".to_string();
    report.models.push(haiku);
    let window = shown(report.clone());
    let dots = || -> Vec<(String, slint::Color)> {
        state(&window)
            .get_breakdown()
            .iter()
            .map(|row| (row.leading.to_string(), row.colour))
            .collect()
    };
    let light_claude = slint::Color::from_rgb_u8(0xfe, 0xab, 0x8a);
    assert_eq!(
        dots(),
        [
            (
                "opus".to_string(),
                slint::Color::from_rgb_u8(0xe0, 0x7a, 0x4f)
            ),
            (
                "qwen".to_string(),
                slint::Color::from_rgb_u8(0x0a, 0x84, 0xff)
            ),
            ("haiku".to_string(), light_claude),
        ]
    );
    state(&window).set_breakdown_search("haiku".into());
    render(&window, &report);
    assert_eq!(dots(), [("haiku".to_string(), light_claude)]);
}

#[test]
fn number_columns_of_the_breakdown_share_one_right_edge() {
    let mut report = report();
    report.breakdown = vec![
        TimeShare {
            start: utc("2026-11-29T00:00:00Z"),
            start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
            usd: 123.45,
            processed_tokens: 100_000,
            split: TypeSplit::default(),
        },
        TimeShare {
            start: utc("2026-11-27T00:00:00Z"),
            start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
            usd: 1.0,
            processed_tokens: 999,
            split: TypeSplit::default(),
        },
    ];
    let window = fresh_window();
    state(&window).set_breakdown_choice(1);
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        (712 + SIDEBAR) as u32,
        820,
    );
    let width = 712usize + SIDEBAR;
    let height = 820usize;
    let lit = |x: usize, y: usize| {
        let pixel = &buffer[y * width + x];
        pixel.r.max(pixel.g).max(pixel.b) > 60
    };
    let rows: Vec<usize> = (0..height)
        .filter(|&y| (SIDEBAR..width).any(|x| lit(x, y)))
        .collect();
    let mut bands: Vec<(usize, usize)> = Vec::new();
    for row in rows {
        match bands.last_mut() {
            Some(band) if row <= band.1 + 1 => band.1 = row,
            _ => bands.push((row, row)),
        }
    }
    assert!(bands.len() >= 3, "the window renders no text rows");
    let second_last = bands[bands.len() - 2];
    let last = bands[bands.len() - 1];
    let right_edge = |band: (usize, usize)| -> usize {
        (SIDEBAR..SIDEBAR + 676)
            .rev()
            .find(|&x| (band.0..=band.1).any(|y| lit(x, y)))
            .unwrap_or(0)
    };
    let first = right_edge(second_last);
    let second = right_edge(last);
    assert!(
        (first as i64 - second as i64).abs() <= 2,
        "the number columns of the two rows end at x={first} and x={second}"
    );
}

#[test]
fn the_breakdown_headers_follow_the_tab() {
    let window = shown(report());
    assert_eq!(state(&window).get_amount_header(), "Cost");
    assert_eq!(state(&window).get_last_header(), "Tokens");
    state(&window).set_tab(1);
    render(&window, &report());
    assert_eq!(state(&window).get_amount_header(), "Tokens");
    assert_eq!(state(&window).get_last_header(), "Cost");
    let opus = state(&window)
        .get_breakdown()
        .row_data(0)
        .expect("the opus row");
    assert_eq!(
        opus.amount, "330M",
        "the column under 'Tokens' holds tokens"
    );
    assert_eq!(
        opus.tokens, "$5,610.20",
        "the column under 'Cost' holds money"
    );
}

#[test]
fn the_agent_reported_type_appears_only_when_it_is_not_zero() {
    let window = shown(report());
    let labels: Vec<String> = (0..state(&window).get_types().row_count())
        .map(|row| {
            state(&window)
                .get_types()
                .row_data(row)
                .expect("a type")
                .label
                .to_string()
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Input",
            "Cache read",
            "Cache write",
            "Output",
            "Priced by agent"
        ]
        .map(String::from)
    );
    let mut complete = report();
    complete.cost_by_type.agent_reported = 0.0;
    render(&window, &complete);
    assert_eq!(state(&window).get_types().row_count(), 4);
}
