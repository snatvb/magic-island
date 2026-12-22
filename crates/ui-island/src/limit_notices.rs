use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::limit_alerts::{AlertWatch, LimitAlert};
use magic_island_island::{LimitBar, LimitGroup};
use magic_island_motion::Side;
use magic_island_motion::notice::{NoticeFrame, NoticeGate, NoticeMotion, NoticeTick};
use magic_island_settings::LimitAlerts;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::hover_driver::{FRAME_EVERY, HoverDriver, POLL_FAR};
use crate::placement::Placed;
use crate::{IslandWindow, agent_look};
use magic_island_ui_kit::limit_text::{format_reset, left_label, limit_label};
use magic_island_ui_kit::platform::window_shown;

const DEMO_FIRST: Duration = Duration::from_secs(2);
const DEMO_EVERY: Duration = Duration::from_secs(10);
const DEMO_REMAINING: f64 = 23.0;
const DEMO_THRESHOLD: u8 = 25;
const DEMO_TIME_LEFT: f64 = 30.0;
const DEMO_RESETS_IN_HOURS: i64 = 2 * 24 + 4;

#[derive(Clone, Debug, PartialEq)]
pub struct LimitNotice {
    pub provider: Provider,
    pub title: String,
    pub detail: String,
}

pub fn limit_notice(alert: &LimitAlert, agent_name: &str, now: DateTime<Utc>) -> LimitNotice {
    let left = left_label(&alert.bar);
    let detail = match reset_part(&alert.bar, now) {
        Some(reset) => format!("{left} · {reset}"),
        None => left,
    };
    LimitNotice {
        provider: alert.provider,
        title: format!("{agent_name} · {}", limit_label(&alert.bar.kind)),
        detail,
    }
}

fn reset_part(bar: &LimitBar, now: DateTime<Utc>) -> Option<String> {
    let resets_at = bar.resets_at?;
    if resets_at <= now {
        return Some("resets now".to_string());
    }
    Some(format!("resets in {}", format_reset(resets_at - now)))
}

pub fn notice_gate(side: Side, expansion: f32, island_shown: bool) -> NoticeGate {
    let expanding = side == Side::Expanded || expansion > 0.0;
    if expanding || !island_shown {
        return NoticeGate::Busy;
    }
    NoticeGate::Free
}

pub fn next_interval(tick: NoticeTick) -> Option<Duration> {
    match tick {
        NoticeTick::Animating => Some(FRAME_EVERY),
        NoticeTick::Waiting => Some(POLL_FAR),
        NoticeTick::Idle => None,
    }
}

pub struct NoticeHost {
    pub island: slint::Weak<IslandWindow>,
    pub side: Box<dyn Fn() -> Side>,
    pub island_shown: Box<dyn Fn() -> bool>,
    pub clock: Box<dyn Fn() -> Instant>,
}

impl NoticeHost {
    pub fn live(
        island: &IslandWindow,
        driver: Rc<HoverDriver>,
        user_hidden: Rc<Cell<bool>>,
        placed: Rc<Cell<Option<Placed>>>,
    ) -> Self {
        NoticeHost {
            island: island.as_weak(),
            side: Box::new(move || driver.side()),
            island_shown: Box::new(move || island_shown(&user_hidden, &placed)),
            clock: Box::new(Instant::now),
        }
    }
}

fn island_shown(user_hidden: &Cell<bool>, placed: &Cell<Option<Placed>>) -> bool {
    let Some(placed) = placed.get() else {
        return false;
    };
    !user_hidden.get() && window_shown(placed.handle)
}

pub struct LimitNotices {
    host: NoticeHost,
    watch: RefCell<AlertWatch>,
    motion: RefCell<NoticeMotion<LimitNotice>>,
    timer: Timer,
    demo_timer: Timer,
}

impl LimitNotices {
    pub fn start(host: NoticeHost) -> Rc<Self> {
        Rc::new_cyclic(|notices: &Weak<Self>| {
            let timer = Timer::default();
            let frame_notices = notices.clone();
            timer.start(TimerMode::Repeated, FRAME_EVERY, move || {
                if let Some(notices) = frame_notices.upgrade() {
                    notices.frame();
                }
            });
            timer.stop();
            LimitNotices {
                host,
                watch: RefCell::new(AlertWatch::default()),
                motion: RefCell::new(NoticeMotion::new()),
                timer,
                demo_timer: Timer::default(),
            }
        })
    }

    pub fn snapshot_arrived(
        &self,
        groups: &[LimitGroup],
        alerts: &LimitAlerts,
        now: DateTime<Utc>,
    ) {
        let crossed = self.watch.borrow_mut().observe(groups, alerts);
        for alert in &crossed {
            self.announce(alert, now);
        }
    }

    pub fn demo(&self, now: DateTime<Utc>) {
        self.announce(&demo_alert(now), now);
    }

    fn announce(&self, alert: &LimitAlert, now: DateTime<Utc>) {
        let Some(island) = self.host.island.upgrade() else {
            return;
        };
        let agent_name = agent_look::shown_name(&island, alert.provider);
        self.push(limit_notice(alert, &agent_name, now));
    }

    pub fn start_demo(self: &Rc<Self>) {
        let notices = Rc::downgrade(self);
        self.demo_timer
            .start(TimerMode::Repeated, DEMO_FIRST, move || {
                if let Some(notices) = notices.upgrade() {
                    notices.demo(Utc::now());
                    notices.demo_timer.set_interval(DEMO_EVERY);
                }
            });
    }

    fn push(&self, notice: LimitNotice) {
        self.motion.borrow_mut().push(notice);
        if !self.timer.running() {
            self.timer.set_interval(FRAME_EVERY);
            self.timer.restart();
        }
    }

    fn frame(&self) {
        let Some(island) = self.host.island.upgrade() else {
            self.timer.stop();
            return;
        };
        let shown = (self.host.island_shown)();
        if !shown {
            self.motion.borrow_mut().clear();
            island.set_notice_presence(0.0);
            self.timer.stop();
            return;
        }
        let gate = notice_gate((self.host.side)(), island.get_expansion(), shown);
        let mut motion = self.motion.borrow_mut();
        let frame = motion.advance((self.host.clock)(), gate);
        show_frame(&island, &frame);
        match next_interval(frame.tick) {
            Some(interval) if interval != self.timer.interval() => {
                self.timer.set_interval(interval);
            }
            Some(_) => {}
            None => self.timer.stop(),
        }
    }
}

fn show_frame(island: &IslandWindow, frame: &NoticeFrame<'_, LimitNotice>) {
    if frame.started
        && let Some(notice) = frame.shown
    {
        island.set_notice_provider(notice.provider.key().into());
        island.set_notice_title(notice.title.as_str().into());
        island.set_notice_detail(notice.detail.as_str().into());
    }
    let presence = match frame.tick {
        NoticeTick::Idle => 0.0,
        NoticeTick::Animating | NoticeTick::Waiting => frame.presence,
    };
    island.set_notice_presence(presence);
}

fn demo_alert(now: DateTime<Utc>) -> LimitAlert {
    LimitAlert {
        provider: Provider::Claude,
        bar: LimitBar {
            kind: LimitKind::SevenDay,
            remaining_percent: DEMO_REMAINING,
            time_left_percent: DEMO_TIME_LEFT,
            verdict: PaceVerdict::OnTrack,
            resets_at: Some(now + TimeDelta::hours(DEMO_RESETS_IN_HOURS)),
        },
        threshold: DEMO_THRESHOLD,
    }
}

#[cfg(test)]
mod tests;
