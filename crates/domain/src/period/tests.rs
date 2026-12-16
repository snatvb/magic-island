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
        (
            Period::Today,
            0,
            "2026-12-02T12:00:00Z",
            "2026-12-02T00:00:00Z",
            "2026-12-03T00:00:00Z",
        ),
        (
            Period::Today,
            3,
            "2026-12-01T08:00:00Z",
            "2026-11-30T21:00:00Z",
            "2026-12-01T21:00:00Z",
        ),
        (
            Period::Days7,
            0,
            "2026-12-02T12:00:00Z",
            "2026-11-26T00:00:00Z",
            "2026-12-03T00:00:00Z",
        ),
        (
            Period::Days7,
            0,
            "2026-12-06T12:00:00Z",
            "2026-11-30T00:00:00Z",
            "2026-12-07T00:00:00Z",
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
fn memory_floor_is_local_midnight_six_days_back() {
    let cases = [
        ("2026-12-04T10:30:00Z", 0, "2026-11-28T00:00:00Z"),
        ("2026-12-04T10:30:00Z", 3, "2026-11-27T21:00:00Z"),
        ("2026-11-25T06:20:00Z", 0, "2026-11-19T00:00:00Z"),
        ("2026-11-23T00:00:00Z", 0, "2026-11-17T00:00:00Z"),
        ("2026-11-29T23:59:59Z", 0, "2026-11-23T00:00:00Z"),
        ("2026-11-22T22:00:00Z", 3, "2026-11-16T21:00:00Z"),
        ("2026-11-23T03:00:00Z", -5, "2026-11-16T05:00:00Z"),
    ];
    for (now, hours, floor) in cases {
        assert_eq!(
            memory_floor(utc(now), &offset(hours)),
            utc(floor),
            "{now} in UTC{hours:+}"
        );
    }
}

fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
}

#[test]
fn day_bounds_uses_the_local_midnights_of_the_day() {
    let (start, end) = day_bounds(naive(2026, 11, 30), &offset(3));
    assert_eq!(start, utc("2026-11-29T21:00:00Z"));
    assert_eq!(end, utc("2026-11-30T21:00:00Z"));
}

#[test]
fn day_bounds_shortens_the_spring_forward_day() {
    let seasonal = Seasonal::new("2026-03-28T22:00:00", 2, 3);
    let (start, end) = day_bounds(naive(2026, 3, 29), &seasonal);
    assert_eq!(start, utc("2026-03-28T22:00:00Z"));
    assert_eq!(end, utc("2026-03-29T21:00:00Z"));
    assert_eq!(
        (end - start).num_hours(),
        23,
        "the spring-forward day is 23 hours"
    );
}

#[test]
fn day_bounds_lengthens_the_autumn_back_day() {
    let seasonal = Seasonal::new("2026-10-24T22:00:00", 3, 2);
    let (start, end) = day_bounds(naive(2026, 10, 25), &seasonal);
    assert_eq!(start, utc("2026-10-24T21:00:00Z"));
    assert_eq!(end, utc("2026-10-25T22:00:00Z"));
    assert_eq!(
        (end - start).num_hours(),
        25,
        "the autumn back day is 25 hours"
    );
}
