use super::*;

const UNKNOWN: &str =
    "on your other machines add this one by its name in Tailscale; tailscale status shows it";

fn assert_ends_with(system: &Fake, line: &str, what: &str) {
    let report = checked(system);
    assert!(!report.has_problems, "{what}: {:?}", report.lines);
    assert_eq!(report.lines.last().unwrap(), line, "{what}");
}

#[test]
fn the_name_to_add_is_the_first_label_of_the_name_in_tailscale() {
    for (status, line) in [
        (
            r#"{"Self":{"DNSName":"mini-2.tail1a2b3c.ts.net.","HostName":"mini"}}"#,
            "on your other machines add: mini-2",
        ),
        (
            r#"{"Self":{"DNSName":"mini"}}"#,
            "on your other machines add: mini",
        ),
        (r#"{"Self":{"DNSName":""}}"#, UNKNOWN),
        (r#"{"Self":{"DNSName":7}}"#, UNKNOWN),
        (r#"{"Self":{"HostName":"mini"}}"#, UNKNOWN),
        (r#"{"Self":null}"#, UNKNOWN),
        ("", UNKNOWN),
        ("not running", UNKNOWN),
    ] {
        let mut system = installed(SERVED);
        system.tailscale_status = status;
        assert_ends_with(&system, line, status);
    }
}

#[test]
fn a_silent_tailscale_is_no_problem() {
    let mut without_the_program = installed(SERVED);
    without_the_program.absent = vec!["tailscale"];
    assert_ends_with(&without_the_program, UNKNOWN, "no program");

    let mut refused = installed(SERVED);
    refused.failing.insert("tailscale", "permission denied");
    assert_ends_with(&refused, UNKNOWN, "refused");
}

#[test]
fn only_the_name_is_told_of_all_tailscale_knows() {
    let mut system = installed(SERVED);
    system.tailscale_status = r#"{"Self":{"DNSName":"mini.tail1a2b3c.ts.net.","HostName":"secret-host"},"User":{"1":{"LoginName":"ann@secret.org"}},"MagicDNSSuffix":"tail1a2b3c.ts.net"}"#;
    let lines = checked(&system).lines.join("\n");
    for private in ["secret", "tail1a2b3c"] {
        assert!(!lines.contains(private), "{lines}");
    }
}
