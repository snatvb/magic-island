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
