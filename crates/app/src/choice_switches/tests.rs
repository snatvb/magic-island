use magic_island_core::settings::{
    ISLAND_SPEED_WINDOW, ROW_SPEED_WINDOW, SHARE_WINDOW, ShareWindow, SpeedWindow, TIME_MARK,
    TimeMark,
};

use super::*;

#[test]
fn switches_start_from_the_saved_settings() {
    let settings = Settings {
        share_window: ShareWindow::Week,
        time_mark: TimeMark::Off,
        ..Settings::default()
    };
    let switches = ChoiceSwitches::from_settings(&settings);
    assert_eq!(switches.get(&SHARE_WINDOW), ShareWindow::Week);
    assert_eq!(switches.get(&TIME_MARK), TimeMark::Off);
}

#[test]
fn two_choices_of_one_type_keep_their_own_values() {
    let switches = ChoiceSwitches::default();
    switches.set(&ISLAND_SPEED_WINDOW, SpeedWindow::ALL[0]);
    switches.set(&ROW_SPEED_WINDOW, SpeedWindow::ALL[1]);
    assert_eq!(switches.get(&ISLAND_SPEED_WINDOW), SpeedWindow::ALL[0]);
    assert_eq!(switches.get(&ROW_SPEED_WINDOW), SpeedWindow::ALL[1]);
}
