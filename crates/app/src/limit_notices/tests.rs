use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::island::LimitBar;
use magic_island_core::limit_alerts::LimitAlert;
use magic_island_core::limits::{LimitKind, PaceVerdict};
use magic_island_core::motion::Side;
use magic_island_core::notice::{NoticeGate, NoticeTick};
use magic_island_core::session::Provider;

use super::*;
use crate::offscreen::{now as virtual_now, set_virtual_time};
use crate::test_platform::island_in_bundled_font;

const SETTLED_PRESENCE: f32 = 0.99;
const RUN_FOR: Duration = Duration::from_secs(6);
const HIDE_AFTER: Duration = Duration::from_secs(1);

fn at() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-09T10:00:00Z")
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn alert(kind: LimitKind, remaining_percent: f64, resets_at: Option<DateTime<Utc>>) -> LimitAlert {
    LimitAlert {
        provider: Provider::Claude,
        bar: LimitBar {
            kind,
            remaining_percent,
            time_left_percent: 40.0,
            verdict: PaceVerdict::OnTrack,
            resets_at,
        },
        threshold: 25,
    }
}

#[test]
fn limit_notice_names_the_bar_and_what_is_left() {
    let in_two_days = Some(at() + TimeDelta::hours(52));
    let cases = [
        (
            alert(LimitKind::SevenDay, 23.4, in_two_days),
            "Claude · 7d",
            "23% left · resets in 2d 4h",
        ),
        (
            alert(
                LimitKind::SevenDayModel("opus".to_string()),
                23.4,
                in_two_days,
            ),
            "Claude · Opus 7d",
            "23% left · resets in 2d 4h",
        ),
        (
            alert(LimitKind::FiveHour, 9.6, Some(at() - TimeDelta::minutes(1))),
            "Claude · 5h",
            "10% left · resets now",
        ),
        (
            alert(LimitKind::SevenDay, 23.4, None),
            "Claude · 7d",
            "23% left",
        ),
    ];
    for (alert, title, detail) in cases {
        let notice = limit_notice(&alert, at());
        assert_eq!(notice.provider, Provider::Claude);
        assert_eq!(
            (notice.title.as_str(), notice.detail.as_str()),
            (title, detail)
        );
    }
}

#[test]
fn the_gate_is_busy_while_the_island_opens_or_hides() {
    let cases = [
        (Side::Collapsed, 0.0, true, NoticeGate::Free),
        (Side::Expanded, 1.0, true, NoticeGate::Busy),
        (Side::Expanded, 0.0, true, NoticeGate::Busy),
        (Side::Collapsed, 0.2, true, NoticeGate::Busy),
        (Side::Collapsed, 0.0, false, NoticeGate::Busy),
    ];
    for (side, expansion, shown, expected) in cases {
        assert_eq!(
            notice_gate(side, expansion, shown),
            expected,
            "{side:?} {expansion} {shown}"
        );
    }
}

#[test]
fn next_interval_follows_the_tick() {
    let cases = [
        (NoticeTick::Animating, Some(Duration::from_millis(8))),
        (NoticeTick::Waiting, Some(Duration::from_millis(200))),
        (NoticeTick::Idle, None),
    ];
    for (tick, expected) in cases {
        assert_eq!(next_interval(tick), expected, "{tick:?}");
    }
}

struct Stage {
    island: crate::IslandWindow,
    notices: Rc<LimitNotices>,
    shown: Rc<Cell<bool>>,
    start: Duration,
}

fn stage() -> Stage {
    let island = island_in_bundled_font();
    let start = virtual_now();
    set_virtual_time(start);
    let base = Instant::now();
    let shown = Rc::new(Cell::new(true));
    let host_shown = shown.clone();
    let notices = LimitNotices::start(NoticeHost {
        island: island.as_weak(),
        side: Box::new(|| Side::Collapsed),
        island_shown: Box::new(move || host_shown.get()),
        clock: Box::new(move || base + virtual_now()),
    });
    Stage {
        island,
        notices,
        shown,
        start,
    }
}

impl Stage {
    fn run_until(&self, elapsed: Duration, mut each: impl FnMut(&crate::IslandWindow)) {
        while virtual_now() < self.start + elapsed {
            set_virtual_time(virtual_now() + FRAME_EVERY);
            slint::platform::update_timers_and_animations();
            each(&self.island);
        }
    }

    fn queue_is_empty(&self) -> bool {
        let mut motion = self.notices.motion.borrow_mut();
        let frame = motion.advance(Instant::now(), NoticeGate::Free);
        frame.shown.is_none() && frame.tick == NoticeTick::Idle
    }
}

#[test]
fn a_pushed_notice_springs_open_holds_and_closes_with_the_timer_stopped() {
    let stage = stage();
    stage.notices.demo(at());
    assert!(stage.notices.timer.running());
    let mut peak = 0.0f32;
    stage.run_until(RUN_FOR, |island| {
        peak = peak.max(island.get_notice_presence());
    });
    assert!(peak >= SETTLED_PRESENCE, "peak presence {peak}");
    assert_eq!(stage.island.get_notice_title(), "Claude · 7d");
    assert_eq!(
        stage.island.get_notice_detail(),
        "23% left · resets in 2d 4h"
    );
    assert_eq!(stage.island.get_notice_provider(), "claude");
    assert_eq!(stage.island.get_notice_presence(), 0.0);
    assert!(!stage.notices.timer.running());
}

#[test]
fn hiding_the_island_drops_the_notice_and_the_queue_at_once() {
    let stage = stage();
    stage.notices.demo(at());
    stage
        .notices
        .push(limit_notice(&alert(LimitKind::FiveHour, 40.0, None), at()));
    stage.run_until(HIDE_AFTER, |_| {});
    assert!(stage.island.get_notice_presence() > 0.0);
    stage.shown.set(false);
    stage.run_until(HIDE_AFTER + POLL_FAR + FRAME_EVERY, |_| {});
    assert_eq!(stage.island.get_notice_presence(), 0.0);
    assert!(!stage.notices.timer.running());
    assert!(stage.queue_is_empty());
}
