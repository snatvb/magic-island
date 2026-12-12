use chrono::{FixedOffset, LocalResult, NaiveDate, NaiveDateTime, TimeDelta, TimeZone};

fn offset(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

#[derive(Clone, Copy)]
pub struct Seasonal {
    transition: NaiveDateTime,
    before: i32,
    after: i32,
}

impl Seasonal {
    pub fn new(transition: &str, before: i32, after: i32) -> Seasonal {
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
        panic!("the test timezone is never built from an offset");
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
