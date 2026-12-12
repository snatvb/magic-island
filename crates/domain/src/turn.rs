use chrono::{DateTime, TimeDelta, Utc};

pub const IDLE_TIMEOUT: TimeDelta = TimeDelta::minutes(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnEvent {
    Open(DateTime<Utc>),
    Close(DateTime<Utc>),
    Touch(DateTime<Utc>),
}

impl TurnEvent {
    fn at(&self) -> DateTime<Utc> {
        match self {
            Self::Open(t) | Self::Close(t) | Self::Touch(t) => *t,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TurnState {
    started: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
    held_for: Option<TimeDelta>,
}

impl TurnState {
    pub fn hold(&mut self, quiet_limit: Option<TimeDelta>) {
        self.held_for = quiet_limit;
    }

    pub fn apply(&mut self, event: TurnEvent) {
        let t = event.at();
        let idle_closed = self.started.is_some()
            && self.last.is_some_and(|last| t - last >= IDLE_TIMEOUT)
            && !(self.held_for.is_some() && matches!(event, TurnEvent::Touch(_)));
        match event {
            TurnEvent::Open(_) => {
                if self.started.is_none() || idle_closed {
                    self.started = Some(t);
                }
            }
            TurnEvent::Close(_) => {
                if idle_closed {
                    self.started = None;
                }
                if let Some(started) = self.started
                    && t >= started
                {
                    self.started = None;
                }
            }
            TurnEvent::Touch(_) => {
                if idle_closed {
                    self.started = None;
                }
            }
        }
        self.last = Some(match self.last {
            Some(last) => last.max(t),
            None => t,
        });
    }

    pub fn running_since(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let started = self.started?;
        let last = self.last?;
        let timeout = self.held_for.unwrap_or(IDLE_TIMEOUT);
        (now - last < timeout).then_some(started)
    }

    pub fn last_activity(&self) -> Option<DateTime<Utc>> {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const HOUR: TimeDelta = TimeDelta::minutes(60);

    fn m(mins: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, 10, 0, 0)
            .unwrap()
            .checked_add_signed(TimeDelta::minutes(mins))
            .unwrap()
    }

    fn apply_all(events: impl IntoIterator<Item = TurnEvent>) -> TurnState {
        let mut state = TurnState::default();
        for event in events {
            state.apply(event);
        }
        state
    }

    #[test]
    fn fresh_state_is_not_running() {
        let state = TurnState::default();
        assert_eq!(state.running_since(m(0)), None);
        assert_eq!(state.last_activity(), None);
    }

    #[test]
    fn open_starts_turn() {
        let state = apply_all([TurnEvent::Open(m(0))]);
        assert_eq!(state.running_since(m(1)), Some(m(0)));
    }

    #[test]
    fn close_ends_turn() {
        let state = apply_all([TurnEvent::Open(m(0)), TurnEvent::Close(m(2))]);
        assert_eq!(state.running_since(m(3)), None);
    }

    #[test]
    fn touch_pushes_idle_deadline() {
        let state = apply_all([TurnEvent::Open(m(0)), TurnEvent::Touch(m(5))]);
        assert_eq!(state.running_since(m(14)), Some(m(0)));
    }

    #[test]
    fn exactly_idle_timeout_is_not_running() {
        let state = apply_all([TurnEvent::Open(m(0)), TurnEvent::Touch(m(5))]);
        assert_eq!(state.running_since(m(15)), None);
    }

    #[test]
    fn event_exactly_idle_timeout_after_last_closes_turn() {
        let state = apply_all([TurnEvent::Open(m(0)), TurnEvent::Touch(m(10))]);
        assert_eq!(state.running_since(m(11)), None);
    }

    #[test]
    fn one_second_before_idle_timeout_is_running() {
        let state = apply_all([TurnEvent::Open(m(0))]);
        let now = m(9) + TimeDelta::seconds(59);
        assert_eq!(state.running_since(now), Some(m(0)));
    }

    #[test]
    fn open_while_running_does_not_restart() {
        let state = apply_all([TurnEvent::Open(m(0)), TurnEvent::Open(m(3))]);
        assert_eq!(state.running_since(m(4)), Some(m(0)));
    }

    #[test]
    fn open_after_idle_gap_reopens_turn() {
        let state = apply_all([
            TurnEvent::Open(m(0)),
            TurnEvent::Touch(m(1)),
            TurnEvent::Open(m(20)),
        ]);
        assert_eq!(state.running_since(m(21)), Some(m(20)));
    }

    #[test]
    fn open_after_close_starts_fresh_turn() {
        let state = apply_all([
            TurnEvent::Open(m(0)),
            TurnEvent::Close(m(2)),
            TurnEvent::Open(m(5)),
        ]);
        assert_eq!(state.running_since(m(6)), Some(m(5)));
    }

    #[test]
    fn close_without_open_only_records_activity() {
        let state = apply_all([TurnEvent::Close(m(2))]);
        assert_eq!(state.running_since(m(3)), None);
        assert_eq!(state.last_activity(), Some(m(2)));
    }

    #[test]
    fn close_older_than_opened_turn_is_ignored() {
        let state = apply_all([TurnEvent::Open(m(5)), TurnEvent::Close(m(3))]);
        assert_eq!(state.running_since(m(6)), Some(m(5)));
    }

    #[test]
    fn late_touch_does_not_move_last_activity_back() {
        let state = apply_all([TurnEvent::Open(m(5)), TurnEvent::Touch(m(2))]);
        assert_eq!(state.running_since(m(6)), Some(m(5)));
        assert_eq!(state.last_activity(), Some(m(5)));
    }

    #[test]
    fn touches_without_open_are_not_running() {
        let state = apply_all([TurnEvent::Touch(m(0)), TurnEvent::Touch(m(1))]);
        assert_eq!(state.running_since(m(2)), None);
        assert_eq!(state.last_activity(), Some(m(1)));
    }

    #[test]
    fn touch_after_idle_gap_closes_turn_without_reopening() {
        let state = apply_all([TurnEvent::Open(m(0)), TurnEvent::Touch(m(12))]);
        assert_eq!(state.running_since(m(13)), None);
    }

    #[test]
    fn a_held_turn_stays_running_past_the_idle_timeout() {
        let mut state = TurnState::default();
        state.hold(Some(HOUR));
        state.apply(TurnEvent::Open(m(0)));
        assert_eq!(state.running_since(m(11)), Some(m(0)));
    }

    #[test]
    fn a_held_touch_does_not_close_the_turn() {
        let mut state = TurnState::default();
        state.apply(TurnEvent::Open(m(0)));
        state.hold(Some(HOUR));
        state.apply(TurnEvent::Touch(m(12)));
        assert_eq!(state.running_since(m(13)), Some(m(0)));
    }

    #[test]
    fn a_held_turn_silent_for_its_quiet_limit_is_not_running() {
        let mut turn = TurnState::default();
        turn.hold(Some(HOUR));
        turn.apply(TurnEvent::Open(m(0)));
        assert_eq!(turn.running_since(m(59)), Some(m(0)));
        assert_eq!(turn.running_since(m(60)), None);
    }

    #[test]
    fn a_held_turn_still_closes_on_close() {
        let mut state = TurnState::default();
        state.apply(TurnEvent::Open(m(0)));
        state.hold(Some(HOUR));
        state.apply(TurnEvent::Close(m(2)));
        assert_eq!(state.running_since(m(3)), None);
    }

    #[test]
    fn a_held_open_after_an_idle_gap_reopens_the_turn() {
        let mut state = TurnState::default();
        state.apply(TurnEvent::Open(m(0)));
        state.hold(Some(HOUR));
        state.apply(TurnEvent::Open(m(20)));
        assert_eq!(state.running_since(m(21)), Some(m(20)));
    }

    #[test]
    fn releasing_the_hold_restores_the_idle_rule() {
        let mut state = TurnState::default();
        state.hold(Some(HOUR));
        state.apply(TurnEvent::Open(m(0)));
        state.hold(None);
        assert_eq!(state.running_since(m(9)), Some(m(0)));
        assert_eq!(state.running_since(m(11)), None);
    }

    #[test]
    fn a_held_turn_quiet_past_a_short_limit_runs_again_on_a_touch() {
        let mut state = TurnState::default();
        state.hold(Some(TimeDelta::minutes(5)));
        state.apply(TurnEvent::Open(m(0)));
        let quiet = state.running_since(m(6));
        state.apply(TurnEvent::Touch(m(12)));
        assert_eq!((quiet, state.running_since(m(13))), (None, Some(m(0))));
    }
}
