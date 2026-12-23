use chrono::{DateTime, TimeDelta, Utc};

use magic_island_domain::limits::{LimitKind, LimitWindow, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{LimitBar, LimitGroup, MachineLimits};

use super::Account;
use crate::fixtures::{NOW_MILLIS, at};
use crate::{Message, MessageError};

fn window(kind: LimitKind, used_percent: f64, resets_at: Option<DateTime<Utc>>) -> LimitWindow {
    LimitWindow {
        window_minutes: kind.minutes(),
        kind,
        used_percent,
        resets_at,
    }
}

fn claude(windows: Vec<LimitWindow>) -> MachineLimits {
    MachineLimits {
        provider: Provider::Claude,
        windows,
    }
}

fn read(limits: &str) -> Vec<MachineLimits> {
    match Message::from_line(&format!(r#"{{"limits":{limits}}}"#)) {
        Ok(Message::Limits(limits)) => limits,
        other => panic!("not limits: {other:?}"),
    }
}

#[test]
fn limits_travel_as_kind_percent_and_reset_time() {
    use LimitKind::*;
    let now = Some(at(NOW_MILLIS));
    let limits = vec![
        claude(vec![
            window(FiveHour, 12.5, now),
            window(SevenDay, 0.0, None),
            window(FiveHourModel("Opus 5".to_string()), 1.0, now),
            window(SevenDayModel("Fable:X".to_string()), 2.0, now),
        ]),
        MachineLimits {
            provider: Provider::Grok,
            windows: vec![
                window(Month, 100.0, now),
                window(MonthPool("Chat".to_string()), 3.0, now),
            ],
        },
    ];
    let line = Message::Limits(limits.clone()).to_line().unwrap();
    let expected = r#"{"limits":[{"provider":"claude","windows":[{"kind":"5h","used":12.5,"resets":1790000000123},{"kind":"7d","used":0.0},{"kind":"5h:Opus 5","used":1.0,"resets":1790000000123},{"kind":"7d:Fable:X","used":2.0,"resets":1790000000123}]},{"provider":"grok","windows":[{"kind":"30d","used":100.0,"resets":1790000000123},{"kind":"30d:Chat","used":3.0,"resets":1790000000123}]}]}"#;
    assert_eq!(line.trim_end(), expected);
    assert_eq!(Message::from_line(&line).unwrap(), Message::Limits(limits));
}

#[test]
fn a_window_of_an_unusual_length_travels_with_its_length() {
    let pool = LimitWindow {
        window_minutes: 31 * 24 * 60,
        ..window(LimitKind::MonthPool("Chat".to_string()), 3.0, None)
    };
    let limits = Message::Limits(vec![claude(vec![pool])]);
    let line = limits.to_line().unwrap();
    assert!(line.contains(r#""minutes":44640"#), "{line}");
    assert_eq!(Message::from_line(&line).unwrap(), limits);

    let empty = read(r#"[{"provider":"claude","windows":[{"kind":"5h","used":1,"minutes":0}]}]"#);
    assert_eq!(
        empty,
        [claude(vec![window(LimitKind::FiveHour, 1.0, None)])]
    );
}

#[test]
fn an_empty_list_of_limits_reads_back() {
    let line = Message::Limits(Vec::new()).to_line().unwrap();
    assert_eq!(line, "{\"limits\":[]}\n");
    assert_eq!(read("[]"), []);
}

#[test]
fn what_is_not_known_is_dropped_from_the_limits() {
    let five_hour = |used| vec![claude(vec![window(LimitKind::FiveHour, used, None)])];
    let known = r#"{"provider":"claude","windows":[{"kind":"5h","used":7}]}"#;
    for (limits, expected) in [
        (
            format!(r#"[{{"provider":"skynet","windows":[{{"kind":"5h","used":1}}]}},{known}]"#),
            five_hour(7.0),
        ),
        (
            r#"[{"provider":"claude","windows":[{"kind":"9y","used":1},{"kind":"9y:x","used":1},{"kind":"5h:","used":1},{"kind":"5h","used":7}]}]"#
                .to_string(),
            five_hour(7.0),
        ),
        (
            format!(r#"[{known},{{"provider":"claude","windows":[{{"kind":"5h","used":9}}]}}]"#),
            five_hour(7.0),
        ),
        (
            r#"[{"provider":"claude","windows":[{"kind":"9y","used":1}]}]"#.to_string(),
            Vec::new(),
        ),
        (r#"[{"provider":"claude"}]"#.to_string(), Vec::new()),
        (
            r#"[{"provider":"claude","windows":[{"kind":"5h","used":-3}]}]"#.to_string(),
            five_hour(0.0),
        ),
        (
            r#"[{"provider":"claude","windows":[{"kind":"5h","used":101,"mood":"good"}]}]"#
                .to_string(),
            five_hour(100.0),
        ),
    ] {
        assert_eq!(read(&limits), expected, "{limits}");
    }
}

#[test]
fn agents_are_read_in_the_order_the_panel_shows_them() {
    let read = read(
        r#"[{"provider":"codex","windows":[{"kind":"5h","used":1}]},{"provider":"claude","windows":[{"kind":"5h","used":1}]}]"#,
    );
    let agents: Vec<Provider> = read.iter().map(|limits| limits.provider).collect();
    assert_eq!(agents, [Provider::Claude, Provider::Codex]);
}

#[test]
fn limits_that_cannot_be_held_are_unreadable() {
    for window in [
        r#"{"kind":"5h","used":1,"resets":9223372036854775807}"#,
        r#"{"kind":"5h"}"#,
        r#"{"kind":"5h","used":"much"}"#,
    ] {
        let line = format!(r#"{{"limits":[{{"provider":"claude","windows":[{window}]}}]}}"#);
        let read = Message::from_line(&line);
        assert!(
            matches!(read, Err(MessageError::Unreadable(_))),
            "{window}: {read:?}"
        );
    }
}

#[test]
fn the_longest_common_window_tells_whether_two_accounts_are_one() {
    use LimitKind::*;
    let model = |name: &str| SevenDayModel(name.to_string());
    let resetting = |windows: &[(LimitKind, Option<i64>)]| {
        let windows = windows.iter().map(|(kind, seconds)| {
            let resets = seconds.map(|seconds| at(NOW_MILLIS) + TimeDelta::seconds(seconds));
            window(kind.clone(), 1.0, resets)
        });
        claude(windows.collect())
    };
    for (one, other, same) in [
        (vec![(SevenDay, Some(0))], vec![(SevenDay, Some(120))], true),
        (
            vec![(SevenDay, Some(0))],
            vec![(SevenDay, Some(121))],
            false,
        ),
        (
            vec![(FiveHour, Some(0)), (SevenDay, Some(0))],
            vec![(FiveHour, Some(0)), (SevenDay, Some(9_000))],
            false,
        ),
        (
            vec![(FiveHour, Some(0)), (SevenDay, Some(0))],
            vec![(FiveHour, Some(9_000)), (SevenDay, Some(0))],
            true,
        ),
        (
            vec![(SevenDay, Some(0)), (Month, Some(0))],
            vec![(Month, Some(9_000)), (SevenDay, Some(0))],
            false,
        ),
        (
            vec![(FiveHour, Some(0)), (SevenDay, None)],
            vec![(FiveHour, Some(0)), (SevenDay, Some(0))],
            true,
        ),
        (
            vec![(SevenDay, Some(0)), (model("Fable"), Some(0))],
            vec![(SevenDay, Some(0)), (model("Fable"), Some(9_000))],
            true,
        ),
        (
            vec![(FiveHour, Some(0)), (model("Fable"), Some(0))],
            vec![(FiveHour, Some(0)), (model("Fable"), Some(9_000))],
            false,
        ),
        (vec![(FiveHour, Some(0))], vec![(SevenDay, Some(0))], false),
        (
            vec![(model("Fable"), Some(0))],
            vec![(model("Opus"), Some(0))],
            false,
        ),
        (vec![(FiveHour, None)], vec![(FiveHour, None)], false),
        (vec![], vec![], false),
    ] {
        let accounts = [&one, &other].map(|windows| Account::of_limits(&resetting(windows)));
        assert_eq!(accounts[0].is_same(&accounts[1]), same, "{one:?} {other:?}");
        assert_eq!(accounts[1].is_same(&accounts[0]), same, "{other:?} {one:?}");
    }
}

#[test]
fn different_agents_never_share_an_account() {
    let windows = vec![window(LimitKind::SevenDay, 1.0, Some(at(NOW_MILLIS)))];
    let codex = MachineLimits {
        provider: Provider::Codex,
        windows: windows.clone(),
    };
    let claude = Account::of_limits(&claude(windows));
    assert!(!claude.is_same(&Account::of_limits(&codex)));
}

#[test]
fn two_unused_readings_of_one_agent_are_one_account() {
    use LimitKind::{FiveHour, SevenDay};
    let hours = |hours| Some(at(NOW_MILLIS) + TimeDelta::hours(hours));
    let unused = [
        window(FiveHour, 0.0, None),
        window(SevenDay, 0.0, hours(168)),
    ];
    let unused_later = [
        window(FiveHour, 0.0, None),
        window(SevenDay, 0.0, hours(170)),
    ];
    let never_started = [window(SevenDay, 0.0, None)];
    let partly_used = [
        window(FiveHour, 0.5, None),
        window(SevenDay, 0.0, hours(170)),
    ];
    for (one, other, same) in [
        (unused.to_vec(), unused_later.to_vec(), true),
        (unused.to_vec(), never_started.to_vec(), true),
        (never_started.to_vec(), never_started.to_vec(), true),
        (unused.to_vec(), partly_used.to_vec(), false),
        (unused_later.to_vec(), partly_used.to_vec(), true),
        (never_started.to_vec(), Vec::new(), false),
    ] {
        let shown_here = LimitGroup::new(Provider::Claude, bars_of(&one));
        let told = Account::of_limits(&claude(other.clone()));
        assert_eq!(
            Account::of_group(&shown_here).is_same(&told),
            same,
            "{one:?} {other:?}"
        );
        let both_told = Account::of_limits(&claude(one.clone()));
        assert_eq!(told.is_same(&both_told), same, "{other:?} {one:?}");
    }
}

fn bars_of(windows: &[LimitWindow]) -> Vec<LimitBar> {
    let bar = |window: &LimitWindow| LimitBar {
        kind: window.kind.clone(),
        remaining_percent: 100.0 - window.used_percent,
        time_left_percent: 100.0,
        verdict: PaceVerdict::OnTrack,
        resets_at: window.resets_at,
    };
    windows.iter().map(bar).collect()
}
