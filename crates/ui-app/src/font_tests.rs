use slint::ComponentHandle;

use crate::{AppFont, AppWindow};

#[test]
fn an_empty_family_draws_text_in_the_slint_default_font() {
    magic_island_ui_kit::test_platform::install();
    let window = AppWindow::new().expect("app window on the software platform");
    window.set_page(crate::app_window::Page::Appearance);
    let draw = |family: &str| {
        window.global::<AppFont>().set_family(family.into());
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(880, 660)
    };
    let empty = draw("");
    let unknown = draw("No Such Family Anywhere");
    let first = empty[0];
    assert!(
        empty.iter().any(|pixel| *pixel != first),
        "no text was drawn"
    );
    assert!(empty == unknown, "an empty family is not the default font");
}
