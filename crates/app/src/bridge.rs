use agent_island_core::island::Collapsed;

pub fn collapsed_amount(collapsed: &Collapsed) -> f64 {
    match collapsed {
        Collapsed::Running { total_usd, .. } => *total_usd,
        Collapsed::Idle { today_usd } => *today_usd,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_island_core::session::Provider;

    #[test]
    fn a_running_collapse_reports_its_total() {
        let collapsed = Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 4.5,
            count: 1,
        };
        assert_eq!(collapsed_amount(&collapsed), 4.5);
    }

    #[test]
    fn an_idle_collapse_reports_todays_dollars() {
        assert_eq!(collapsed_amount(&Collapsed::Idle { today_usd: 7.25 }), 7.25);
    }
}
