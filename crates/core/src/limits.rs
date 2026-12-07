use chrono::{DateTime, TimeDelta, Utc};
use std::cmp::Ordering;

pub const KEEP_LAST_GOOD: TimeDelta = TimeDelta::minutes(30);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LimitKind {
    FiveHour,
    SevenDay,
    SevenDayModel(String),
    Month,
}

const PLAN_WINDOWS: [LimitKind; 3] = [LimitKind::FiveHour, LimitKind::SevenDay, LimitKind::Month];

impl LimitKind {
    pub fn per_model(&self) -> bool {
        matches!(self, LimitKind::SevenDayModel(_))
    }

    pub fn minutes(&self) -> u32 {
        match self {
            LimitKind::FiveHour => 5 * 60,
            LimitKind::SevenDay | LimitKind::SevenDayModel(_) => 7 * 24 * 60,
            LimitKind::Month => 30 * 24 * 60,
        }
    }

    pub fn of_plan_window(minutes: u32) -> Option<LimitKind> {
        PLAN_WINDOWS
            .into_iter()
            .find(|kind| kind.minutes() == minutes)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitWindow {
    pub kind: LimitKind,
    pub used_percent: f64,
    pub window_minutes: u32,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Debug)]
pub struct LimitsError(String);

impl LimitsError {
    pub fn new(message: impl Into<String>) -> LimitsError {
        LimitsError(message.into())
    }
}

impl std::fmt::Display for LimitsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid usage response: {}", self.0)
    }
}

impl std::error::Error for LimitsError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaceVerdict {
    Ahead,
    OnTrack,
    Under,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub remaining_percent: f64,
    pub time_left_percent: f64,
    pub verdict: PaceVerdict,
}

pub fn pace(window: &LimitWindow, now: DateTime<Utc>) -> Pace {
    let elapsed = elapsed_share(window, now);
    let gap = window.used_percent - elapsed * 100.0;
    Pace {
        remaining_percent: 100.0 - window.used_percent,
        time_left_percent: (1.0 - elapsed) * 100.0,
        verdict: if gap > 5.0 {
            PaceVerdict::Ahead
        } else if gap < -5.0 {
            PaceVerdict::Under
        } else {
            PaceVerdict::OnTrack
        },
    }
}

fn elapsed_share(window: &LimitWindow, now: DateTime<Utc>) -> f64 {
    let Some(resets_at) = window.resets_at else {
        return 0.0;
    };
    let window_ms = i64::from(window.window_minutes) * 60_000;
    let remaining_ms = resets_at.signed_duration_since(now).num_milliseconds();
    ((window_ms - remaining_ms) as f64 / window_ms as f64).clamp(0.0, 1.0)
}

