use std::sync::{Arc, Mutex};

use super::*;

const USAGE: &str = r#"{"billingCycleStart":"1795966470874","billingCycleEnd":"1798558470874","planUsage":{"autoPercentUsed":16,"apiPercentUsed":73.4,"totalPercentUsed":24}}"#;
const EXCHANGED: &str = r#"{"accessToken":"token","refreshToken":"unused"}"#;

fn now() -> DateTime<Utc> {
    DateTime::from_timestamp_millis(1797956910000).expect("a valid instant")
}

#[derive(Clone, Default)]
struct Server {
    key: Arc<Mutex<Option<String>>>,
    replies: Arc<Mutex<Vec<(u16, &'static str)>>>,
    calls: Arc<Mutex<Vec<(String, String)>>>,
}

impl Server {
    fn pools(&self) -> CursorPools {
        let key = self.key.clone();
        let server = self.clone();
        CursorPools::new(
            move || key.lock().unwrap().clone(),
            move |request| server.answer(request),
        )
    }

    fn answer(&self, request: &ApiRequest<'_>) -> Result<ApiReply, String> {
        let bearer = request.headers[0].1.to_string();
        let path = request.url.rsplit('/').next().unwrap_or_default();
        self.calls.lock().unwrap().push((path.to_string(), bearer));
        let mut replies = self.replies.lock().unwrap();
        if replies.is_empty() {
            return Err("offline".to_string());
        }
        let (status, body) = replies.remove(0);
        Ok(ApiReply {
            status,
            body: body.as_bytes().to_vec(),
        })
    }

    fn set_key(&self, key: Option<&str>) {
        *self.key.lock().unwrap() = key.map(str::to_string);
    }

