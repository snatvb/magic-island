use std::rc::Rc;

use agent_island_core::island::{Collapsed, IslandSnapshot};
use agent_island_core::money::format_usd;
use agent_island_core::session::Provider;
use slint::{ModelRc, SharedString, VecModel};

use crate::IslandWindow;

#[derive(Debug, Clone, PartialEq)]
pub struct CollapsedView {
    pub running: bool,
    pub amount: String,
    pub count: i32,
    pub providers: Vec<String>,
    pub ring_used: Option<f64>,
}

pub fn provider_key(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "claude",
    }
}

pub fn collapsed_view(snapshot: &IslandSnapshot) -> CollapsedView {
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
    CollapsedView {
        running,
        amount,
        count,
        providers,
        ring_used: snapshot.ring.as_ref().map(|ring| ring.used_percent),
    }
}

pub fn show_collapsed(island: &IslandWindow, view: &CollapsedView) {
    island.set_loading(false);
    island.set_running(view.running);
    island.set_amount(view.amount.as_str().into());
    island.set_count(view.count);
    let providers: Vec<SharedString> = view
        .providers
        .iter()
        .map(|provider| SharedString::from(provider.as_str()))
        .collect();
    island.set_providers(ModelRc::from(Rc::new(VecModel::from(providers))));
    island.set_ring_known(view.ring_used.is_some());
    island.set_ring_used(view.ring_used.unwrap_or(0.0) as f32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_island_core::island::LimitRing;
    use agent_island_core::limits::LimitKind;
    use std::collections::BTreeSet;

    fn snapshot(collapsed: Collapsed, ring: Option<LimitRing>) -> IslandSnapshot {
        IslandSnapshot {
            collapsed,
            rows: Vec::new(),
            hidden_rows: 0,
            bars: Vec::new(),
            ring,
            today_usd: 0.0,
            week_usd: 0.0,
            unpriced_models: BTreeSet::new(),
            models_seen: BTreeSet::new(),
        }
    }

    fn ring(used_percent: f64) -> LimitRing {
        LimitRing {
            kind: LimitKind::FiveHour,
            used_percent,
        }
    }

    fn running(providers: Vec<Provider>, total_usd: f64, count: usize) -> Collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        }
    }

    #[test]
    fn a_running_snapshot_shows_marks_dollars_count_and_ring() {
        let snapshot = snapshot(running(vec![Provider::Claude], 29.994, 2), Some(ring(62.5)));
        assert_eq!(
            collapsed_view(&snapshot),
            CollapsedView {
                running: true,
                amount: "$29.99".to_string(),
                count: 2,
                providers: vec!["claude".to_string()],
                ring_used: Some(62.5),
            }
        );
    }

    #[test]
    fn an_idle_snapshot_shows_todays_dollars_alone() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 214.73 }, None);
        assert_eq!(
            collapsed_view(&snapshot),
            CollapsedView {
                running: false,
                amount: "$214.73".to_string(),
                count: 0,
                providers: Vec::new(),
                ring_used: None,
            }
        );
    }

    #[test]
    fn a_known_ring_at_zero_is_reported_as_known() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, Some(ring(0.0)));
        assert_eq!(collapsed_view(&snapshot).ring_used, Some(0.0));
    }

    #[test]
    fn a_running_session_that_cost_nothing_still_counts() {
        let snapshot = snapshot(running(vec![Provider::Claude], 0.0, 1), None);
        let view = collapsed_view(&snapshot);
        assert_eq!(view.amount, "$0.00");
        assert_eq!(view.count, 1);
    }

    #[test]
    fn provider_key_names_claude() {
        assert_eq!(provider_key(Provider::Claude), "claude");
    }
}
