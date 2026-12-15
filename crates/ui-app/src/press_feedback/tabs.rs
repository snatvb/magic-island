use super::*;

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