    fn will_answer(&self, replies: &[(u16, &'static str)]) {
        *self.replies.lock().unwrap() = replies.to_vec();
    }

    fn take_calls(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

fn exchange(key: &str) -> (String, String) {
    ("exchange_user_api_key".to_string(), format!("Bearer {key}"))
}

fn usage() -> (String, String) {
    (
        "GetCurrentPeriodUsage".to_string(),
        "Bearer token".to_string(),
    )
}

fn shown(answer: &KeyedAnswer) -> String {
    match answer {
        KeyedAnswer::NoKey => "no key".to_string(),
        KeyedAnswer::NotSplit => "not split".to_string(),
        KeyedAnswer::Failed(error) => error.to_string(),
        KeyedAnswer::Windows(windows) => windows
            .iter()
            .map(|window| format!("{:?} {}", window.kind, window.used_percent))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

#[test]
fn both_pools_become_month_windows_of_the_real_cycle() {
    let KeyedAnswer::Windows(windows) = pools_answer(USAGE.as_bytes()) else {
        panic!("the answer has two pools");
    };
    let reset = DateTime::from_timestamp_millis(1798558470874);
    let expected = [("cursor", 16.0), ("other", 73.4)].map(|(pool, used_percent)| LimitWindow {
        kind: LimitKind::MonthPool(pool.to_string()),
        used_percent,
        window_minutes: 43200,
        resets_at: reset,
    });
    assert_eq!(windows, expected);
}

#[test]
fn an_answer_without_a_pool_never_shows_it_as_unused() {
    let changed = "Cursor's usage answer has changed.";
    let rows = [
        (
            r#"{"billingCycleEnd":"1","planUsage":{"autoPercentUsed":2,"totalPercentUsed":2}}"#,
            "not split",
        ),
        (r#"{"billingCycleEnd":"1"}"#, "not split"),
        (
            r#"{"planUsage":{"apiPercentUsed":5}}"#,
            r#"MonthPool("other") 5"#,
        ),
        (
            r#"{"planUsage":{"autoPercentUsed":130,"apiPercentUsed":-1}}"#,
            r#"MonthPool("cursor") 100, MonthPool("other") 0"#,
        ),
        (r#"{"planUsage":{"totalPercentUsed":24}}"#, changed),
        (
            r#"{"planUsage":{"autoPercentUsed":"16","apiPercentUsed":"73"}}"#,
            changed,
        ),
        ("{}", changed),
        ("<html>", changed),
    ];
    for (body, expected) in rows {
        assert_eq!(shown(&pools_answer(body.as_bytes())), expected, "{body}");
    }
}

#[test]
fn a_cycle_that_makes_no_sense_falls_back_to_thirty_days() {
    let rows = [
        (
            r#""billingCycleStart":0,"billingCycleEnd":2678400000"#,
            43200,
        ),
        (
            r#""billingCycleStart":"86400000","billingCycleEnd":"2764800000""#,
            44640,
        ),
        (r#""billingCycleStart":5000,"billingCycleEnd":4000"#, 43200),
    ];
    for (cycle, minutes) in rows {
        let body = format!(r#"{{{cycle},"planUsage":{{"autoPercentUsed":1,"apiPercentUsed":1}}}}"#);
        let KeyedAnswer::Windows(windows) = pools_answer(body.as_bytes()) else {
            panic!("{body}");
        };
        assert_eq!(windows[0].window_minutes, minutes, "{body}");
    }
}

#[test]
fn nothing_is_asked_without_a_key() {
    let server = Server::default();
    assert_eq!(shown(&server.pools().read(now())), "no key");
    assert_eq!(server.take_calls(), []);
}

#[test]
fn the_key_is_exchanged_once_per_token_life() {
    let server = Server::default();
    let pools = server.pools();
    server.set_key(Some("key"));
    server.will_answer(&[(200, EXCHANGED), (200, USAGE), (200, USAGE)]);
    pools.read(now());
    pools.read(now() + TOKEN_KEPT - TimeDelta::seconds(1));
    assert_eq!(server.take_calls(), [exchange("key"), usage(), usage()]);

    server.will_answer(&[(200, EXCHANGED), (200, USAGE)]);
    pools.read(now() + TOKEN_KEPT);
    assert_eq!(server.take_calls(), [exchange("key"), usage()]);
}

#[test]
fn a_token_the_server_forgot_is_renewed_in_the_same_read() {
    let server = Server::default();
    let pools = server.pools();
    server.set_key(Some("key"));
    server.will_answer(&[(200, EXCHANGED), (401, ""), (200, EXCHANGED), (200, USAGE)]);
    let answer = pools.read(now());
    assert!(matches!(answer, KeyedAnswer::Windows(_)), "{answer:?}");
}

#[test]
fn a_rejected_key_is_not_sent_again_until_it_is_replaced() {
    let server = Server::default();
    let pools = server.pools();
    server.set_key(Some("old"));
    server.will_answer(&[(401, "")]);
    for _ in 0..2 {
        assert_eq!(
            shown(&pools.read(now())),
            "Cursor API key was rejected. Add a new one."
        );
    }
    assert_eq!(server.take_calls(), [exchange("old")]);

    server.set_key(Some("new"));
    server.will_answer(&[(200, EXCHANGED), (200, USAGE)]);
    pools.read(now());
    assert_eq!(server.take_calls(), [exchange("new"), usage()]);
}

#[test]
fn a_server_failure_is_named_without_the_key_and_retried() {
    let server = Server::default();
    let pools = server.pools();
    server.set_key(Some("s3cr3t"));
    for (replies, reason) in [
        (&[][..], "Cursor did not answer: offline"),
        (&[(503, "")][..], "Cursor answered HTTP 503."),
        (&[(200, "{}")][..], "Cursor's usage answer has changed."),
        (
            &[(200, EXCHANGED), (404, "")][..],
            "Cursor answered HTTP 404.",
        ),
    ] {
        server.will_answer(replies);
        assert_eq!(shown(&pools.read(now())), reason);
    }
}
