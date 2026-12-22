use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::LimitBar;
use magic_island_island::limit_alerts::LimitAlert;
use magic_island_motion::notice::{NOTICE_HOLD, NoticeGate, NoticeTick};
use magic_island_motion::{SETTLE, Side};

use super::*;
use crate::test_platform::island_in_bundled_font;
use magic_island_settings::GrokName;
use magic_island_ui_kit::offscreen::{now as virtual_now, set_virtual_time};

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
            alert(LimitKind::FiveHour, 9.6, Some(at())),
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
        let notice = limit_notice(&alert, "Claude", at());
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
    stage.notices.push(limit_notice(
        &alert(LimitKind::FiveHour, 40.0, None),
        "Claude",
        at(),
    ));
    stage.run_until(HIDE_AFTER, |_| {});
    assert!(stage.island.get_notice_presence() > 0.0);
    stage.shown.set(false);
    stage.run_until(HIDE_AFTER + POLL_FAR + FRAME_EVERY, |_| {});
    assert_eq!(stage.island.get_notice_presence(), 0.0);
    assert!(!stage.notices.timer.running());
    assert!(stage.queue_is_empty());
}

fn presences_after_hold(hold_step: Duration) -> Vec<f32> {
    let stage = stage();
    stage.notices.demo(at());
    let hold_over = stage.start + SETTLE + NOTICE_HOLD;
    let end = hold_over + Duration::from_secs(1);
    let mut presences = Vec::new();
    while virtual_now() < end {
        let step = if virtual_now() < hold_over {
            hold_step
        } else {
            FRAME_EVERY
        };
        set_virtual_time(virtual_now() + step);
        slint::platform::update_timers_and_animations();
        if virtual_now() >= hold_over {
            presences.push(stage.island.get_notice_presence());
        }
    }
    presences
}

fn largest_drop(presences: &[f32]) -> f32 {
    presences
        .windows(2)
        .map(|pair| pair[0] - pair[1])
        .fold(f32::MIN, f32::max)
}

#[test]
fn a_late_hold_tick_closes_without_a_jump() {
    let on_time = largest_drop(&presences_after_hold(FRAME_EVERY));
    for jitter_ms in [9u64, 11, 13, 17] {
        let presences = presences_after_hold(Duration::from_millis(jitter_ms));
        let first_closing = presences.iter().copied().find(|presence| *presence < 1.0);
        assert!(
            first_closing.is_some_and(|presence| presence >= 0.9),
            "jitter {jitter_ms} ms: first closing {first_closing:?}"
        );
        let drop = largest_drop(&presences);
        assert!(
            drop <= on_time + 0.02,
            "jitter {jitter_ms} ms: drop {drop} vs on time {on_time}"
        );
    }
}

#[test]
fn a_notice_names_the_agent_the_way_the_island_shows_it() {
    let stage = stage();
    crate::agent_look::apply(&stage.island, GrokName::Cursor);
    let crossed = LimitAlert {
        provider: Provider::Grok,
        ..alert(LimitKind::SevenDay, 23.4, None)
    };
    stage.notices.announce(&crossed, at());
    stage.run_until(HIDE_AFTER, |_| {});
    assert_eq!(stage.island.get_notice_title(), "Cursor · 7d");
}
