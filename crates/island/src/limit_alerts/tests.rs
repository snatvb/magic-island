use super::*;
use crate::LimitBar;
use magic_island_domain::limits::PaceVerdict;

fn bar(kind: LimitKind, remaining_percent: f64) -> LimitBar {
    LimitBar {
        kind,
        remaining_percent,
        time_left_percent: 50.0,
        verdict: PaceVerdict::OnTrack,
        resets_at: None,
    }
}

fn group(provider: Provider, bars: &[(LimitKind, f64)]) -> LimitGroup {
    LimitGroup::new(
        provider,
        bars.iter()
            .map(|(kind, remaining)| bar(kind.clone(), *remaining))
            .collect(),
    )
}

fn default_alerts() -> LimitAlerts {
    LimitAlerts::default()
}

fn week_only(thresholds: &[u8]) -> LimitAlerts {
    let mut alerts = LimitAlerts::default();
    alerts.remove(AlertWindow::Week, 50);
    alerts.remove(AlertWindow::Week, 25);
    for &percent in thresholds {
        alerts.add(AlertWindow::Week, percent).unwrap();
    }
    alerts
}

fn seen(watch: &mut AlertWatch, alerts: &LimitAlerts, kind: &LimitKind, remaining: f64) -> Vec<u8> {
    let groups = [group(Provider::Claude, &[(kind.clone(), remaining)])];
    watch
        .observe(&groups, alerts)
        .iter()
        .map(|alert| alert.threshold)
        .collect()
}

fn sequence(alerts: &LimitAlerts, kind: &LimitKind, remainings: &[f64]) -> Vec<Vec<u8>> {
    let mut watch = AlertWatch::default();
    remainings
        .iter()
        .map(|&remaining| seen(&mut watch, alerts, kind, remaining))
        .collect()
}

#[test]
fn a_threshold_alerts_once_when_remaining_falls_to_it() {
    let week = LimitKind::SevenDay;
    let rows: Vec<(Vec<f64>, Vec<Vec<u8>>)> = vec![
        (vec![20.0], vec![vec![]]),
        (vec![60.0, 50.0], vec![vec![], vec![50]]),
        (vec![60.0, 50.01], vec![vec![], vec![]]),
        (vec![60.0, 20.0], vec![vec![], vec![25]]),
        (vec![60.0, 20.0, 10.0], vec![vec![], vec![25], vec![]]),
        (
            vec![60.0, 49.0, 48.0, 47.0],
            vec![vec![], vec![50], vec![], vec![]],
        ),
        (
            vec![60.0, 49.0, 55.0, 49.0],
            vec![vec![], vec![50], vec![], vec![]],
        ),
        (
            vec![60.0, 49.0, 55.01, 49.0],
            vec![vec![], vec![50], vec![], vec![50]],
        ),
        (
            vec![60.0, 20.0, 31.0, 20.0],
            vec![vec![], vec![25], vec![], vec![25]],
        ),
    ];
    for (remainings, expected) in rows {
        assert_eq!(
            sequence(&default_alerts(), &week, &remainings),
            expected,
            "{remainings:?}"
        );
    }
}

#[test]
fn a_key_missing_from_one_observe_is_first_sight_again() {
    let week = LimitKind::SevenDay;
    let alerts = default_alerts();
    let mut watch = AlertWatch::default();
    assert!(seen(&mut watch, &alerts, &week, 60.0).is_empty());
    assert!(watch.observe(&[], &alerts).is_empty());
    assert!(seen(&mut watch, &alerts, &week, 40.0).is_empty());
}

#[test]
fn a_threshold_the_user_adds_above_the_value_alerts_when_crossed() {
    let week = LimitKind::SevenDay;
    let mut alerts = default_alerts();
    let mut watch = AlertWatch::default();
    assert!(seen(&mut watch, &alerts, &week, 60.0).is_empty());
    alerts.add(AlertWindow::Week, 55).unwrap();
    assert!(seen(&mut watch, &alerts, &week, 60.0).is_empty());
    assert_eq!(seen(&mut watch, &alerts, &week, 54.0), vec![55]);
}

#[test]
fn a_threshold_the_user_adds_below_the_value_is_silent() {
    let week = LimitKind::SevenDay;
    let mut alerts = default_alerts();
    let mut watch = AlertWatch::default();
    assert!(seen(&mut watch, &alerts, &week, 40.0).is_empty());
    alerts.add(AlertWindow::Week, 45).unwrap();
    assert!(seen(&mut watch, &alerts, &week, 40.0).is_empty());
}

#[test]
fn a_threshold_removed_and_added_back_is_first_sight_again() {
    let week = LimitKind::SevenDay;
    let mut alerts = default_alerts();
    let mut watch = AlertWatch::default();
    assert!(seen(&mut watch, &alerts, &week, 60.0).is_empty());
    alerts.remove(AlertWindow::Week, 50);
    assert!(seen(&mut watch, &alerts, &week, 59.0).is_empty());
    alerts.add(AlertWindow::Week, 50).unwrap();
    assert!(seen(&mut watch, &alerts, &week, 49.0).is_empty());
}

#[test]
fn a_window_turned_off_never_alerts() {
    let rows = sequence(&week_only(&[]), &LimitKind::SevenDay, &[60.0, 10.0]);
    assert_eq!(rows, vec![Vec::<u8>::new(), Vec::new()]);
}

#[test]
fn a_per_model_bar_follows_the_week_thresholds() {
    let opus = LimitKind::SevenDayModel("opus".to_string());
    let rows = sequence(&week_only(&[40]), &opus, &[60.0, 30.0]);
    assert_eq!(rows, vec![Vec::<u8>::new(), vec![40]]);
}

#[test]
fn alerts_come_in_provider_then_limit_order_and_carry_the_bar() {
    let alerts = default_alerts();
    let mut watch = AlertWatch::default();
    let first = [
        group(
            Provider::Codex,
            &[(LimitKind::Month, 60.0), (LimitKind::FiveHour, 60.0)],
        ),
        group(Provider::Claude, &[(LimitKind::SevenDay, 60.0)]),
    ];
    assert!(watch.observe(&first, &alerts).is_empty());
    let second = [
        group(
            Provider::Codex,
            &[(LimitKind::Month, 40.0), (LimitKind::FiveHour, 40.0)],
        ),
        group(Provider::Claude, &[(LimitKind::SevenDay, 40.0)]),
    ];
    let alerts_seen = watch.observe(&second, &alerts);
    let order: Vec<(Provider, LimitKind)> = alerts_seen
        .iter()
        .map(|alert| (alert.provider, alert.bar.kind.clone()))
        .collect();
    assert_eq!(
        order,
        [
            (Provider::Claude, LimitKind::SevenDay),
            (Provider::Codex, LimitKind::FiveHour),
            (Provider::Codex, LimitKind::Month),
        ]
    );
    assert!(
        alerts_seen
            .iter()
            .all(|alert| alert.bar.remaining_percent == 40.0)
    );
}
