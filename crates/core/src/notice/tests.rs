use super::*;
use crate::motion::{Side, spring_progress};

const MS: Duration = Duration::from_millis(1);

fn opened(t0: Instant, notices: &[&'static str]) -> NoticeMotion<&'static str> {
    let mut motion = NoticeMotion::new();
    for notice in notices {
        motion.push(*notice);
    }
    motion.advance(t0, NoticeGate::Free);
    motion
}

struct Seen {
    presence: f32,
    shown: Option<&'static str>,
    started: bool,
    tick: NoticeTick,
}

fn look(motion: &mut NoticeMotion<&'static str>, now: Instant, gate: NoticeGate) -> Seen {
    let frame = motion.advance(now, gate);
    Seen {
        presence: frame.presence,
        shown: frame.shown.copied(),
        started: frame.started,
        tick: frame.tick,
    }
}

#[test]
fn a_single_notice_opens_holds_and_closes_on_schedule() {
    let t0 = Instant::now();
    let mut motion = NoticeMotion::new();
    motion.push("A");
    let cases = [
        (Duration::ZERO, 0.0, Some("A"), true, NoticeTick::Animating),
        (
            MS,
            spring_progress(MS, Side::Expanded),
            Some("A"),
            false,
            NoticeTick::Animating,
        ),
        (SETTLE, 1.0, Some("A"), false, NoticeTick::Waiting),
        (
            SETTLE + NOTICE_HOLD - MS,
            1.0,
            Some("A"),
            false,
            NoticeTick::Waiting,
        ),
        (
            SETTLE + NOTICE_HOLD,
            1.0,
            Some("A"),
            false,
            NoticeTick::Animating,
        ),
        (SETTLE * 2 + NOTICE_HOLD, 0.0, None, false, NoticeTick::Idle),
    ];
    for (offset, presence, shown, started, tick) in cases {
        let seen = look(&mut motion, t0 + offset, NoticeGate::Free);
        assert!(
            (seen.presence - presence).abs() < 1e-6,
            "{offset:?}: {}",
            seen.presence
        );
        assert_eq!(seen.shown, shown, "{offset:?}");
        assert_eq!(seen.started, started, "{offset:?}");
        assert_eq!(seen.tick, tick, "{offset:?}");
    }
}

#[test]
fn opening_follows_the_expand_spring_and_overshoots() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A"]);
    let mid = Duration::from_millis(100);
    let presence = motion.advance(t0 + mid, NoticeGate::Free).presence;
    assert!(presence > 0.0 && presence < 1.0, "{presence}");
    assert!((presence - spring_progress(mid, Side::Expanded)).abs() < 1e-6);
    let peak = (101..600)
        .map(|millis| motion.advance(t0 + MS * millis, NoticeGate::Free).presence)
        .fold(f32::MIN, f32::max);
    assert!(peak > 1.0, "{peak}");
}

#[test]
fn the_next_notice_starts_only_after_the_previous_closed() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A", "B"]);
    let closed = t0 + SETTLE * 2 + NOTICE_HOLD;
    let mut starts = Vec::new();
    for millis in (1..=closed.duration_since(t0).as_millis() as u32 + 50).step_by(8) {
        let now = t0 + MS * millis;
        let seen = look(&mut motion, now, NoticeGate::Free);
        if seen.started {
            starts.push((seen.shown, now));
        }
    }
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].0, Some("B"));
    assert!(starts[0].1 >= closed);
}

#[test]
fn a_notice_equal_to_a_queued_or_shown_one_is_ignored() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A", "A", "B", "B"]);
    motion.push("A");
    let mut shown = Vec::new();
    for millis in (1..20_000).step_by(8) {
        let seen = look(&mut motion, t0 + MS * millis, NoticeGate::Free);
        if seen.started {
            shown.extend(seen.shown);
        }
    }
    assert_eq!(shown, ["B"]);
}

#[test]
fn an_overfull_queue_keeps_the_newest_after_the_shown_one() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A"]);
    let pushed = ["n0", "n1", "n2", "n3", "n4", "n5", "n6", "n7", "n8", "n9"];
    for notice in pushed {
        motion.push(notice);
    }
    let mut shown = Vec::new();
    for millis in (1..60_000).step_by(8) {
        let seen = look(&mut motion, t0 + MS * millis, NoticeGate::Free);
        if seen.started {
            shown.extend(seen.shown);
        }
    }
    assert_eq!(shown, pushed[2..]);
}

