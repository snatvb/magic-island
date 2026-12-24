use super::*;

fn asked(line: &str) -> Result<Request, String> {
    request(line.split_whitespace().map(str::to_string).collect())
}

fn install(name: Option<&str>, accept: &[&str]) -> Request {
    Request::Install(InstallRequest {
        name: name.map(str::to_string),
        accept: accept.iter().map(|machine| machine.to_string()).collect(),
    })
}

#[test]
fn every_command_is_understood() {
    for (line, request) in [
        ("", Request::Run(Box::default())),
        ("--help", Request::Help),
        ("-h", Request::Help),
        ("check", Request::Check),
        ("update", Request::Update { prerelease: false }),
        ("update --prerelease", Request::Update { prerelease: true }),
        ("uninstall", Request::Uninstall),
        ("install", install(None, &[])),
        (
            "install --accept mac --name mini --accept pc",
            install(Some("mini"), &["mac", "pc"]),
        ),
    ] {
        assert_eq!(asked(line), Ok(request), "{line}");
    }
}

#[test]
fn a_wrong_command_line_says_what_is_wrong() {
    for (line, problem) in [
        ("frobnicate", "unknown command: frobnicate"),
        ("install --force", "install does not know: --force"),
        ("install --accept", "--accept needs a name after it"),
        ("install --name", "--name needs a name after it"),
        (
            "install --accept --name mini",
            "--accept needs a name after it",
        ),
        ("update --force", "update does not know: --force"),
        ("update 0.13.0", "update does not know: 0.13.0"),
        ("check now", "check takes nothing after it, but got: now"),
        (
            "uninstall --all",
            "uninstall takes nothing after it, but got: --all",
        ),
    ] {
        assert_eq!(asked(line), Err(problem.to_string()), "{line}");
    }
}
