use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::motion::SETTLE;
use crate::spring::SpringValue;

pub const NOTICE_HOLD: Duration = Duration::from_secs(3);
pub const NOTICE_QUEUE: usize = 8;

const HIDDEN: f32 = 0.0;
const PRESENT: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeGate {
    Free,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTick {
    Animating,
    Waiting,
    Idle,
}

pub struct NoticeFrame<'a, T> {
    pub presence: f32,
    pub shown: Option<&'a T>,
    pub started: bool,
    pub tick: NoticeTick,
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Opening { hold_end: Instant },
    Holding { hold_end: Instant },
    Closing,
}

pub struct NoticeMotion<T> {
    queue: VecDeque<T>,
    shown: Option<T>,
    phase: Phase,
    spring: SpringValue,
}

impl<T: PartialEq> Default for NoticeMotion<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: PartialEq> NoticeMotion<T> {
    pub fn new() -> Self {
        NoticeMotion {
            queue: VecDeque::new(),
            shown: None,
            phase: Phase::Idle,
            spring: SpringValue::new(HIDDEN),
        }
    }

    pub fn push(&mut self, notice: T) {
        if self.shown.as_ref() == Some(&notice) || self.queue.contains(&notice) {
            return;
        }
        self.queue.push_back(notice);
        if self.queue.len() > NOTICE_QUEUE {
            self.queue.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.shown = None;
        self.phase = Phase::Idle;
        self.spring = SpringValue::new(HIDDEN);
    }

    pub fn advance(&mut self, now: Instant, gate: NoticeGate) -> NoticeFrame<'_, T> {
        if gate == NoticeGate::Busy {
            self.close_early(now);
        }
        self.finish_due_phases(now);
        let started = gate == NoticeGate::Free && self.start_next(now);
        NoticeFrame {
            presence: self.spring.advance(now),
            shown: self.shown.as_ref(),
            started,
            tick: self.tick(),
        }
    }

    fn close_early(&mut self, now: Instant) {
        if let Phase::Opening { .. } | Phase::Holding { .. } = self.phase {
            self.begin_closing(now);
        }
    }

    fn begin_closing(&mut self, at: Instant) {
        self.spring.retarget(HIDDEN, at);
        self.phase = Phase::Closing;
    }

    fn finish_due_phases(&mut self, now: Instant) {
        self.spring.advance(now);
        if let Phase::Opening { hold_end } = self.phase
            && self.spring.is_settled()
        {
            self.phase = Phase::Holding { hold_end };
        }
        if let Phase::Holding { hold_end } = self.phase
            && now >= hold_end
        {
            self.begin_closing(hold_end);
            self.spring.advance(now);
        }
        if let Phase::Closing = self.phase
            && self.spring.is_settled()
        {
            self.phase = Phase::Idle;
            self.shown = None;
        }
    }

    fn start_next(&mut self, now: Instant) -> bool {
        if !matches!(self.phase, Phase::Idle) {
            return false;
        }
        let Some(next) = self.queue.pop_front() else {
            return false;
        };
        self.shown = Some(next);
        self.spring.retarget(PRESENT, now);
        self.phase = Phase::Opening {
            hold_end: now + SETTLE + NOTICE_HOLD,
        };
        true
    }

    fn tick(&self) -> NoticeTick {
        match self.phase {
            Phase::Opening { .. } | Phase::Closing => NoticeTick::Animating,
            Phase::Holding { .. } => NoticeTick::Waiting,
            Phase::Idle if self.queue.is_empty() => NoticeTick::Idle,
            Phase::Idle => NoticeTick::Waiting,
        }
    }
}

#[cfg(test)]
mod tests;