pub fn most_spent(windows: &[LimitWindow]) -> Option<&LimitWindow> {
    windows.iter().max_by(|a, b| {
        a.used_percent
            .partial_cmp(&b.used_percent)
            .unwrap_or(Ordering::Equal)
            .then_with(|| b.kind.cmp(&a.kind))
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitsCache {
    last_good: Option<(DateTime<Utc>, Vec<LimitWindow>)>,
}

impl LimitsCache {
    pub fn record_success(&mut self, at: DateTime<Utc>, windows: Vec<LimitWindow>) {
        self.last_good = Some((at, windows));
    }

    pub fn current(&self, now: DateTime<Utc>) -> Vec<LimitWindow> {
        match &self.last_good {
            Some((at, windows)) if now - *at < KEEP_LAST_GOOD => windows.clone(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-11-30T12:00:00+00:00";
    const RESETS_OK: &str = "2026-12-01T12:00:00+00:00";

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .unwrap()
            .with_timezone(&Utc)
    }

    fn now() -> DateTime<Utc> {
        utc(NOW)
    }

    fn window(
        kind: LimitKind,
        used_percent: f64,
        window_minutes: u32,
        resets_at: &str,
    ) -> LimitWindow {
        LimitWindow {
            kind,
            used_percent,
            window_minutes,
            resets_at: Some(utc(resets_at)),
        }
    }

    fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
        window(
            LimitKind::FiveHour,
            used_percent,
            LimitKind::FiveHour.minutes(),
            resets_at,
        )
    }

    fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
        window(
            LimitKind::SevenDay,
            used_percent,
            LimitKind::SevenDay.minutes(),
            resets_at,
        )
    }

    #[test]
    fn each_kind_has_its_window_length() {
        let rows = [
            (LimitKind::FiveHour, 300, Some(LimitKind::FiveHour)),
            (LimitKind::SevenDay, 10080, Some(LimitKind::SevenDay)),
            (
                LimitKind::SevenDayModel("opus".to_string()),
                10080,
                Some(LimitKind::SevenDay),
            ),
            (LimitKind::Month, 43200, Some(LimitKind::Month)),
        ];
        for (kind, minutes, plan_window) in rows {
            assert_eq!(kind.minutes(), minutes, "{kind:?}");
            assert_eq!(LimitKind::of_plan_window(minutes), plan_window, "{kind:?}");
        }
        assert_eq!(LimitKind::of_plan_window(60), None);
    }

    #[test]
    fn half_elapsed_is_on_track() {
        let pace = pace(&five_hour(50.0, "2026-11-30T14:30:00+00:00"), now());
        assert_eq!(
            pace,
            Pace {
                remaining_percent: 50.0,
                time_left_percent: 50.0,
                verdict: PaceVerdict::OnTrack,
            }
        );
    }

    #[test]
    fn spending_faster_than_refill_is_ahead() {
        let pace = pace(&five_hour(40.0, "2026-11-30T16:00:00+00:00"), now());
        assert!((pace.time_left_percent - 80.0).abs() < 1e-9);
        assert_eq!(pace.remaining_percent, 60.0);
        assert_eq!(pace.verdict, PaceVerdict::Ahead);
    }

    #[test]
    fn spending_slower_than_refill_is_under() {
        let pace = pace(&seven_day(50.0, "2026-12-01T12:00:00+00:00"), now());
        assert!((pace.time_left_percent - 100.0 / 7.0).abs() < 1e-9);
        assert_eq!(pace.verdict, PaceVerdict::Under);
    }

    #[test]
    fn gap_of_exactly_five_or_minus_five_is_on_track() {
        let half = "2026-11-30T14:30:00+00:00";
        assert_eq!(
            pace(&five_hour(55.0, half), now()).verdict,
            PaceVerdict::OnTrack
        );
        assert_eq!(
            pace(&five_hour(45.0, half), now()).verdict,
            PaceVerdict::OnTrack
        );
    }

    #[test]
    fn gap_just_past_five_leaves_on_track() {
        let half = "2026-11-30T14:30:00+00:00";
        assert_eq!(
            pace(&five_hour(55.01, half), now()).verdict,
            PaceVerdict::Ahead
        );
        assert_eq!(
            pace(&five_hour(44.99, half), now()).verdict,
            PaceVerdict::Under
        );
    }

    #[test]
    fn before_window_start_elapsed_is_zero() {
        let pace = pace(&five_hour(40.0, "2026-11-30T18:00:00+00:00"), now());
        assert_eq!(pace.time_left_percent, 100.0);
        assert_eq!(pace.remaining_percent, 60.0);
    }

    #[test]
    fn after_reset_elapsed_is_one() {
        let pace = pace(&five_hour(40.0, "2026-11-30T11:00:00+00:00"), now());
        assert_eq!(pace.time_left_percent, 0.0);
        assert_eq!(pace.remaining_percent, 60.0);
    }

    #[test]
    fn a_window_without_a_reset_has_not_started() {
        let idle = LimitWindow {
            resets_at: None,
            ..five_hour(0.0, RESETS_OK)
        };
        assert_eq!(
            pace(&idle, now()),
            Pace {
                remaining_percent: 100.0,
                time_left_percent: 100.0,
                verdict: PaceVerdict::OnTrack,
            }
        );
    }

    #[test]
    fn most_spent_picks_the_fuller_window() {
        let windows = vec![five_hour(23.0, RESETS_OK), seven_day(30.0, RESETS_OK)];
        assert_eq!(most_spent(&windows), Some(&windows[1]));
    }

    #[test]
    fn most_spent_breaks_ties_by_kind_order() {
        let windows = vec![seven_day(23.0, RESETS_OK), five_hour(23.0, RESETS_OK)];
        assert_eq!(most_spent(&windows), Some(&windows[1]));
        let windows = vec![
            window(
                LimitKind::SevenDayModel("opus".to_string()),
                23.0,
                LimitKind::SevenDay.minutes(),
                RESETS_OK,
            ),
            five_hour(23.0, RESETS_OK),
            seven_day(23.0, RESETS_OK),
        ];
        assert_eq!(most_spent(&windows), Some(&windows[1]));
    }

    #[test]
    fn most_spent_of_nothing_is_none() {
        assert_eq!(most_spent(&[]), None);
    }

    fn cache_at() -> DateTime<Utc> {
        utc("2026-11-25T06:00:00+00:00")
    }

    fn cache_window(used_percent: f64) -> LimitWindow {
        five_hour(used_percent, "2026-11-25T08:50:00+00:00")
    }

    #[test]
    fn the_cache_window_is_thirty_minutes() {
        assert_eq!(KEEP_LAST_GOOD, TimeDelta::minutes(30));
    }

    #[test]
    fn an_empty_cache_has_nothing_to_show() {
        assert_eq!(
            LimitsCache::default().current(cache_at()),
            Vec::<LimitWindow>::new()
        );
    }

    #[test]
    fn the_answer_is_held_from_the_moment_it_arrives() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        assert_eq!(cache.current(cache_at()), vec![cache_window(60.0)]);
    }

    #[test]
    fn the_answer_is_held_until_the_last_second() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        let last_second = cache_at() + TimeDelta::minutes(29) + TimeDelta::seconds(59);
        assert_eq!(cache.current(last_second), vec![cache_window(60.0)]);
    }

    #[test]
    fn the_answer_is_dropped_at_thirty_minutes() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        assert_eq!(
            cache.current(cache_at() + TimeDelta::minutes(30)),
            Vec::<LimitWindow>::new()
        );
    }

    #[test]
    fn a_clock_behind_the_answer_keeps_it() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        assert_eq!(
            cache.current(cache_at() - TimeDelta::minutes(1)),
            vec![cache_window(60.0)]
        );
    }

    #[test]
    fn an_empty_answer_replaces_the_stored_one() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        cache.record_success(cache_at() + TimeDelta::minutes(40), Vec::new());
        assert_eq!(
            cache.current(cache_at() + TimeDelta::minutes(41)),
            Vec::<LimitWindow>::new()
        );
    }

    #[test]
    fn a_new_success_restarts_the_thirty_minutes() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        cache.record_success(
            cache_at() + TimeDelta::minutes(25),
            vec![cache_window(70.0)],
        );
        assert_eq!(
            cache.current(cache_at() + TimeDelta::minutes(50)),
            vec![cache_window(70.0)]
        );
    }

    #[test]
    fn a_clock_far_behind_the_answer_keeps_it() {
        let mut cache = LimitsCache::default();
        cache.record_success(cache_at(), vec![cache_window(60.0)]);
        assert_eq!(
            cache.current(cache_at() - TimeDelta::minutes(31)),
            vec![cache_window(60.0)]
        );
    }
}
