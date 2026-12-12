use super::*;
use chrono::FixedOffset;
use magic_island_testkit::Seasonal;

fn utc(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .expect("valid instant")
        .with_timezone(&Utc)
}

fn offset(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

#[test]
fn the_windows_follow_local_midnights_and_the_local_hour_floor() {
    let cases = [
        (
            Period::Today,
            0,
            "2026-12-04T10:30:00Z",
            "2026-12-04T00:00:00Z",
            "2026-12-05T00:00:00Z",
        ),
        (
            Period::Today,
            3,
            "2026-12-03T21:00:00Z",
            "2026-12-03T21:00:00Z",
            "2026-12-04T21:00:00Z",
        ),
        (
            Period::Today,
            3,
            "2026-12-04T20:59:59Z",
            "2026-12-03T21:00:00Z",
            "2026-12-04T21:00:00Z",
        ),
        (
            Period::Hours24,
            0,
            "2026-12-04T10:00:00Z",
            "2026-12-03T11:00:00Z",
            "2026-12-04T10:00:00Z",
        ),
        (
            Period::Hours24,
            0,
            "2026-12-04T10:59:59Z",
            "2026-12-03T11:00:00Z",
            "2026-12-04T10:59:59Z",
        ),
        (
            Period::Hours24,
            3,
            "2026-12-04T10:30:00Z",
            "2026-12-03T11:00:00Z",
            "2026-12-04T10:30:00Z",
        ),
        (
            Period::Days7,
            0,
            "2026-12-04T10:30:00Z",
            "2026-11-28T00:00:00Z",
            "2026-12-05T00:00:00Z",
        ),
        (
            Period::Days7,
            0,
            "2026-11-30T00:00:00Z",
            "2026-11-24T00:00:00Z",
            "2026-12-01T00:00:00Z",
        ),
        (
            Period::Days30,
            0,
            "2026-12-04T10:30:00Z",
            "2026-11-05T00:00:00Z",
            "2026-12-05T00:00:00Z",
        ),
        (
            Period::Days30,
            3,
            "2026-12-03T21:00:00Z",
            "2026-11-04T21:00:00Z",
            "2026-12-04T21:00:00Z",
        ),
    ];
    for (period, hours, now, start, end) in cases {
        let window = period.window(utc(now), &offset(hours));
        assert_eq!(
            window,
            PeriodWindow {
                start: utc(start),
                end: utc(end),
            },
            "{period:?} at {now} in UTC{hours:+}"
        );
    }
}

#[test]
fn a_dst_change_keeps_the_day_windows_on_whole_local_days() {
    let zone = Seasonal::new("2026-03-29T01:00:00", 2, 3);
    let now = utc("2026-03-29T12:00:00Z");
    let today = Period::Today.window(now, &zone);
    assert_eq!(today.start, utc("2026-03-28T22:00:00Z"));
    assert_eq!(today.end, utc("2026-03-29T21:00:00Z"));
    let week = Period::Days7.window(now, &zone);
    assert_eq!(week.start, utc("2026-03-22T22:00:00Z"));
    assert_eq!(week.end, utc("2026-03-29T21:00:00Z"));
    assert_eq!((week.end - week.start).num_hours(), 167);
    let month = Period::Days30.window(now, &zone);
    assert_eq!(month.start, utc("2026-02-27T22:00:00Z"));
    assert_eq!(month.end, utc("2026-03-29T21:00:00Z"));
    assert_eq!((month.end - month.start).num_hours(), 719);
}

#[test]
fn a_dst_change_keeps_the_24_hour_window_on_the_local_hour_grid() {
    let zone = Seasonal::new("2026-03-29T01:00:00", 2, 3);
    let window = Period::Hours24.window(utc("2026-03-29T01:30:00Z"), &zone);
    assert_eq!(window.start, utc("2026-03-28T03:00:00Z"));
    assert_eq!(window.end, utc("2026-03-29T01:30:00Z"));
}

#[test]
fn memory_floor_is_the_start_of_the_seven_day_window() {
    let now = utc("2026-12-04T10:30:00Z");
    assert_eq!(memory_floor(now, &offset(0)), utc("2026-11-28T00:00:00Z"));
    assert_eq!(
        memory_floor(now, &offset(3)),
        Period::Days7.window(now, &offset(3)).start
    );
}
