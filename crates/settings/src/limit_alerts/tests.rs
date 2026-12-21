use super::*;

fn section(text: &str) -> Value {
    let mut table: Table = toml::from_str(text).unwrap();
    table
        .remove("limit_alerts")
        .unwrap_or_else(|| Value::Table(Table::new()))
}

fn read(text: &str) -> LimitAlerts {
    LimitAlerts::read(&section(text))
}

#[test]
fn each_limit_kind_belongs_to_one_alert_window() {
    let cases = [
        (LimitKind::FiveHour, AlertWindow::FiveHour),
        (
            LimitKind::FiveHourModel("opus".to_string()),
            AlertWindow::FiveHour,
        ),
        (LimitKind::SevenDay, AlertWindow::Week),
        (
            LimitKind::SevenDayModel("opus".to_string()),
            AlertWindow::Week,
        ),
        (LimitKind::Month, AlertWindow::Month),
    ];
    for (kind, window) in cases {
        assert_eq!(AlertWindow::of(&kind), window, "{kind:?}");
    }
}

#[test]
fn alert_windows_are_named_like_their_toml_keys() {
    let keys: Vec<&str> = AlertWindow::ALL.into_iter().map(AlertWindow::key).collect();
    assert_eq!(keys, ["five_hour", "week", "month"]);
}

#[test]
fn a_missing_section_uses_the_default_thresholds_everywhere() {
    let alerts = read("show_speed = true\n");
    assert!(alerts.is_default());
    for window in AlertWindow::ALL {
        assert_eq!(alerts.thresholds(window), DEFAULT_THRESHOLDS.to_vec());
    }
}

#[test]
fn the_section_is_read_leniently() {
    let cases = [
        (
            "[limit_alerts]\nweek = [30, \"x\", 0, 100, 30, 75]\n",
            AlertWindow::Week,
            vec![75, 30],
        ),
        (
            "[limit_alerts]\nweek = [30, \"x\", 0, 100, 30, 75]\n",
            AlertWindow::FiveHour,
            vec![50, 25],
        ),
        (
            "[limit_alerts]\nweek = [90,80,70,60,50,40,30]\n",
            AlertWindow::Week,
            vec![90, 80, 70, 60, 50, 40],
        ),
        ("[limit_alerts]\nweek = []\n", AlertWindow::Week, Vec::new()),
        ("limit_alerts = 5\n", AlertWindow::Week, vec![50, 25]),
        (
            "[limit_alerts]\nweek = 40\n",
            AlertWindow::Week,
            vec![50, 25],
        ),
    ];
    for (text, window, expected) in cases {
        assert_eq!(read(text).thresholds(window), expected, "{text}");
    }
}

#[test]
fn a_saved_empty_list_stays_off_after_a_round_trip() {
    let settings = Settings::from_toml("[limit_alerts]\nweek = []\n").unwrap();
    assert!(
        settings
            .limit_alerts
            .thresholds(AlertWindow::Week)
            .is_empty()
    );
    let written = settings.to_toml();
    let again = Settings::from_toml(&written).unwrap();
    assert_eq!(again, settings, "{written}");
    assert!(again.limit_alerts.thresholds(AlertWindow::Week).is_empty());
}

#[test]
fn default_alerts_write_no_section() {
    assert!(!Settings::default().to_toml().contains("limit_alerts"));
}

#[test]
fn parse_threshold_takes_whole_percentages_from_1_to_99() {
    let cases = [
        ("30", Some(30)),
        (" 30 ", Some(30)),
        ("30%", Some(30)),
        ("30 %", Some(30)),
        ("0", None),
        ("100", None),
        ("3.5", None),
        ("", None),
        ("-5", None),
        ("abc", None),
    ];
    for (text, expected) in cases {
        assert_eq!(parse_threshold(text), expected, "{text:?}");
    }
}

#[test]
fn adding_rejects_out_of_range_duplicate_and_a_seventh_value() {
    let mut alerts = LimitAlerts::default();
    assert_eq!(
        alerts.add(AlertWindow::Week, 0),
        Err(ThresholdRejected::OutOfRange)
    );
    assert_eq!(
        alerts.add(AlertWindow::Week, 100),
        Err(ThresholdRejected::OutOfRange)
    );
    assert_eq!(
        alerts.add(AlertWindow::Week, 50),
        Err(ThresholdRejected::Duplicate)
    );
    for percent in [10, 20, 30, 40] {
        assert_eq!(alerts.add(AlertWindow::Week, percent), Ok(()));
    }
    assert_eq!(
        alerts.add(AlertWindow::Week, 45),
        Err(ThresholdRejected::Full)
    );
    assert_eq!(
        alerts.thresholds(AlertWindow::Week),
        [50, 40, 30, 25, 20, 10]
    );
}

#[test]
fn adding_to_a_default_window_starts_from_the_defaults() {
    let mut alerts = LimitAlerts::default();
    alerts.add(AlertWindow::Week, 30).unwrap();
    assert_eq!(alerts.thresholds(AlertWindow::Week), [50, 30, 25]);
    assert_eq!(
        alerts.thresholds(AlertWindow::Month),
        DEFAULT_THRESHOLDS.to_vec()
    );
}

#[test]
fn removing_an_absent_value_changes_nothing() {
    let mut alerts = LimitAlerts::default();
    alerts.remove(AlertWindow::Week, 30);
    assert!(alerts.is_default());
}

#[test]
fn removing_the_last_value_turns_the_window_off_and_it_is_saved() {
    let mut alerts = LimitAlerts::default();
    alerts.remove(AlertWindow::Week, 50);
    alerts.remove(AlertWindow::Week, 25);
    assert!(alerts.thresholds(AlertWindow::Week).is_empty());
    assert!(!alerts.is_default());
    let written = with_limit_alerts("show_speed = true\n", &alerts).unwrap();
    assert!(written.contains("[limit_alerts]"), "{written}");
    assert!(written.contains("week = []"), "{written}");
}

#[test]
fn with_limit_alerts_keeps_the_rest_of_the_file() {
    let mut alerts = LimitAlerts::default();
    alerts.add(AlertWindow::FiveHour, 10).unwrap();
    let written = with_limit_alerts("show_speed = true\n", &alerts).unwrap();
    let settings = Settings::from_toml(&written).unwrap();
    assert!(settings.show_speed);
    assert_eq!(settings.limit_alerts, alerts);
}

#[test]
fn with_limit_alerts_drops_the_section_when_default_and_refuses_broken_text() {
    let before = "show_speed = true\n[limit_alerts]\nweek = [40]\n";
    let cleared = with_limit_alerts(before, &LimitAlerts::default()).unwrap();
    assert!(!cleared.contains("limit_alerts"), "{cleared}");
    assert!(with_limit_alerts("show_speed = [", &LimitAlerts::default()).is_none());
}
