use super::*;

#[test]
fn a_successful_cold_scan_reports_files_and_milliseconds() {
    let report: Result<ScanReport, AgentError> = Ok(ScanReport {
        files: 6,
        elapsed: Duration::from_millis(1500),
        sessions: Vec::new(),
    });
    assert_eq!(cold_scan_message(&report), "cold scan: 6 files, 1500 ms");
}

#[test]
fn a_cold_scan_message_names_the_opencode_session_count() {
    let report: Result<ScanReport, AgentError> = Ok(ScanReport {
        files: 6,
        elapsed: Duration::from_millis(1500),
        sessions: vec![(Provider::OpenCode, 3)],
    });
    assert_eq!(
        cold_scan_message(&report),
        "cold scan: 6 files, 1500 ms; opencode: 3 sessions"
    );
}

#[test]
fn a_failed_cold_scan_names_the_root_and_the_error() {
    let report: Result<ScanReport, AgentError> =
        Err(AgentError::new("logs folder not readable: R: boom"));
    assert_eq!(
        cold_scan_message(&report),
        "logs folder not readable: R: boom"
    );
}

#[test]
fn an_update_reports_files_and_milliseconds() {
    assert_eq!(
        update_message(2, Duration::from_millis(999)),
        "update: 2 files, 999 ms"
    );
}
