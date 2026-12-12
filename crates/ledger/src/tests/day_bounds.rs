use super::*;
use chrono::{LocalResult, TimeDelta};

#[derive(Clone, Copy)]
struct Seasonal {
    transition: NaiveDateTime,
    before: i32,
    after: i32,
}

impl Seasonal {
    fn new(transition: &str, before: i32, after: i32) -> Seasonal {
        Seasonal {
            transition: NaiveDateTime::parse_from_str(transition, "%Y-%m-%dT%H:%M:%S")
                .expect("valid transition"),
            before,
            after,
        }
    }

    fn offset_at_utc(&self, utc: &NaiveDateTime) -> FixedOffset {
        let hours = if *utc < self.transition {
            self.before
        } else {
            self.after
        };
        offset(hours)
    }
}

impl TimeZone for Seasonal {
    type Offset = FixedOffset;

    fn from_offset(_offset: &FixedOffset) -> Seasonal {
        panic!("the test timezone is never built from an offset")
    }

    fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<FixedOffset> {
        self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).expect("midnight exists"))
    }

    fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
        let mut valid: Vec<FixedOffset> = Vec::new();
        for hours in [self.before, self.after] {
            let candidate = *local - TimeDelta::hours(i64::from(hours));
            let wanted = offset(hours);
            if self.offset_at_utc(&candidate) == wanted && !valid.contains(&wanted) {
                valid.push(wanted);
            }
        }
        match valid.len() {
            0 => LocalResult::None,
            1 => LocalResult::Single(valid[0]),
            _ => LocalResult::Ambiguous(valid[0], valid[1]),
        }
    }

    fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
        self.offset_at_utc(&utc.and_hms_opt(0, 0, 0).expect("midnight exists"))
    }

    fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
        self.offset_at_utc(utc)
    }
}

#[test]
fn day_bounds_uses_the_local_midnights_of_the_day() {
    let (start, end) = day_bounds(naive(2026, 11, 30), &tz(3));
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
