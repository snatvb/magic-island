use super::*;
use crate::system::fake::Fake;

fn environment_lines(system: &Fake) -> Vec<String> {
    unit_text(system, Path::new("/program"))
        .lines()
        .filter(|line| line.starts_with("Environment="))
        .map(str::to_string)
        .collect()
}

#[test]
fn the_unit_restarts_after_a_crash_but_not_after_refused_settings() {
    assert_eq!(
        unit_text(
            &Fake::new(),
            Path::new("/home/ann/.local/bin/magic-island-server")
        ),
        r#"[Unit]
Description=Magic Island server

[Service]
ExecStart="/home/ann/.local/bin/magic-island-server"
Environment="PATH=/usr/bin"
Restart=on-failure
RestartSec=10
RestartPreventExitStatus=2

[Install]
WantedBy=default.target
"#
    );
}

#[test]
fn special_characters_of_a_path_survive_systemd() {
    for (path, line) in [
        ("/a b/x", r#"ExecStart="/a b/x""#),
        ("/50%/x", r#"ExecStart="/50%%/x""#),
        (r#"/a"b/x"#, r#"ExecStart="/a\"b/x""#),
        (r"/a\b/x", r#"ExecStart="/a\\b/x""#),
        ("/a\nb/x", r#"ExecStart="/a\nb/x""#),
    ] {
        let text = unit_text(&Fake::new(), Path::new(path));
        assert!(text.lines().any(|found| found == line), "{path}: {text}");
    }
}

#[test]
fn path_with_a_space_a_percent_and_a_colon_at_the_end_survives() {
    let mut system = Fake::new();
    system.variables.insert("PATH", "/a b:/50%:".into());
    assert_eq!(
        environment_lines(&system),
        [r#"Environment="PATH=/a b:/50%%:""#]
    );
}

#[test]
fn the_service_gets_every_set_variable_the_server_reads() {
    let mut system = Fake::new();
    for name in READ_BY_THE_SERVER {
        system.variables.insert(name, "/x".into());
    }
    system.variables.insert("CODEX_HOME", "".into());
    system.variables.insert("API_KEY", "secret".into());
    assert_eq!(
        environment_lines(&system),
        [
            "PATH",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "CLAUDE_CONFIG_DIR",
            "GROK_HOME"
        ]
        .map(|name| format!("Environment=\"{name}=/x\""))
    );
}
