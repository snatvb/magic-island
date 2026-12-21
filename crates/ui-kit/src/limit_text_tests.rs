use crate::limit_text::{format_reset, limit_label};
use chrono::TimeDelta;
use magic_island_domain::limits::LimitKind;

#[test]
fn a_reset_at_or_before_now_shows_now() {
    assert_eq!(format_reset(TimeDelta::seconds(-1)), "now");
    assert_eq!(format_reset(TimeDelta::zero()), "now");
}

#[test]
fn minutes_left_round_up_to_the_whole_minute() {
    assert_eq!(format_reset(TimeDelta::seconds(30)), "1m");
    assert_eq!(format_reset(TimeDelta::seconds(60)), "1m");
    assert_eq!(format_reset(TimeDelta::seconds(61)), "2m");
    let almost = TimeDelta::minutes(59) + TimeDelta::seconds(59);
    assert_eq!(format_reset(almost), "60m");
}

#[test]
fn under_a_second_left_is_still_one_started_minute() {
    assert_eq!(format_reset(TimeDelta::milliseconds(500)), "1m");
}

#[test]
fn hours_left_show_minutes_rounded_down() {
    assert_eq!(format_reset(TimeDelta::hours(1)), "1h 0m");
    let offset = TimeDelta::hours(2) + TimeDelta::minutes(45) + TimeDelta::seconds(30);
    assert_eq!(format_reset(offset), "2h 45m");
    let almost = TimeDelta::hours(23) + TimeDelta::minutes(59) + TimeDelta::seconds(59);
    assert_eq!(format_reset(almost), "23h 59m");
}

#[test]
fn a_day_or_more_shows_days_and_hours_rounded_down() {
    assert_eq!(format_reset(TimeDelta::hours(24)), "1d 0h");
    let long = TimeDelta::days(4) + TimeDelta::hours(18) + TimeDelta::minutes(59);
    assert_eq!(format_reset(long), "4d 18h");
}

#[test]
fn limit_labels_name_the_windows_short() {
    assert_eq!(limit_label(&LimitKind::FiveHour), "5h");
    assert_eq!(limit_label(&LimitKind::SevenDay), "7d");
    assert_eq!(
        limit_label(&LimitKind::SevenDayModel("fable".to_string())),
        "Fable 7d"
    );
    assert_eq!(
        limit_label(&LimitKind::FiveHourModel("fable".to_string())),
        "Fable 5h"
    );
}
