use super::*;

fn asked(arguments: &[&str]) -> Result<Request, String> {
    request(arguments.iter().map(|text| text.to_string()).collect())
}

#[test]
fn version_names_the_program_and_its_version() {
    assert_eq!(asked(&["--version"]), Ok(Request::Version));
    assert_eq!(
        VERSION_LINE,
        format!("magic-island-server {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn a_command_ends_with_code_1_only_when_something_is_wrong() {
    let report = |has_problems| {
        Ok(Report {
            lines: vec!["a line".to_string()],
            has_problems,
        })
    };
    for (outcome, code) in [
        (report(false), 0),
        (report(true), 1),
        (Err("a problem".to_string()), 1),
    ] {
        assert_eq!(exit_code(&outcome), code, "{outcome:?}");
    }
}

#[test]
fn flags_of_the_app_reach_the_run() {
    let options = Options {
        no_limits: true,
        ..Options::default()
    };
    assert_eq!(asked(&["--no-limits"]), Ok(Request::Run(Box::new(options))));
}

#[test]
fn an_unknown_flag_is_an_error() {
    assert_eq!(
        asked(&["--frobnicate"]),
        Err("unknown argument: --frobnicate".to_string())
    );
}
