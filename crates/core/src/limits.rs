use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use std::cmp::Ordering;

const FIVE_HOUR_MINUTES: u32 = 300;
const SEVEN_DAY_MINUTES: u32 = 10080;

pub const KEEP_LAST_GOOD: TimeDelta = TimeDelta::minutes(30);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LimitKind {
    FiveHour,
    SevenDay,
    SevenDayModel(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitWindow {
    pub kind: LimitKind,
    pub used_percent: f64,
    pub window_minutes: u32,
    pub resets_at: DateTime<Utc>,
}

#[derive(Debug)]
pub struct LimitsError(String);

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

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "type")]
    kind: Option<String>,
    response: Option<RawEnvelope>,
}

#[derive(Deserialize)]
struct RawEnvelope {
    subtype: Option<String>,
    response: Option<RawPayload>,
}

#[derive(Deserialize)]
struct RawPayload {
    rate_limits: Option<RawRateLimits>,
}

#[derive(Deserialize)]
struct RawRateLimits {
    five_hour: Option<RawWindow>,
    seven_day: Option<RawWindow>,
    seven_day_opus: Option<RawWindow>,
    seven_day_sonnet: Option<RawWindow>,
    model_scoped: Option<Vec<RawScoped>>,
}

#[derive(Deserialize)]
struct RawWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct RawScoped {
    display_name: Option<String>,
    utilization: Option<f64>,
    resets_at: Option<String>,
}

pub fn is_control_response(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line).is_ok_and(|value| {
        value
            .get("type")
            .is_some_and(|kind| kind.as_str() == Some("control_response"))
    })
}

pub fn parse_claude_usage(line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
    let raw: Raw =
        serde_json::from_str(line).map_err(|err| LimitsError(format!("not valid json: {err}")))?;
    if raw.kind.as_deref() != Some("control_response") {
        return Err(LimitsError("not a control response".to_string()));
    }
    let envelope = raw
        .response
        .ok_or_else(|| LimitsError("no response".to_string()))?;
    if envelope.subtype.as_deref() != Some("success") {
        return Err(LimitsError("response is not a success".to_string()));
    }
    let payload = envelope
        .response
        .ok_or_else(|| LimitsError("no payload".to_string()))?;
    let limits = payload
        .rate_limits
        .ok_or_else(|| LimitsError("no rate_limits".to_string()))?;

    let mut windows = Vec::new();
    push(
        &mut windows,
        LimitKind::FiveHour,
        FIVE_HOUR_MINUTES,
        limits.five_hour,
    );
    push(
        &mut windows,
        LimitKind::SevenDay,
        SEVEN_DAY_MINUTES,
        limits.seven_day,
    );
    push(
        &mut windows,
        LimitKind::SevenDayModel("opus".to_string()),
        SEVEN_DAY_MINUTES,
        limits.seven_day_opus,
    );
    push(
        &mut windows,
        LimitKind::SevenDayModel("sonnet".to_string()),
        SEVEN_DAY_MINUTES,
        limits.seven_day_sonnet,
    );
    for item in limits.model_scoped.unwrap_or_default() {
        if let Some(display_name) = item.display_name {
            push(
                &mut windows,
                LimitKind::SevenDayModel(display_name.to_lowercase()),
                SEVEN_DAY_MINUTES,
                Some(RawWindow {
                    utilization: item.utilization,
                    resets_at: item.resets_at,
                }),
            );
        }
    }
    windows.sort_by_key(|window| window.kind.clone());
    Ok(windows)
}

fn push(
    windows: &mut Vec<LimitWindow>,
    kind: LimitKind,
    window_minutes: u32,
    raw: Option<RawWindow>,
) {
    if windows.iter().any(|window| window.kind == kind) {
        return;
    }
    if let Some(raw) = raw
        && let Some(resets_at) = raw.resets_at.as_deref()
        && let Ok(resets_at) = DateTime::parse_from_rfc3339(resets_at)
    {
        windows.push(LimitWindow {
            used_percent: raw.utilization.unwrap_or(0.0).clamp(0.0, 100.0),
            kind,
            window_minutes,
            resets_at: resets_at.with_timezone(&Utc),
        });
    }
}

