use super::*;

pub(crate) fn month_sessions() -> Vec<Session> {
    let mut old = Session::new(Provider::Claude, "old".to_string());
    let mut old_log = SessionLog::default();
    push(
        &mut old,
        &mut old_log,
        [
            ClaudeRecord::Prompt {
                at: utc("2026-11-24T09:59:00Z"),
            },
            assistant(
                utc("2026-11-24T10:00:00Z"),
                "msg_old",
                OPUS,
                true,
                dollars(2),
            ),
        ],
    );
    let mut recent = Session::new(Provider::OpenCode, "recent".to_string());
    let mut recent_log = SessionLog::default();
    push(
        &mut recent,
        &mut recent_log,
        [
            ClaudeRecord::Prompt {
                at: utc("2026-12-01T09:59:00Z"),
            },
            assistant(
                utc("2026-12-01T10:00:00Z"),
                "msg_recent",
                "claude-sonnet-5-5",
                true,
                dollars(1),
            ),
        ],
    );
    let mut open_today = Session::new(Provider::Claude, "today".to_string());
    let mut open_today_log = SessionLog::default();
    push(
        &mut open_today,
        &mut open_today_log,
        [
            ClaudeRecord::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant(
                utc("2026-12-02T10:00:00Z"),
                "msg_today",
                OPUS,
                true,
                dollars(1),
            ),
        ],
    );
    vec![old, recent, open_today]
}
