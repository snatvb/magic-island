use super::fake::Fake;
use super::*;

fn with_unit() -> Fake {
    let system = Fake::new();
    system.write(&system.places().unit, "");
    system
}

#[test]
fn the_word_of_systemctl_names_the_state_of_the_service() {
    use ServiceState::{Failed, Running, Stopped, Unknown};
    for (word, state) in [
        ("active", Running),
        ("inactive", Stopped),
        ("deactivating", Stopped),
        ("failed", Failed),
        ("activating", Failed),
        ("surprise", Unknown(String::new())),
    ] {
        let system = with_unit();
        system.answer_states(&[word]);
        assert_eq!(service_state(&system, &system.places().unit), state);
    }
}

#[test]
fn a_service_without_a_unit_file_is_not_installed() {
    let system = Fake::new();
    assert_eq!(
        service_state(&system, &system.places().unit),
        ServiceState::NotInstalled
    );
}

#[test]
fn a_program_that_ends_with_code_2_after_a_second_is_not_running() {
    let system = with_unit();
    let active_for_the_first_second = ["active", "active", "failed"];
    system.answer_states(&active_for_the_first_second);
    assert_eq!(
        state_after_start(&system, &system.places().unit),
        ServiceState::Failed
    );
}

#[test]
fn a_started_service_is_running_once_it_stays_active_for_three_seconds() {
    let system = with_unit();
    assert_eq!(
        state_after_start(&system, &system.places().unit),
        ServiceState::Running
    );
    assert_eq!(system.waited.get(), Duration::from_secs(3));
}

#[test]
fn a_service_runs_a_replaced_program_when_the_link_of_its_process_says_deleted() {
    let deleted = "/bin/magic-island-server (deleted)";
    for (main_pid, program_link, absent, replaced) in [
        ("42", deleted, vec![], true),
        ("42", "/bin/magic-island-server", vec![], false),
        ("0", deleted, vec![], false),
        ("", deleted, vec![], false),
        ("42", deleted, vec!["readlink"], false),
        ("42", deleted, vec!["systemctl"], false),
    ] {
        let mut system = with_unit();
        system.main_pid = main_pid;
        system.program_link = program_link;
        system.absent = absent;
        assert_eq!(
            runs_replaced_program(&system),
            replaced,
            "{main_pid} {program_link} {:?}",
            system.absent
        );
    }
}

#[test]
fn places_follow_the_home_folder_and_the_config_folder() {
    let mut system = Fake::new();
    let root = system.root.clone();
    let program = root.join(".local/bin/magic-island-server");
    let unit = "systemd/user/magic-island-server.service";
    assert_eq!(system.places().program, program);
    assert_eq!(system.places().unit, root.join(".config").join(unit));

    let config = root.join("config");
    system
        .variables
        .insert("XDG_CONFIG_HOME", config.clone().into());
    assert_eq!(system.places().program, program);
    assert_eq!(system.places().unit, config.join(unit));
}