pub fn pace(window: &LimitWindow, now: DateTime<Utc>) -> Pace {
    let window_ms = i64::from(window.window_minutes) * 60_000;
    let remaining_ms = window
        .resets_at
        .signed_duration_since(now)
        .num_milliseconds();
    let elapsed = ((window_ms - remaining_ms) as f64 / window_ms as f64).clamp(0.0, 1.0);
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
            resets_at: utc(resets_at),
        }
    }

    fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
        window(
            LimitKind::FiveHour,
            used_percent,
            FIVE_HOUR_MINUTES,
            resets_at,
        )
    }

    fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
        window(
            LimitKind::SevenDay,
            used_percent,
            SEVEN_DAY_MINUTES,
            resets_at,
        )
    }

    fn opus() -> LimitKind {
        LimitKind::SevenDayModel("opus".to_string())
    }

    fn control_line(kind: &str, subtype: &str, payload: &str) -> String {
        format!(r#"{{"type":"{kind}","response":{{"subtype":"{subtype}","response":{payload}}}}}"#)
    }

    fn rate_limits_line(body: &str) -> String {
        control_line(
            "control_response",
            "success",
            &format!(r#"{{"rate_limits":{body}}}"#),
        )
    }

    fn window_json(utilization: &str) -> String {
        format!(r#"{{"utilization":{utilization},"resets_at":"{RESETS_OK}"}}"#)
    }

    #[test]
    fn parses_the_cli_answer() {
        let line = include_str!("../tests/fixtures/claude/get_usage.json");
        let windows = parse_claude_usage(line).unwrap();
        assert_eq!(
            windows,
            vec![
                five_hour(23.0, "2026-11-30T23:49:59.848929+00:00"),
                seven_day(18.5, "2026-12-06T00:59:59.848947+00:00"),
                window(
                    LimitKind::SevenDayModel("fable".to_string()),
                    0.0,
                    SEVEN_DAY_MINUTES,
                    "2026-12-06T01:00:00+00:00",
                ),
            ]
        );
    }

    #[test]
    fn rejects_text_that_is_not_json() {
        assert!(parse_claude_usage("not json").is_err());
    }

    #[test]
    fn rejects_wrong_record_type() {
        let line = control_line(
            "assistant",
            "success",
            r#"{"rate_limits":{"five_hour":null}}"#,
        );
        assert!(parse_claude_usage(&line).is_err());
    }

    #[test]
    fn rejects_missing_record_type() {
        let line =
            r#"{"response":{"subtype":"success","response":{"rate_limits":{"five_hour":null}}}}"#;
        assert!(parse_claude_usage(line).is_err());
    }

    #[test]
    fn rejects_error_subtype() {
        let line = control_line(
            "control_response",
            "error",
            r#"{"rate_limits":{"five_hour":null}}"#,
        );
        assert!(parse_claude_usage(&line).is_err());
    }

    #[test]
    fn rejects_answer_without_rate_limits() {
        let line = control_line(
            "control_response",
            "success",
            r#"{"subscription_type":"x"}"#,
        );
        assert!(parse_claude_usage(&line).is_err());
    }

    #[test]
    fn empty_when_every_window_is_null() {
        let body = r#"{"five_hour":null,"seven_day":null,"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":null}"#;
        assert_eq!(parse_claude_usage(&rate_limits_line(body)).unwrap(), vec![]);
    }

    #[test]
    fn clamps_utilization_to_the_range() {
        let body = format!(
            r#"{{"five_hour":{},"seven_day":{}}}"#,
            window_json("140"),
            window_json("-3")
        );
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        assert_eq!(
            windows,
            vec![five_hour(100.0, RESETS_OK), seven_day(0.0, RESETS_OK)]
        );
    }

    #[test]
    fn keeps_one_opus_window_when_model_scoped_duplicates_it() {
        let body = format!(
            r#"{{"seven_day_opus":{},"model_scoped":[{{"display_name":"opus","utilization":99,"resets_at":"{RESETS_OK}"}}]}}"#,
            window_json("12")
        );
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        assert_eq!(
            windows,
            vec![window(opus(), 12.0, SEVEN_DAY_MINUTES, RESETS_OK)]
        );
    }

    #[test]
    fn model_scoped_name_case_collapses_with_the_named_window() {
        let body = format!(
            r#"{{"seven_day_opus":{},"model_scoped":[{{"display_name":"Opus","utilization":99,"resets_at":"{RESETS_OK}"}}]}}"#,
            window_json("12")
        );
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        let opus_windows: Vec<&LimitWindow> = windows
            .iter()
            .filter(|window| window.kind == opus())
            .collect();
        assert_eq!(opus_windows.len(), 1);
        assert_eq!(opus_windows[0].used_percent, 12.0);
    }

    #[test]
    fn parses_named_seven_day_sonnet() {
        let body = format!(r#"{{"seven_day_sonnet":{}}}"#, window_json("31"));
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        assert_eq!(
            windows,
            vec![window(
                LimitKind::SevenDayModel("sonnet".to_string()),
                31.0,
                SEVEN_DAY_MINUTES,
                RESETS_OK,
            )]
        );
    }

    #[test]
    fn skips_window_without_resets_at() {
        let body = format!(
            r#"{{"five_hour":{{"utilization":40}},"seven_day":{}}}"#,
            window_json("10")
        );
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        assert_eq!(windows, vec![seven_day(10.0, RESETS_OK)]);
    }

    #[test]
    fn skips_window_with_unparsable_resets_at() {
        let body = format!(
            r#"{{"five_hour":{{"utilization":40,"resets_at":"soon"}},"seven_day":{}}}"#,
            window_json("10")
        );
        let windows = parse_claude_usage(&rate_limits_line(&body)).unwrap();
        assert_eq!(windows, vec![seven_day(10.0, RESETS_OK)]);
    }

    #[test]
    fn orders_windows_by_kind() {
        let body = format!(
            r#"{{"model_scoped":[{{"display_name":"zeta","utilization":1,"resets_at":"{RESETS_OK}"}},{{"display_name":"alpha","utilization":2,"resets_at":"{RESETS_OK}"}}],"seven_day":{},"five_hour":{}}}"#,
            window_json("10"),
            window_json("20")
        );
        let kinds: Vec<LimitKind> = parse_claude_usage(&rate_limits_line(&body))
            .unwrap()
            .into_iter()
            .map(|window| window.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                LimitKind::FiveHour,
                LimitKind::SevenDay,
                LimitKind::SevenDayModel("alpha".to_string()),
                LimitKind::SevenDayModel("zeta".to_string()),
            ]
        );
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
                SEVEN_DAY_MINUTES,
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

    #[test]
    fn the_fixture_line_is_a_control_response() {
        let line = include_str!("../tests/fixtures/claude/get_usage.json");
        assert!(is_control_response(line));
    }

    #[test]
    fn spaces_inside_the_json_do_not_hide_a_control_response() {
        assert!(is_control_response(
            r#"{"type": "control_response", "response": {}}"#
        ));
    }

    #[test]
    fn a_control_response_type_only_nested_deeper_is_not_a_control_response() {
        assert!(!is_control_response(
            r#"{"type":"assistant","x":{"type":"control_response"}}"#
        ));
    }

    #[test]
    fn a_control_request_is_not_a_control_response() {
        assert!(!is_control_response(r#"{"type":"control_request"}"#));
    }

    #[test]
    fn lines_that_are_not_objects_with_a_string_type_are_rejected() {
        assert!(!is_control_response("not json"));
        assert!(!is_control_response(""));
        assert!(!is_control_response("[]"));
        assert!(!is_control_response(r#"{"type":5}"#));
    }
}
