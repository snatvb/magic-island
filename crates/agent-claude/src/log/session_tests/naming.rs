use super::*;

#[test]
fn name_keeps_the_first_cwd() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    for cwd in ["J:\\a", "J:\\b"] {
        let mut with_cwd = line(ClaudeRecord::Ignored { at: None });
        with_cwd.cwd = Some(cwd.to_string());
        session.apply_events(log.events(&Lane::Main, with_cwd));
    }
    assert_eq!(session.name(), "a");
}

#[test]
fn last_title_wins() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    apply_main(
        &mut session,
        &mut log,
        [
            ClaudeRecord::Title("A".to_string()),
            ClaudeRecord::Title("B".to_string()),
        ],
    );
    assert_eq!(session.name(), "B");
}

#[test]
fn name_comes_from_last_cwd_component() {
    let mut session = new_session();
    let mut log = SessionLog::default();
    let mut with_cwd = line(ClaudeRecord::Ignored { at: None });
    with_cwd.cwd = Some("J:\\proj\\demo\\".to_string());
    session.apply_events(log.events(&Lane::Main, with_cwd));
    assert_eq!(session.name(), "demo");
}
