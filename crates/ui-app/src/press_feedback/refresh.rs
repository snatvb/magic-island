use super::*;

const REFRESH_SIZE: Size = (872, 620);

#[test]
fn the_round_refresh_button_walks_fill_separator_pressed_and_back() {
    let window = app_window();
    window.set_page(AppPage::Usage);
    let usage = window.global::<crate::UsageState>();
    usage.set_loading(false);
    painted(REFRESH_SIZE);
    let at = (
        window.get_refresh_x() as u32 + 24,
        window.get_refresh_y() as u32 + 24,
    );
    let held = (at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, FILL);

    move_to(window.window(), held);
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, SEPARATOR);

    press_at(window.window(), held);
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, PRESSED);

    release_at(window.window(), (700.0, 600.0));
    assert_pixel(&painted(REFRESH_SIZE), REFRESH_SIZE, at, FILL);
}
