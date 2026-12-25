use super::*;

const TALL: u32 = 900;
const NARROW: u32 = 720;
const HOSTS: [&str; 9] = [
    "mac", "nas", "mini", "attic", "build", "lab", "den", "shed", "spare",
];

struct Page {
    desk: Desk,
    width: u32,
}

impl Page {
    fn of(machines: usize, width: u32) -> Page {
        let hosts = &HOSTS[..machines - 1];
        let desk = Desk::with_own(hosts.iter().map(|host| on(host)).collect());
        for (place, host) in hosts.iter().enumerate() {
            desk.answer(host, small_usage(90.0 - 10.0 * place as f64));
        }
        Page { desk, width }
    }

    fn draw(&self) -> Vec<slint::Rgb8Pixel> {
        magic_island_ui_kit::test_platform::render_last_window(self.width, TALL);
        advance_time(Duration::from_millis(400));
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(self.width, TALL)
    }

    fn totals_y(&self) -> f32 {
        self.draw();
        self.desk.window.get_totals_y()
    }

    fn link_centre(&self) -> Option<(f32, f32)> {
        let picture = self.draw();
        let width = self.width as usize;
        let below_the_chart =
            (self.desk.window.get_chart_y() + self.desk.window.get_chart_height()) as usize + 20;
        let to = self.desk.window.get_totals_y() as usize;
        let is_link = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.r < 80;
        let spots: Vec<(usize, usize)> = (below_the_chart..to)
            .flat_map(|y| (SIDEBAR + 20..width).map(move |x| (x, y)))
            .filter(|(x, y)| is_link(&picture[y * width + x]))
            .collect();
        let middle = |values: Vec<usize>| {
            let ends = values.iter().min().zip(values.iter().max());
            ends.map(|(from, to)| (from + to) as f32 / 2.0)
        };
        let x = middle(spots.iter().map(|spot| spot.0).collect())?;
        let y = middle(spots.iter().map(|spot| spot.1).collect())?;
        Some((x, y))
    }

    fn click_the_link(&self) {
        let (x, y) = self.link_centre().expect("a link under the chart");
        let position = slint::LogicalPosition::new(x, y);
        let button = slint::platform::PointerEventButton::Left;
        for event in [
            slint::platform::WindowEvent::PointerMoved { position },
            slint::platform::WindowEvent::PointerPressed { position, button },
            slint::platform::WindowEvent::PointerReleased { position, button },
            slint::platform::WindowEvent::PointerExited,
        ] {
            self.desk.window.window().dispatch_event(event);
        }
    }

    fn names(&self) -> Vec<String> {
        let rows = self.desk.machine_rows();
        rows.into_iter().map(|row| row.0).collect()
    }
}

#[test]
fn the_page_does_not_grow_with_the_number_of_machines() {
    for (width, counts, taller_by) in [
        (SCREEN_WIDTH, [2, 3, 4, 5, 10].as_slice(), 0.0),
        (NARROW, [2, 3].as_slice(), 0.0),
        (NARROW, [4, 5, 10].as_slice(), 42.0),
    ] {
        let two = Page::of(2, width).totals_y();
        for &count in counts {
            assert_eq!(
                Page::of(count, width).totals_y(),
                two + taller_by,
                "{count} machines, {width} px"
            );
        }
    }
}

#[test]
fn a_lone_machine_has_no_section_of_its_own() {
    let between_the_chart_and_totals = |machines: usize| {
        let page = Page::of(machines, SCREEN_WIDTH);
        page.totals_y() - page.desk.window.get_chart_y() - page.desk.window.get_chart_height()
    };
    let section = between_the_chart_and_totals(2) - between_the_chart_and_totals(1);
    assert!((85.0..=100.0).contains(&section), "{section}");
}

#[test]
fn a_click_shows_every_machine_and_another_one_folds_them_again() {
    let page = Page::of(7, SCREEN_WIDTH);
    let folded = page.totals_y();
    assert_eq!(page.names(), ["work-pc", "mac", "nas"]);
    page.click_the_link();
    assert_eq!(page.names().len(), 7);
    assert_eq!(page.totals_y(), folded + 42.0);
    page.click_the_link();
    assert_eq!(page.names().len(), 3);
    assert_eq!(page.totals_y(), folded);
}

#[test]
fn unfolded_machines_stay_so_when_an_answer_comes_and_after_another_period() {
    let page = Page::of(6, SCREEN_WIDTH);
    page.click_the_link();
    page.desk.answer("mac", small_usage(1.0));
    assert_eq!(page.names().last().unwrap(), "mac");
    assert_eq!(page.names().len(), 6);
    page.desk.state().invoke_period_chosen(1);
    deliver(&page.desk.handle, report());
    for host in &HOSTS[..5] {
        page.desk.answer(host, small_usage(1.0));
    }
    assert_eq!(page.names().len(), 6);
}

#[test]
fn there_is_no_link_while_every_machine_fits() {
    for count in [2, 4] {
        assert_eq!(Page::of(count, SCREEN_WIDTH).link_centre(), None, "{count}");
    }
}

#[test]
fn the_chart_ends_where_a_long_list_of_agents_does() {
    let height_with = |agents: usize| {
        let many = with_agents(agents, month_report());
        window_at(&many, SCREEN_WIDTH as usize, TALL as usize)
            .0
            .get_chart_height()
    };
    assert_eq!(height_with(1), CHART_HEIGHT);
    assert_eq!(height_with(2), CHART_HEIGHT);
    let one_more_agent = height_with(7) - height_with(6);
    assert!(height_with(6) > CHART_HEIGHT);
    assert!((36.0..=42.0).contains(&one_more_agent), "{one_more_agent}");
}

#[test]
fn four_cells_stand_two_by_two_in_a_narrow_window() {
    let page = Page::of(5, NARROW);
    let (x, _) = page.link_centre().unwrap();
    let content = page.desk.window.get_content_x()..page.desk.window.get_content_right();
    assert!(
        x > (content.start + content.end) / 2.0,
        "{x} in {content:?}"
    );
}
