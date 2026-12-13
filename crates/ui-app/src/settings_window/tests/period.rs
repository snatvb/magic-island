use super::*;
use crate::app_window::Page;
use magic_island_domain::period::Period;

#[test]
fn the_period_control_starts_at_the_saved_choice() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("period-saved");
    let path = scratch.file("period = \"7d\"\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    assert_eq!(
        choice_selected(&window, "period"),
        Period::Days7.index() as i32,
        "the file says 7 days and the period control starts elsewhere"
    );
}

#[test]
fn choosing_a_period_saves_it_and_wakes_the_data_thread() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("period-choose");
    let path = scratch.file("period = \"today\"\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &[]);
    let window = AppWindow::new().expect("settings window on the software platform");
    window.set_page(Page::Settings);
    panel.attach(&window);
    state(&window).invoke_choice_changed("period".into(), Period::Days30.index() as i32);
    assert_eq!(panel.settings.borrow().period, Period::Days30);
    assert_eq!(
        panel.speed.choices().get(&PERIOD),
        Period::Days30,
        "the data thread's switch did not take the chosen period"
    );
    assert_eq!(
        events.try_recv(),
        Ok(DataEvent::ViewChanged),
        "the data thread was not woken to rebuild the snapshot"
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("period = \"30d\""), "{text}");
    assert_eq!(
        choice_selected(&window, "period"),
        Period::Days30.index() as i32,
        "the period control did not move the highlight"
    );
}
