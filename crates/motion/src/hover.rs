use std::time::{Duration, Instant};

use crate::Side;
use crate::{SETTLE, spring_progress};

pub const ENTER_DELAY: Duration = Duration::from_millis(300);
pub const LEAVE_DELAY: Duration = Duration::from_millis(150);

pub struct HoverMotion {
    expansion: f32,
    side: Side,
    decision: Side,
    wish: Option<(Side, Instant)>,
    animation: Option<Animation>,
}

#[derive(Clone, Copy)]
struct Animation {
    from: f32,
    to: f32,
    start: Instant,
    toward: Side,
}

impl HoverMotion {
    pub fn new(side: Side) -> Self {
        HoverMotion {
            expansion: resting_expansion(side),
            side,
            decision: side,
            wish: None,
            animation: None,
        }
    }

    pub fn pointer(&mut self, inside: bool, ctrl: bool, now: Instant) {
        let wish = if inside && !ctrl {
            Side::Expanded
        } else {
            Side::Collapsed
        };
        let delay = match wish {
            Side::Expanded => ENTER_DELAY,
            Side::Collapsed => LEAVE_DELAY,
        };
        self.wish = Some((wish, now + delay));
    }

    pub fn advance(&mut self, now: Instant) -> f32 {
        self.promote_due_wish(now);
        self.run_animation(now);
        self.start_due_animation(now);
        self.expansion
    }

    pub fn expansion(&self) -> f32 {
        self.expansion
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn is_settled(&self) -> bool {
        self.wish.is_none() && self.animation.is_none()
    }

    fn promote_due_wish(&mut self, now: Instant) {
        if let Some((wish, due)) = self.wish
            && now >= due
        {
            self.decision = wish;
            self.wish = None;
        }
    }

    fn run_animation(&mut self, now: Instant) {
        let Some(animation) = self.animation else {
            return;
        };
        let elapsed = now.saturating_duration_since(animation.start);
        if elapsed >= SETTLE {
            self.expansion = animation.to;
            self.animation = None;
            return;
        }
        self.expansion = animation.from
            + (animation.to - animation.from) * spring_progress(elapsed, animation.toward);
    }

    fn start_due_animation(&mut self, now: Instant) {
        if self.animation.is_some() || self.decision == self.side {
            return;
        }
        self.animation = Some(Animation {
            from: self.expansion,
            to: resting_expansion(self.decision),
            start: now,
            toward: self.decision,
        });
        self.side = self.decision;
    }
}

fn resting_expansion(side: Side) -> f32 {
    match side {
        Side::Expanded => 1.0,
        Side::Collapsed => 0.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapsedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn pointer_inside(
    window_origin: (i32, i32),
    collapsed: CollapsedRect,
    scale: f64,
    cursor: (i32, i32),
) -> bool {
    let left = window_origin.0 as f64 + collapsed.x as f64 * scale;
    let top = window_origin.1 as f64 + collapsed.y as f64 * scale;
    let right = left + collapsed.width as f64 * scale;
    let bottom = top + collapsed.height as f64 * scale;
    let x = f64::from(cursor.0);
    let y = f64::from(cursor.1);
    left <= x && x < right && top <= y && y < bottom
}

#[cfg(test)]
mod tests;
