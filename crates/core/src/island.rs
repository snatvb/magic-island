use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, LocalResult, NaiveDate, TimeDelta, TimeZone, Utc};

use crate::limits::{LimitKind, LimitWindow, PaceVerdict, most_spent, pace};
use crate::pricing::PriceTable;
use crate::session::{Provider, Session};

pub const MAX_ROWS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum Collapsed {
    Running {
        providers: Vec<Provider>,
        total_usd: f64,
        count: usize,
    },
    Idle {
        today_usd: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionRow {
    pub provider: Provider,
    pub name: String,
    pub model: String,
    pub cost_usd: f64,
    pub running_since: Option<DateTime<Utc>>,
    pub last_activity: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitBar {
    pub kind: LimitKind,
    pub remaining_percent: f64,
    pub time_left_percent: f64,
    pub verdict: PaceVerdict,
    pub resets_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitRing {
    pub kind: LimitKind,
    pub used_percent: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandSnapshot {
    pub collapsed: Collapsed,
    pub rows: Vec<SessionRow>,
    pub hidden_rows: usize,
    pub bars: Vec<LimitBar>,
    pub ring: Option<LimitRing>,
    pub today_usd: f64,
    pub week_usd: f64,
    pub unpriced_models: BTreeSet<String>,
    pub models_seen: BTreeSet<String>,
    pub reported_models: BTreeSet<String>,
}

struct Candidate {
    row: SessionRow,
    running: bool,
}

pub fn short_model(prices: &PriceTable, model_id: &str) -> String {
    if let Some(family) = prices.family_of(model_id) {
        return family.to_string();
    }
    model_id
        .rsplit_once('/')
        .map_or_else(|| model_id.to_string(), |(_, tail)| tail.to_string())
}

pub fn build_snapshot<'a, Tz: TimeZone>(
    sessions: impl IntoIterator<Item = &'a Session>,
    prices: &PriceTable,
    limits: &[LimitWindow],
    now: DateTime<Utc>,
    tz: &Tz,
) -> IslandSnapshot {
    let today = now.with_timezone(tz).date_naive();
    let day_start = local_midnight(tz, today);
    let day_end = local_midnight(tz, add_days(today, 1));
    let days_from_monday = i64::from(today.weekday().num_days_from_monday());
    let week_start = week_start(now, tz);
    let week_end = local_midnight(tz, add_days(today, 7 - days_from_monday));

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut today_usd = 0.0;
    let mut week_usd = 0.0;
    let mut unpriced_models = BTreeSet::new();
    let mut models_seen = BTreeSet::new();
    let mut reported_models = BTreeSet::new();

    for session in sessions {
        today_usd += session.cost_between(prices, day_start, day_end);
        week_usd += session.cost_between(prices, week_start, week_end);
        unpriced_models.extend(session.unpriced_models(prices, week_start));
        models_seen.extend(session.models_seen());
        reported_models.extend(session.reported_models(week_start));
        let running_since = session.running_since(now);
        let last_activity = session.last_activity();
        let is_today = running_since.is_some()
            || last_activity.is_some_and(|at| at >= day_start && at < day_end);
        if !is_today {
            continue;
        }
        candidates.push(Candidate {
            row: SessionRow {
                provider: session.provider(),
                name: session.name(),
                model: session
                    .model()
                    .map_or_else(String::new, |model| short_model(prices, model)),
                cost_usd: session.cost_total(prices),
                running_since,
                last_activity,
            },
            running: running_since.is_some(),
        });
    }

    let running_count = candidates
        .iter()
        .filter(|candidate| candidate.running)
        .count();
    let collapsed = if running_count > 0 {
        Collapsed::Running {
            providers: candidates
                .iter()
                .filter(|candidate| candidate.running)
                .map(|candidate| candidate.row.provider)
                .collect::<BTreeSet<Provider>>()
                .into_iter()
                .collect(),
            total_usd: candidates
                .iter()
                .filter(|candidate| candidate.running)
                .map(|candidate| candidate.row.cost_usd)
                .sum(),
            count: running_count,
        }
    } else {
        Collapsed::Idle { today_usd }
    };

    candidates.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| b.row.last_activity.cmp(&a.row.last_activity))
            .then_with(|| a.row.name.cmp(&b.row.name))
    });
    let hidden_rows = candidates.len().saturating_sub(MAX_ROWS);
    candidates.truncate(MAX_ROWS);

    let bars = [LimitKind::FiveHour, LimitKind::SevenDay]
        .into_iter()
        .filter_map(|kind| {
            limits
                .iter()
                .find(|window| window.kind == kind)
                .map(|window| {
                    let computed = pace(window, now);
                    LimitBar {
                        kind,
                        remaining_percent: computed.remaining_percent,
                        time_left_percent: computed.time_left_percent,
                        verdict: computed.verdict,
                        resets_at: window.resets_at,
                    }
                })
        })
        .collect();

    let ring = most_spent(limits).map(|window| LimitRing {
        kind: window.kind.clone(),
        used_percent: window.used_percent,
    });

    IslandSnapshot {
        collapsed,
        rows: candidates
            .into_iter()
            .map(|candidate| candidate.row)
            .collect(),
        hidden_rows,
        bars,
        ring,
        today_usd,
        week_usd,
        unpriced_models,
        models_seen,
        reported_models,
    }
}

pub fn week_start<Tz: TimeZone>(now: DateTime<Utc>, tz: &Tz) -> DateTime<Utc> {
    let today = now.with_timezone(tz).date_naive();
    let days_from_monday = i64::from(today.weekday().num_days_from_monday());
    local_midnight(tz, add_days(today, -days_from_monday))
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

fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(TimeDelta::days(days))
        .expect("date stays inside the chrono range")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
    use crate::pricing::{Speed, TokenUsage};
    use crate::session::Stream;
    use chrono::FixedOffset;

    const OPUS: &str = "claude-opus-5-5";

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn tz(hours: i32) -> FixedOffset {
        FixedOffset::east_opt(hours * 3600).expect("valid offset")
    }

    fn prices() -> PriceTable {
        PriceTable::from_json(
            r#"{"models":{"claude-opus-5-5":{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{"opus":"claude-opus-5-5"}}"#,
        )
        .expect("valid price table")
    }

    fn within(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 1e-9
    }

    fn dollars(millions: u64) -> u64 {
        millions * 1_000_000
    }

    fn usage(input: u64) -> TokenUsage {
        TokenUsage {
            input,
            ..TokenUsage::default()
        }
    }

    fn line(record: ClaudeRecord) -> ClaudeLine {
        ClaudeLine { cwd: None, record }
    }

    fn push(session: &mut Session, records: impl IntoIterator<Item = ClaudeRecord>) {
        for record in records {
            session.apply(&Stream::Main, line(record));
        }
    }

    fn push_subagent(
        session: &mut Session,
        name: &str,
        records: impl IntoIterator<Item = ClaudeRecord>,
    ) {
        let stream = Stream::Subagent(name.to_string());
        for record in records {
            session.apply(&stream, line(record));
        }
    }

    fn assistant(
        at: DateTime<Utc>,
        message_id: &str,
        model: &str,
        closing: bool,
        input: u64,
    ) -> ClaudeRecord {
        ClaudeRecord::Assistant(AssistantMessage {
            at,
            message_id: message_id.to_string(),
            request_id: Some("req_1".to_string()),
            model: model.to_string(),
            stop_reason: closing.then(|| "end_turn".to_string()),
            usage: usage(input),
            speed: Speed::Standard,
        })
    }

    fn finished(id: &str, model: &str, at: DateTime<Utc>, usd: u64) -> Session {
        let mut session = Session::new(Provider::Claude, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: at - TimeDelta::seconds(1),
                },
                assistant(at, "msg_1", model, true, dollars(usd)),
            ],
        );
        session
    }

    fn running(id: &str, model: &str, last: DateTime<Utc>, usd: u64) -> Session {
        let mut session = Session::new(Provider::Claude, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: last - TimeDelta::minutes(2),
                },
                assistant(last, "msg_1", model, false, dollars(usd)),
            ],
        );
        session
    }

    fn titled(mut session: Session, name: &str) -> Session {
        push(&mut session, [ClaudeRecord::Title(name.to_string())]);
        session
    }

    fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent,
            window_minutes: 300,
            resets_at: utc(resets_at),
        }
    }

    fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::SevenDay,
            used_percent,
            window_minutes: 10080,
            resets_at: utc(resets_at),
        }
    }

    fn model_window(name: &str, used_percent: f64) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::SevenDayModel(name.to_string()),
            used_percent,
            window_minutes: 10080,
            resets_at: utc("2026-12-06T12:00:00+00:00"),
        }
    }

    fn snapshot(
        sessions: &[Session],
        limits: &[LimitWindow],
        now: &str,
        offset: i32,
    ) -> IslandSnapshot {
        build_snapshot(sessions, &prices(), limits, utc(now), &tz(offset))
    }

    #[test]
    fn nothing_at_all_gives_an_empty_idle_snapshot() {
        let snapshot = snapshot(&[], &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        assert!(snapshot.rows.is_empty());
        assert_eq!(snapshot.hidden_rows, 0);
        assert!(snapshot.bars.is_empty());
        assert_eq!(snapshot.ring, None);
        assert!(within(snapshot.today_usd, 0.0));
        assert!(within(snapshot.week_usd, 0.0));
        assert!(snapshot.unpriced_models.is_empty());
        assert!(snapshot.models_seen.is_empty());
    }

    #[test]
    fn running_sessions_collapse_into_providers_dollars_and_count() {
        let first = running("run_a", OPUS, utc("2026-12-02T11:58:00Z"), 4);
        let second = running("run_b", OPUS, utc("2026-12-02T11:57:00Z"), 8);
        let done = finished("done_c", OPUS, utc("2026-12-02T11:50:00Z"), 1);
        let snapshot = snapshot(&[first, second, done], &[], "2026-12-02T12:00:00Z", 0);
        match &snapshot.collapsed {
            Collapsed::Running {
                providers,
                total_usd,
                count,
            } => {
                assert_eq!(providers, &vec![Provider::Claude]);
                assert!(within(*total_usd, 12.0), "{total_usd:?}");
                assert_eq!(*count, 2);
            }
            other => panic!("expected a running collapse, got {other:?}"),
        }
        assert_eq!(snapshot.rows.len(), 3);
        assert_eq!(snapshot.rows[0].name, "run_a");
        assert_eq!(snapshot.rows[0].model, "opus");
        assert_eq!(
            snapshot.rows[0].running_since,
            Some(utc("2026-12-02T11:56:00Z"))
        );
        assert!(within(snapshot.rows[0].cost_usd, 4.0));
        assert_eq!(snapshot.rows[1].name, "run_b");
        assert_eq!(snapshot.rows[2].name, "done_c");
        assert_eq!(snapshot.rows[2].running_since, None);
        assert!(within(snapshot.rows[2].cost_usd, 1.0));
    }

    #[test]
    fn totals_split_at_local_midnight_within_the_week() {
        let mut mixed = Session::new(Provider::Claude, "mix".to_string());
        push(
            &mut mixed,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T08:59:00Z"),
                },
                assistant(
                    utc("2026-12-01T09:00:00Z"),
                    "msg_1",
                    OPUS,
                    false,
                    dollars(5),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T08:59:00Z"),
                },
                assistant(utc("2026-12-02T09:00:00Z"), "msg_2", OPUS, true, dollars(3)),
            ],
        );
        let snapshot = snapshot(&[mixed], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 3.0 });
        assert!(within(snapshot.today_usd, 3.0));
        assert!(within(snapshot.week_usd, 8.0));
        assert_eq!(snapshot.rows.len(), 1);
        assert!(within(snapshot.rows[0].cost_usd, 8.0));
    }

    #[test]
    fn the_running_session_with_the_latest_activity_comes_first() {
        let late = running("late", OPUS, utc("2026-11-30T10:07:00Z"), 1);
        let early = running("early", OPUS, utc("2026-11-30T10:05:00Z"), 1);
        let snapshot = snapshot(&[early, late], &[], "2026-11-30T10:08:00Z", 0);
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(snapshot.rows[0].name, "late");
        assert_eq!(
            snapshot.rows[0].last_activity,
            Some(utc("2026-11-30T10:07:00Z"))
        );
    }

    #[test]
    fn a_running_session_from_yesterday_is_still_a_row() {
        let night = running("night", OPUS, utc("2026-12-01T23:58:00Z"), 2);
        let snapshot = snapshot(&[night], &[], "2026-12-02T00:03:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "night");
        match &snapshot.collapsed {
            Collapsed::Running {
                count, total_usd, ..
            } => {
                assert_eq!(*count, 1);
                assert!(within(*total_usd, 2.0), "{total_usd:?}");
            }
            other => panic!("expected a running collapse, got {other:?}"),
        }
    }

    #[test]
    fn a_running_subagent_makes_an_idle_session_show_as_running() {
        let mut quiet = finished("quiet", OPUS, utc("2026-12-02T11:50:00Z"), 1);
        push_subagent(
            &mut quiet,
            "a",
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T11:56:00Z"),
                },
                assistant(utc("2026-12-02T11:57:00Z"), "msg_sub", OPUS, false, 0),
            ],
        );
        let snapshot = snapshot(&[quiet], &[], "2026-12-02T11:59:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(
            snapshot.rows[0].running_since,
            Some(utc("2026-12-02T11:56:00Z"))
        );
        match &snapshot.collapsed {
            Collapsed::Running { count, .. } => assert_eq!(*count, 1),
            other => panic!("expected a running collapse, got {other:?}"),
        }
    }

    #[test]
    fn ten_today_sessions_keep_eight_rows_and_hide_two() {
        let sessions: Vec<Session> = (0..10)
            .map(|n| {
                finished(
                    &format!("s{n}"),
                    OPUS,
                    utc(&format!("2026-11-30T10:0{n}:00Z")),
                    1,
                )
            })
            .collect();
        let snapshot = snapshot(&sessions, &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
        assert_eq!(snapshot.hidden_rows, 2);
    }

    #[test]
    fn eight_today_sessions_hide_nothing() {
        let sessions: Vec<Session> = (0..8)
            .map(|n| {
                finished(
                    &format!("s{n}"),
                    OPUS,
                    utc(&format!("2026-11-30T10:0{n}:00Z")),
                    1,
                )
            })
            .collect();
        let snapshot = snapshot(&sessions, &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
        assert_eq!(snapshot.hidden_rows, 0);
    }

    #[test]
    fn equal_activity_breaks_ties_by_name() {
        let at = utc("2026-11-30T10:00:00Z");
        let b = titled(finished("bb", OPUS, at, 1), "b");
        let a = titled(finished("aa", OPUS, at, 1), "a");
        let snapshot = snapshot(&[b, a], &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(snapshot.rows[0].name, "a");
        assert_eq!(snapshot.rows[1].name, "b");
    }

    #[test]
    fn a_session_without_model_shows_an_empty_model() {
        let mut silent = Session::new(Provider::Claude, "silent".to_string());
        push(
            &mut silent,
            [ClaudeRecord::Prompt {
                at: utc("2026-11-30T10:00:00Z"),
            }],
        );
        let snapshot = snapshot(&[silent], &[], "2026-11-30T10:05:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].model, "");
    }

    #[test]
    fn bars_follow_five_hour_then_seven_day_whatever_the_input_order() {
        let five = five_hour(50.0, "2026-11-30T14:30:00Z");
        let seven = seven_day(20.0, "2026-12-04T00:00:00Z");
        let snapshot = snapshot(&[], &[seven, five], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 2);
        assert_eq!(
            snapshot.bars[0],
            LimitBar {
                kind: LimitKind::FiveHour,
                remaining_percent: 50.0,
                time_left_percent: 50.0,
                verdict: PaceVerdict::OnTrack,
                resets_at: utc("2026-11-30T14:30:00Z"),
            }
        );
        assert_eq!(
            snapshot.bars[1],
            LimitBar {
                kind: LimitKind::SevenDay,
                remaining_percent: 80.0,
                time_left_percent: 50.0,
                verdict: PaceVerdict::Under,
                resets_at: utc("2026-12-04T00:00:00Z"),
            }
        );
    }

    #[test]
    fn a_missing_window_is_skipped_in_bars() {
        let five = five_hour(50.0, "2026-11-30T14:30:00Z");
        let snapshot = snapshot(&[], &[five], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 1);
        assert_eq!(snapshot.bars[0].kind, LimitKind::FiveHour);
    }

    #[test]
    fn unpriced_models_union_over_this_weeks_sessions() {
        let x = finished("sx", "x", utc("2026-11-30T10:00:00Z"), 1);
        let y = finished("sy", "y", utc("2026-11-30T10:01:00Z"), 1);
        let z = finished("sz", "z", utc("2026-11-29T10:00:00Z"), 1);
        let snapshot = snapshot(&[x, y, z], &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(
            snapshot.unpriced_models,
            BTreeSet::from(["x".to_string(), "y".to_string()]),
            "a model whose only answer is from last week must not be flagged"
        );
        assert_eq!(
            snapshot.models_seen,
            BTreeSet::from(["x".to_string(), "y".to_string(), "z".to_string()])
        );
        assert!(
            snapshot.reported_models.is_empty(),
            "Claude Code never prices an answer, so no model it ran may read as priced by the agent"
        );
        assert_eq!(snapshot.rows.len(), 2);
    }

    #[test]
    fn activity_exactly_at_local_midnight_is_today() {
        let edge = finished("edge", OPUS, utc("2026-12-02T00:00:00Z"), 3);
        let snapshot = snapshot(&[edge], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert!(within(snapshot.today_usd, 3.0));
    }

    #[test]
    fn activity_at_yesterday_2359_is_not_today() {
        let edge = finished("edge", OPUS, utc("2026-12-01T23:59:00Z"), 5);
        let snapshot = snapshot(&[edge], &[], "2026-12-02T12:00:00Z", 0);
        assert!(snapshot.rows.is_empty());
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        assert!(within(snapshot.week_usd, 5.0));
    }

    #[test]
    fn the_local_timezone_moves_the_day_boundary() {
        let early = finished("early", OPUS, utc("2026-11-30T22:30:00Z"), 2);
        let snapshot = snapshot(&[early], &[], "2026-12-01T08:00:00Z", 3);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 2.0 });
    }

    #[test]
    fn today_is_the_local_date_when_utc_is_still_yesterday() {
        let early = finished("early", OPUS, utc("2026-11-30T21:30:00Z"), 2);
        let snapshot = snapshot(&[early], &[], "2026-11-30T22:30:00Z", 3);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 2.0 });
    }

    #[test]
    fn a_sunday_message_is_out_of_a_monday_week() {
        let sun = finished("sun", OPUS, utc("2026-11-29T23:00:00Z"), 3);
        let snapshot = snapshot(&[sun], &[], "2026-11-30T10:00:00Z", 0);
        assert!(within(snapshot.week_usd, 0.0), "{:?}", snapshot.week_usd);
        assert!(snapshot.rows.is_empty());
    }

    #[test]
    fn a_monday_midnight_message_is_in_the_week() {
        let mon = finished("mon", OPUS, utc("2026-11-30T00:00:00Z"), 4);
        let snapshot = snapshot(&[mon], &[], "2026-12-06T12:00:00Z", 0);
        assert!(within(snapshot.week_usd, 4.0), "{:?}", snapshot.week_usd);
    }

    #[test]
    fn fixture_limits_give_two_bars_and_the_five_hour_ring() {
        let limits = crate::limits::parse_claude_usage(include_str!(
            "../tests/fixtures/claude/get_usage.json"
        ))
        .expect("valid fixture");
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 2);
        assert_eq!(snapshot.bars[0].kind, LimitKind::FiveHour);
        assert_eq!(snapshot.bars[1].kind, LimitKind::SevenDay);
        assert_eq!(
            snapshot.ring,
            Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 23.0,
            })
        );
    }

    #[test]
    fn the_ring_can_come_from_a_model_window() {
        let limits = vec![
            five_hour(23.0, "2026-11-30T14:30:00Z"),
            seven_day(18.5, "2026-12-03T00:00:00Z"),
            model_window("fable", 95.0),
        ];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 2);
        assert_eq!(
            snapshot.ring,
            Some(LimitRing {
                kind: LimitKind::SevenDayModel("fable".to_string()),
                used_percent: 95.0,
            })
        );
    }

    #[test]
    fn model_windows_alone_give_no_bars() {
        let limits = vec![model_window("opus", 90.0)];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert!(snapshot.bars.is_empty());
        assert_eq!(
            snapshot.ring,
            Some(LimitRing {
                kind: LimitKind::SevenDayModel("opus".to_string()),
                used_percent: 90.0,
            })
        );
    }

    #[test]
    fn short_model_names_the_known_families() {
        let prices = PriceTable::embedded();
        assert_eq!(short_model(&prices, "claude-opus-5-5"), "opus");
        assert_eq!(short_model(&prices, "claude-fable-5-2"), "fable");
        assert_eq!(
            short_model(&prices, "qwen3.8-flash-next"),
            "qwen3.8-flash-next"
        );
    }

    #[test]
    fn short_model_checks_fable_first_and_ignores_case() {
        let prices = PriceTable::embedded();
        assert_eq!(short_model(&prices, "claude-sonnet-5-5"), "sonnet");
        assert_eq!(short_model(&prices, "claude-haiku-5-5"), "haiku");
        assert_eq!(short_model(&prices, "CLAUDE-OPUS-9"), "opus");
        assert_eq!(short_model(&prices, "fable-opus-mix"), "fable");
    }

    #[test]
    fn short_model_strips_the_provider_prefix_when_no_family_matches() {
        let prices = PriceTable::embedded();
        assert_eq!(
            short_model(&prices, "gateway/qwen3.8-flash-next"),
            "qwen3.8-flash-next"
        );
        assert_eq!(short_model(&prices, "plain-model"), "plain-model");
        assert_eq!(short_model(&prices, "a/b/c"), "c");
    }

    #[test]
    fn short_model_prefers_the_family_over_a_provider_prefix() {
        let prices = PriceTable::embedded();
        assert_eq!(
            short_model(&prices, "anthropic/claude-sonnet-5-5"),
            "sonnet"
        );
    }

    #[test]
    fn week_start_is_monday_midnight_for_a_wednesday() {
        assert_eq!(
            week_start(utc("2026-11-25T06:20:00Z"), &tz(0)),
            utc("2026-11-23T00:00:00Z")
        );
    }

    #[test]
    fn week_start_of_monday_midnight_is_itself() {
        assert_eq!(
            week_start(utc("2026-11-23T00:00:00Z"), &tz(0)),
            utc("2026-11-23T00:00:00Z")
        );
    }

    #[test]
    fn week_start_of_sunday_evening_is_the_same_monday() {
        assert_eq!(
            week_start(utc("2026-11-29T23:59:59Z"), &tz(0)),
            utc("2026-11-23T00:00:00Z")
        );
    }

    #[test]
    fn week_start_follows_the_local_week_ahead_of_utc() {
        assert_eq!(
            week_start(utc("2026-11-22T22:00:00Z"), &tz(3)),
            utc("2026-11-22T21:00:00Z")
        );
    }

    #[test]
    fn week_start_follows_the_local_week_behind_utc() {
        assert_eq!(
            week_start(utc("2026-11-23T03:00:00Z"), &tz(-5)),
            utc("2026-11-16T05:00:00Z")
        );
    }
}
