use super::*;
#[test]
fn the_lower_bound_note_appears_only_for_day_periods() {
    let hourly = shown(UsageReport {
        period: UsagePeriod::Hours24,
        ..report()
    });
    assert_eq!(
        state(&hourly).get_note().to_string(),
        "",
        "an hours window must not warn about unstored days"
    );
    assert_eq!(
        state(&shown(report())).get_note().to_string(),
        "Some days are not stored yet, so this is a lower bound."
    );
}

#[test]
fn recounting_old_days_replaces_the_lower_bound_note_with_a_spinner() {
    let mut lagging = report();
    lagging.ledger.recounting = true;
    let recounting = shown(lagging);
    assert_eq!(
        state(&recounting).get_status_text().to_string(),
        "Recounting older days…"
    );
    assert!(state(&recounting).get_counting());
    render(&recounting, &report());
    assert_eq!(
        state(&recounting).get_note().to_string(),
        "Some days are not stored yet, so this is a lower bound."
    );
    assert!(!state(&recounting).get_counting());
    let fresh = UsageReport {
        complete: true,
        ..report()
    };
    render(&recounting, &fresh);
    assert_eq!(state(&recounting).get_note().to_string(), "");
}
