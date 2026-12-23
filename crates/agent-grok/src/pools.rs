use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_domain::agent::{KeyedAnswer, KeyedLimits};
use magic_island_domain::limits::{LimitKind, LimitWindow, LimitsError};
use serde_json::Value;

const EXCHANGE_URL: &str = "https://api2.cursor.sh/auth/exchange_user_api_key";
const USAGE_URL: &str = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";
const EMPTY_REQUEST: &[u8] = b"{}";
const HTTP_OK: u16 = 200;
const HTTP_UNAUTHORIZED: u16 = 401;
// A token was measured to live one hour.
const TOKEN_KEPT: TimeDelta = TimeDelta::minutes(50);
const LONGEST_CYCLE_MINUTES: u32 = 366 * 24 * 60;
const CURSOR_POOL: &str = "cursor";
const OTHER_POOL: &str = "other";
const KEY_REJECTED: &str = "Cursor API key was rejected. Add a new one.";
const UNKNOWN_ANSWER: &str = "Cursor's usage answer has changed.";

pub struct ApiReply {
    pub status: u16,
    pub body: Vec<u8>,
}

pub struct ApiRequest<'a> {
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: &'a [u8],
}

type ReadKey = Box<dyn Fn() -> Option<String> + Send + Sync>;
type Post = Box<dyn Fn(&ApiRequest<'_>) -> Result<ApiReply, String> + Send + Sync>;

struct Session {
    key: String,
    token: Option<Token>,
    rejected: bool,
}

struct Token {
    text: String,
    received_at: DateTime<Utc>,
}

impl Session {
    fn new(key: String) -> Session {
        Session {
            key,
            token: None,
            rejected: false,
        }
    }
}

pub struct CursorPools {
    read_key: ReadKey,
    post: Post,
    session: Mutex<Option<Session>>,
}

impl CursorPools {
    pub fn new(
        read_key: impl Fn() -> Option<String> + Send + Sync + 'static,
        post: impl Fn(&ApiRequest<'_>) -> Result<ApiReply, String> + Send + Sync + 'static,
    ) -> CursorPools {
        CursorPools {
            read_key: Box::new(read_key),
            post: Box::new(post),
            session: Mutex::new(None),
        }
    }

    fn usage(&self, session: &mut Session, now: DateTime<Utc>) -> Result<Vec<u8>, LimitsError> {
        let reply = self.call(USAGE_URL, &self.token(session, now)?)?;
        if reply.status != HTTP_UNAUTHORIZED {
            return body_of(reply);
        }
        session.token = None;
        body_of(self.call(USAGE_URL, &self.token(session, now)?)?)
    }

    fn token(&self, session: &mut Session, now: DateTime<Utc>) -> Result<String, LimitsError> {
        if let Some(token) = &session.token
            && now - token.received_at < TOKEN_KEPT
        {
            return Ok(token.text.clone());
        }
        let reply = self.call(EXCHANGE_URL, &session.key)?;
        if reply.status == HTTP_UNAUTHORIZED {
            session.rejected = true;
            return Err(LimitsError::reported(KEY_REJECTED));
        }
        let text =
            access_token(&body_of(reply)?).ok_or_else(|| LimitsError::reported(UNKNOWN_ANSWER))?;
        session.token = Some(Token {
            text: text.clone(),
            received_at: now,
        });
        Ok(text)
    }

    fn call(&self, url: &str, bearer: &str) -> Result<ApiReply, LimitsError> {
        let authorization = format!("Bearer {bearer}");
        (self.post)(&ApiRequest {
            url,
            headers: &[
                ("Authorization", &authorization),
                ("Content-Type", "application/json"),
                ("connect-protocol-version", "1"),
                ("x-cursor-client-type", "cli"),
            ],
            body: EMPTY_REQUEST,
        })
        .map_err(|error| LimitsError::reported(format!("Cursor did not answer: {error}")))
    }
}

impl KeyedLimits for CursorPools {
    fn read(&self, now: DateTime<Utc>) -> KeyedAnswer {
        let mut kept = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(key) = (self.read_key)() else {
            *kept = None;
            return KeyedAnswer::NoKey;
        };
        let same_key = kept.take().filter(|session| session.key == key);
        let session = kept.insert(same_key.unwrap_or_else(|| Session::new(key)));
        if session.rejected {
            return KeyedAnswer::Failed(LimitsError::reported(KEY_REJECTED));
        }
        match self.usage(session, now) {
            Ok(body) => pools_answer(&body),
            Err(error) => KeyedAnswer::Failed(error),
        }
    }
}

fn body_of(reply: ApiReply) -> Result<Vec<u8>, LimitsError> {
    match reply.status {
        HTTP_OK => Ok(reply.body),
        status => Err(LimitsError::reported(format!(
            "Cursor answered HTTP {status}."
        ))),
    }
}

fn access_token(body: &[u8]) -> Option<String> {
    let answer: Value = serde_json::from_slice(body).ok()?;
    let token = answer.get("accessToken")?.as_str()?;
    (!token.is_empty()).then(|| token.to_string())
}

pub fn pools_answer(body: &[u8]) -> KeyedAnswer {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    let cycle = Cycle::of(&answer);
    let Some(usage) = answer.get("planUsage").filter(|usage| usage.is_object()) else {
        return match cycle.end_ms {
            Some(_) => KeyedAnswer::NotSplit,
            None => unknown_answer(),
        };
    };
    let percent = |field: &str| usage.get(field).and_then(Value::as_f64);
    match (percent("autoPercentUsed"), percent("apiPercentUsed")) {
        (None, None) => unknown_answer(),
        // The X Subscription has one weekly pool and answers without apiPercentUsed.
        (Some(_), None) => KeyedAnswer::NotSplit,
        (cursor, Some(other)) => KeyedAnswer::Windows(
            [(CURSOR_POOL, cursor), (OTHER_POOL, Some(other))]
                .into_iter()
                .filter_map(|(pool, used)| Some(cycle.window(pool, used?)))
                .collect(),
        ),
    }
}

fn unknown_answer() -> KeyedAnswer {
    KeyedAnswer::Failed(LimitsError::reported(UNKNOWN_ANSWER))
}

struct Cycle {
    start_ms: Option<i64>,
    end_ms: Option<i64>,
}

impl Cycle {
    fn of(answer: &Value) -> Cycle {
        Cycle {
            start_ms: instant_ms(answer.get("billingCycleStart")),
            end_ms: instant_ms(answer.get("billingCycleEnd")),
        }
    }

    fn window(&self, pool: &str, used_percent: f64) -> LimitWindow {
        let kind = LimitKind::MonthPool(pool.to_string());
        LimitWindow {
            window_minutes: self.minutes().unwrap_or(kind.minutes()),
            kind,
            used_percent: used_percent.clamp(0.0, 100.0),
            resets_at: self.end_ms.and_then(DateTime::from_timestamp_millis),
        }
    }

    fn minutes(&self) -> Option<u32> {
        let minutes = self.end_ms?.checked_sub(self.start_ms?)? / 60_000;
        let minutes = u32::try_from(minutes).ok()?;
        (1..=LONGEST_CYCLE_MINUTES)
            .contains(&minutes)
            .then_some(minutes)
    }
}

fn instant_ms(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    let millis = match value.as_str() {
        Some(text) => text.parse().ok()?,
        None => value.as_i64()?,
    };
    (millis > 0).then_some(millis)
}

#[cfg(test)]
mod tests;
