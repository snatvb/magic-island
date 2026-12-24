use super::*;

#[test]
fn uninstall_removes_the_service_and_keeps_settings_and_history() {
    let mut system = Fake::new();
    install(&system, &accept_mac()).unwrap();
    let places = system.places();
    system.write(&places.history, "{}");
    let copies = [install_copy, staged, previous].map(|copy| copy(&places.program));
    for copy in &copies {
        system.write(copy, "left by an interrupted update");
    }
    system.lingers = true;
    system.calls.borrow_mut().clear();

    let report = uninstall(&system).unwrap();
    for gone in [&places.unit, &places.program].into_iter().chain(&copies) {
        assert!(!gone.exists(), "{}", gone.display());
    }
    assert_eq!(
        report.lines,
        [
            "the server is removed".to_string(),
            format!("kept: settings in {}", places.settings.display()),
            format!("kept: history in {}", places.history.display()),
            "your other services still start with the system; to stop that: loginctl disable-linger ann"
                .to_string(),
        ]
    );
    assert_eq!(system.stored().accept, ["macbook-pro"]);
    assert!(places.history.exists());
    assert_eq!(
        system.calls.borrow()[..3],
        [
            "systemctl --version",
            "systemctl --user disable --now magic-island-server.service",
            "systemctl --user daemon-reload",
        ]
    );
}

#[test]
fn uninstall_removes_whatever_is_left() {
    let places_left: [fn(&Places) -> Vec<&Path>; 4] = [
        |_| vec![],
        |places| vec![&places.start_link],
        |places| vec![&places.unit],
        |places| vec![&places.program],
    ];
    for left in places_left {
        let mut system = Fake::new();
        let places = system.places();
        for file in left(&places) {
            system.write(file, "");
        }
        if !places.unit.exists() {
            system.failing.insert("disable", "does not exist");
        }
        let report = uninstall(&system).unwrap();
        assert_eq!(report.lines, ["the server is removed"]);
        for file in [&places.unit, &places.start_link, &places.program] {
            assert!(!file.exists(), "{}", file.display());
        }
    }
}

#[test]
fn a_service_that_cannot_be_stopped_is_not_removed() {
    let mut system = Fake::new();
    install(&system, &accept_mac()).unwrap();
    system.failing.insert("disable", NO_BUS);
    assert_eq!(
        uninstall(&system).unwrap_err(),
        format!("systemctl --user disable --now magic-island-server.service failed: {NO_BUS}")
    );
    let places = system.places();
    assert!(places.unit.exists() && places.program.exists());
}

#[test]
fn a_service_that_lost_its_unit_file_is_stopped_too() {
    let mut system = Fake::new();
    install(&system, &accept_mac()).unwrap();
    fs::remove_file(system.places().unit).unwrap();
    system.failing.insert("disable", "does not exist");
    uninstall(&system).unwrap();
    assert_eq!(calls(&system, "--user stop magic-island-server.service"), 1);
}
