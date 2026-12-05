use magic_island_core::island::{Collapsed, IslandSnapshot, LimitRing, LimitRings};
use magic_island_core::money::format_usd;
use magic_island_core::session::Provider;
use magic_island_core::settings::{IslandSpeedMode, LimitRingMode, OuterRing, TimeMark};

use super::{RingView, provider_key, ring_marked, ring_view, speed_amount};

#[derive(Debug, Clone, PartialEq)]
pub struct CollapsedView {
    pub running: bool,
    pub amount: String,
    pub speed: String,
    pub count: i32,
    pub providers: Vec<String>,
    pub ring_visible: bool,
    pub has_inner: bool,
    pub outer_ring: Option<RingView>,
    pub inner_ring: Option<RingView>,
}

fn side_view(ring: &Option<LimitRing>) -> Option<RingView> {
    ring.as_ref().map(ring_marked)
}

fn rings_view(
    rings: &LimitRings,
    mode: LimitRingMode,
    outer: OuterRing,
) -> (bool, Option<RingView>, Option<RingView>) {
    match mode {
        LimitRingMode::Off => (false, None, None),
        LimitRingMode::Both => {
            let (outer_side, inner_side) = match outer {
                OuterRing::FiveHour => (&rings.five_hour, &rings.week),
                OuterRing::Week => (&rings.week, &rings.five_hour),
            };
            (true, side_view(outer_side), side_view(inner_side))
        }
        LimitRingMode::FiveHour => (false, side_view(&rings.five_hour), None),
        LimitRingMode::Week => (false, side_view(&rings.week), None),
        LimitRingMode::Fuller => (false, side_view(&rings.fuller), None),
    }
}

pub fn collapsed_view(
    snapshot: &IslandSnapshot,
    mode: LimitRingMode,
    outer: OuterRing,
    show_speed: bool,
    speed_mode: IslandSpeedMode,
    time_mark: TimeMark,
) -> CollapsedView {
    let (running, amount, count, providers) = match &snapshot.collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        } => (
            true,
            format_usd(*total_usd),
            *count as i32,
            providers
                .iter()
                .map(|provider| provider_key(*provider).to_string())
                .collect(),
        ),
        Collapsed::Idle { today_usd } => (false, format_usd(*today_usd), 0, Vec::new()),
    };
    let (has_inner, outer_ring, inner_ring) = rings_view(&snapshot.rings, mode, outer);
    let (outer_ring, inner_ring) = match time_mark {
        TimeMark::On => (outer_ring, inner_ring),
        TimeMark::Off => (
            outer_ring.map(|ring| RingView {
                mark_percent: None,
                ..ring
            }),
            inner_ring.map(|ring| RingView {
                mark_percent: None,
                ..ring
            }),
        ),
    };
    let shown_speed = match speed_mode {
        IslandSpeedMode::Throughput => snapshot.live_tokens_per_second,
        IslandSpeedMode::Combined => snapshot.combined,
    };
    let speed = match (running, show_speed, shown_speed) {
        (true, true, Some(speed)) => speed_amount(speed),
        _ => String::new(),
    };
    CollapsedView {
        running,
        amount,
        speed,
        count,
        providers,
        ring_visible: mode != LimitRingMode::Off,
        has_inner,
        outer_ring,
        inner_ring,
    }
}

const DEMO_RING_STEP: f64 = 12.5;

pub fn demo_view(step: u32) -> CollapsedView {
    let running = step.is_multiple_of(2);
    let used_percent = (f64::from(step) * DEMO_RING_STEP) % 100.0;
    CollapsedView {
        running,
        amount: "$46.18".to_string(),
        speed: if running {
            "240 t/s".to_string()
        } else {
            String::new()
        },
        count: if running { 2 } else { 0 },
        providers: if running {
            vec![provider_key(Provider::Claude).to_string()]
        } else {
            Vec::new()
        },
        ring_visible: true,
        has_inner: true,
        outer_ring: Some(RingView {
            mark_percent: Some(70.0),
            ..ring_view(used_percent)
        }),
        inner_ring: Some(RingView {
            mark_percent: Some(30.0),
            ..ring_view(45.0)
        }),
    }
}

#[cfg(test)]
mod tests;