#[test]
fn busy_while_holding_closes_and_drops_the_notice() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A"]);
    let busy = t0 + SETTLE + Duration::from_secs(1);
    motion.advance(busy - MS, NoticeGate::Free);
    let seen = look(&mut motion, busy, NoticeGate::Busy);
    assert_eq!(seen.presence, 1.0);
    assert_eq!(seen.tick, NoticeTick::Animating);
    let mid = busy + Duration::from_millis(100);
    let presence = motion.advance(mid, NoticeGate::Free).presence;
    assert!(
        (presence - (1.0 - spring_progress(Duration::from_millis(100), Side::Collapsed))).abs()
            < 1e-6
    );
    let after = look(&mut motion, busy + SETTLE, NoticeGate::Free);
    assert_eq!(
        (after.shown, after.presence, after.tick),
        (None, 0.0, NoticeTick::Idle)
    );
    let later = look(
        &mut motion,
        busy + SETTLE + Duration::from_secs(1),
        NoticeGate::Free,
    );
    assert_eq!((later.shown, later.started), (None, false));
}

#[test]
fn busy_while_opening_closes_from_the_current_presence() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A"]);
    let busy = t0 + Duration::from_millis(200);
    let before = motion.advance(busy, NoticeGate::Free).presence;
    let seen = look(&mut motion, busy, NoticeGate::Busy);
    assert_eq!(seen.presence, before);
    assert_eq!(seen.tick, NoticeTick::Animating);
    let next = motion.advance(busy + MS, NoticeGate::Busy).presence;
    assert!(next < before, "{next} vs {before}");
    let closed = look(&mut motion, busy + SETTLE, NoticeGate::Free);
    assert_eq!((closed.presence, closed.shown), (0.0, None));
}

#[test]
fn a_late_frame_starts_closing_from_full_size() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A"]);
    let late = Duration::from_millis(100);
    let presence = motion
        .advance(t0 + SETTLE + NOTICE_HOLD + late, NoticeGate::Free)
        .presence;
    assert_eq!(presence, 1.0);
}

fn presences_after_hold_tick(late: Duration) -> Vec<f32> {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A"]);
    let hold_end = t0 + SETTLE + NOTICE_HOLD;
    motion.advance(hold_end - MS, NoticeGate::Free);
    let mut presences = Vec::new();
    let mut now = hold_end + late;
    loop {
        let frame = motion.advance(now, NoticeGate::Free);
        presences.push(frame.presence);
        if frame.tick == NoticeTick::Idle {
            return presences;
        }
        now += MS * 8;
    }
}

fn largest_drop(presences: &[f32]) -> f32 {
    presences
        .windows(2)
        .map(|pair| pair[0] - pair[1])
        .fold(f32::MIN, f32::max)
}

#[test]
fn a_late_hold_tick_closes_without_a_jump() {
    let on_time = largest_drop(&presences_after_hold_tick(Duration::ZERO));
    for late in [50u64, 100, 150, 199] {
        let presences = presences_after_hold_tick(Duration::from_millis(late));
        assert!(presences[0] >= 0.9, "late {late} ms: {}", presences[0]);
        let drop = largest_drop(&presences);
        assert!(
            drop <= on_time + 0.02,
            "late {late} ms: drop {drop} vs {on_time}"
        );
    }
}

#[test]
fn a_queued_notice_waits_while_busy_and_starts_on_the_free_frame() {
    let t0 = Instant::now();
    let mut motion = NoticeMotion::new();
    motion.push("A");
    for millis in (0..5_000).step_by(200) {
        let seen = look(&mut motion, t0 + MS * millis, NoticeGate::Busy);
        assert_eq!((seen.shown, seen.tick), (None, NoticeTick::Waiting));
    }
    let free = t0 + Duration::from_secs(5);
    let seen = look(&mut motion, free, NoticeGate::Free);
    assert_eq!(
        (seen.shown, seen.started, seen.presence),
        (Some("A"), true, 0.0)
    );
    let settled = look(&mut motion, free + SETTLE, NoticeGate::Free);
    assert_eq!((settled.presence, settled.tick), (1.0, NoticeTick::Waiting));
}

#[test]
fn clear_while_holding_hides_everything_at_once() {
    let t0 = Instant::now();
    let mut motion = opened(t0, &["A", "B"]);
    motion.advance(t0 + SETTLE + MS, NoticeGate::Free);
    motion.clear();
    let seen = look(&mut motion, t0 + SETTLE + MS * 2, NoticeGate::Free);
    assert_eq!(
        (seen.presence, seen.shown, seen.tick),
        (0.0, None, NoticeTick::Idle)
    );
}
