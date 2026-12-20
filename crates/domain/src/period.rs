use chrono::{DateTime, LocalResult, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Timelike, Utc};

const WINDOW_HOURS: i64 = 24;

pub const LEDGER_MONTH_DAYS: i64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Period {
    #[default]
    Today,
    Hours24,
    Days7,
    Days30,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodWindow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl PeriodWindow {
    pub fn contains_timestamp(self, at: i64) -> bool {
        at >= self.start.timestamp() && at < self.end.timestamp()
    }
}

impl Period {
    pub fn window<Tz: TimeZone>(self, now: DateTime<Utc>, tz: &Tz) -> PeriodWindow {
        match self {
            Period::Hours24 => PeriodWindow {
                start: hour_start(
                    tz,
                    local_hour_floor(now, tz) - TimeDelta::hours(WINDOW_HOURS - 1),
                ),
                end: now,
            },
            Period::Today => calendar_window(now, tz, 0),
            Period::Days7 => calendar_window(now, tz, 6),
            Period::Days30 => calendar_window(now, tz, LEDGER_MONTH_DAYS - 1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsagePeriod {
    Hours24,
    Days7,
    Days30,
}

impl UsagePeriod {
    pub fn window<Tz: TimeZone>(self, now: DateTime<Utc>, tz: &Tz) -> PeriodWindow {
        let period = match self {
            UsagePeriod::Hours24 => Period::Hours24,
            UsagePeriod::Days7 => Period::Days7,
            UsagePeriod::Days30 => Period::Days30,
        };
        period.window(now, tz)
    }
}

pub fn memory_floor<Tz: TimeZone>(now: DateTime<Utc>, tz: &Tz) -> DateTime<Utc> {
    Period::Days7.window(now, tz).start
}

fn calendar_window<Tz: TimeZone>(now: DateTime<Utc>, tz: &Tz, days_back: i64) -> PeriodWindow {
    let today = now.with_timezone(tz).date_naive();
    PeriodWindow {
        start: day_bounds(today - TimeDelta::days(days_back), tz).0,
        end: day_bounds(today, tz).1,
    }
}

pub fn local_hour_floor<Tz: TimeZone>(now: DateTime<Utc>, tz: &Tz) -> NaiveDateTime {
    let local = now.with_timezone(tz);
    local
        .date_naive()
        .and_hms_opt(local.hour(), 0, 0)
        .expect("an hour of the local clock always exists as a naive time")
}

pub fn hour_start<Tz: TimeZone>(tz: &Tz, local_hour: NaiveDateTime) -> DateTime<Utc> {
    let mut shift = TimeDelta::zero();
    loop {
        match tz.from_local_datetime(&(local_hour + shift)) {
            LocalResult::Single(at) | LocalResult::Ambiguous(at, _) => {
                return at.with_timezone(&Utc);
            }
            LocalResult::None => shift += TimeDelta::hours(1),
        }
    }
}

pub fn day_bounds<Tz: TimeZone>(date: NaiveDate, tz: &Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    (local_midnight(tz, date), local_midnight(tz, next_day(date)))
}

pub fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(TimeDelta::days(days))
        .expect("date stays inside the chrono range")
}

pub fn next_day(date: NaiveDate) -> NaiveDate {
    add_days(date, 1)
}

fn local_midnight<Tz: TimeZone>(tz: &Tz, date: NaiveDate) -> DateTime<Utc> {
    let midnight = date
        .and_hms_opt(0, 0, 0)
        .expect("midnight always exists as a naive time");
    let mut shift = TimeDelta::zero();
    loop {
        match tz.from_local_datetime(&(midnight + shift)) {
            LocalResult::Single(local) | LocalResult::Ambiguous(local, _) => {
                return local.with_timezone(&Utc);
            }
            LocalResult::None => shift += TimeDelta::hours(1),
        }
    }
}

#[cfg(test)]
mod tests;
