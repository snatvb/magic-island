use chrono::TimeDelta;

use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_island::usage::{
    CostByType, ModelUsage, ProviderUsage, TokenTotals, TypeSplit, UsageParts, UsagePoint,
};

use crate::fixtures::{NOW_MILLIS, at};
use crate::{MAX_LINE_BYTES, Message, MessageError};

const SIXTH_AGENT: Provider = Provider::Antigravity;

fn read(usage: &str) -> Result<Message, MessageError> {
    Message::from_line(&format!(r#"{{"usage":{usage}}}"#))
}

fn read_parts(usage: &str) -> UsageParts {
    match read(usage) {
        Ok(Message::Usage(parts)) => *parts,
        other => panic!("not a usage report: {other:?}"),
    }
}

fn sent(parts: &UsageParts) -> String {
    Message::Usage(Box::new(parts.clone())).to_line().unwrap()
}

fn full_split() -> TypeSplit {
    TypeSplit {
        cost: CostByType {
            input: 1.5,
            output: 2.5,
            cache_write: 3.5,
            cache_read: 4.5,
            agent_reported: 5.5,
        },
        tokens: TokenTotals {
            input: 1,
            output: 2,
            cache_write: 3,
            cache_read: 4,
        },
    }
}

fn small_parts() -> UsageParts {
    let point = |hours: i64, providers| {
        let start = at(NOW_MILLIS) + TimeDelta::hours(hours);
        UsagePoint {
            start,
            start_local: (start + TimeDelta::hours(3)).naive_utc(),
            providers,
        }
    };
    UsageParts {
        period: UsagePeriod::Hours24,
        complete: false,
        points: vec![
            point(0, None),
            point(1, Some(Vec::new())),
            point(
                2,
                Some(vec![ProviderUsage {
                    provider: Provider::Claude,
                    usd: 17.5,
                    processed_tokens: u64::MAX,
                    split: full_split(),
                }]),
            ),
        ],
        models: vec![ModelUsage {
            label: "Free".to_string(),
            provider: Provider::Grok,
            usd: 0.0,
            processed_tokens: 7,
            split: TypeSplit::default(),
        }],
        cache_savings_usd: -0.25,
    }
}

#[test]
fn a_report_travels_as_its_parts_without_zeros() {
    let expected = concat!(
        r#"{"usage":{"period":"24h","complete":false,"savings":-0.25,"points":["#,
        r#"{"start":1790000000123,"local":"2026-09-21T17:13:20.123"},"#,
        r#"{"start":1790003600123,"local":"2026-09-21T18:13:20.123","agents":[]},"#,
        r#"{"start":1790007200123,"local":"2026-09-21T19:13:20.123","agents":["#,
        r#"{"provider":"claude","usd":17.5,"tokens":18446744073709551615,"#,
        r#""cost":{"input":1.5,"output":2.5,"cache_write":3.5,"cache_read":4.5,"reported":5.5},"#,
        r#""split":{"input":1,"output":2,"cache_write":3,"cache_read":4}}]}],"#,
        r#""models":[{"label":"Free","provider":"grok","tokens":7}]}}"#,
    );
    let line = sent(&small_parts());
    assert_eq!(line.trim_end(), expected);
    let read = Message::from_line(&line).unwrap();
    assert_eq!(read, Message::Usage(Box::new(small_parts())));
}

#[test]
fn a_wish_names_its_period() {
    for (period, word) in [
        (UsagePeriod::Hours24, "24h"),
        (UsagePeriod::Days7, "7d"),
        (UsagePeriod::Days30, "30d"),
    ] {
        let line = Message::UsageWanted(period).to_line().unwrap();
        assert_eq!(
            line.trim_end(),
            format!(r#"{{"usage_wanted":{{"period":"{word}"}}}}"#)
        );
        assert_eq!(
            Message::from_line(&line).unwrap(),
            Message::UsageWanted(period)
        );
    }
    let unknown = Message::from_line(r#"{"usage_wanted":{"period":"1y"}}"#);
    assert!(matches!(unknown, Err(MessageError::Unreadable(_))));
}

#[test]
fn unknown_agents_are_dropped_from_points_and_models() {
    let parts = read_parts(
        r#"{"period":"7d","complete":true,"new_field":1,"points":[{"start":0,"local":"1970-01-01T00:00:00","agents":[{"provider":"martian","usd":1},{"provider":"codex","usd":2}]}],"models":[{"label":"A","provider":"martian"},{"label":"B","provider":"codex"}]}"#,
    );
    let agents: Vec<Provider> = parts.points[0]
        .providers
        .iter()
        .flatten()
        .map(|used| used.provider)
        .collect();
    assert_eq!(agents, [Provider::Codex]);
    let labels: Vec<&str> = parts.models.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(labels, ["B"]);
}

#[test]
fn a_broken_report_is_an_error() {
    let report = |period: &str, start: &str, local: &str, used: &str| {
        format!(
            r#"{{"period":"{period}","complete":true,"points":[{{"start":{start},"local":"{local}","agents":[{{"provider":"codex",{used}}}]}}]}}"#
        )
    };
    let (day, fine) = ("2026-12-02T00:00:00", r#""usd":1"#);
    for used in [fine, r#""usd":-0.01,"cost":{"output":-0.01}"#] {
        assert!(read(&report("7d", "0", day, used)).is_ok(), "{used}");
    }
    for broken in [
        report("today", "0", day, fine),
        report("7d", "9223372036854775807", day, fine),
        report("7d", "0", "yesterday", fine),
        report("7d", "0", day, r#""usd":"much""#),
        report("7d", "0", day, r#""tokens":18446744073709551616"#),
        report("7d", "0", day, r#""split":{"input":18446744073709551616}"#),
        report("7d", "0", day, r#""tokens":-1"#),
    ] {
        let read = read(&broken);
        assert!(
            matches!(read, Err(MessageError::Unreadable(_))),
            "{broken}: {read:?}"
        );
    }
}

#[test]
fn thirty_days_of_six_agents_and_forty_models_fit_into_a_line() {
    let usd = 1_234.567_890_123_456_7;
    let tokens = 123_456_789_012;
    let split = TypeSplit {
        cost: CostByType {
            input: usd,
            output: usd,
            cache_write: usd,
            cache_read: usd,
            agent_reported: usd,
        },
        tokens: TokenTotals {
            input: tokens,
            output: tokens,
            cache_write: tokens,
            cache_read: tokens,
        },
    };
    let days = (0..30).map(|day| {
        let start = at(NOW_MILLIS) + TimeDelta::days(day);
        let agents = Provider::ALL.into_iter().chain([SIXTH_AGENT]);
        let used = agents.map(|provider| ProviderUsage {
            provider,
            usd,
            processed_tokens: tokens,
            split,
        });
        UsagePoint {
            start,
            start_local: start.naive_utc(),
            providers: Some(used.collect()),
        }
    });
    let models = (0..40).map(|number| ModelUsage {
        label: format!("A model with a rather long name {number:02}"),
        provider: Provider::OpenCode,
        usd,
        processed_tokens: tokens,
        split,
    });
    let line = sent(&UsageParts {
        period: UsagePeriod::Days30,
        complete: true,
        points: days.collect(),
        models: models.collect(),
        cache_savings_usd: usd,
    });
    assert!(line.len() < MAX_LINE_BYTES / 3, "{}", line.len());
}
