use std::path::Path;

use super::fake_cli::TempDir;
use super::*;

#[test]
fn read_fake_limits_parses_the_fixture_file() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../agent-claude/tests/fixtures/get_usage.json");

    let windows = read_fake_limits(&path, &ClaudeLimits::new("HOME")).expect("the fixture reads");

    assert_eq!(windows, fixture_windows());
}

#[test]
fn read_fake_limits_names_a_missing_file() {
    let dir = TempDir::new("fake-missing");
    let path = dir.path.join("absent.json");

    let error =
        read_fake_limits(&path, &ClaudeLimits::new("HOME")).expect_err("the file does not exist");

    assert!(error.contains(&path.display().to_string()), "{error}");
}

#[test]
fn read_fake_limits_names_an_unparsable_file() {
    let dir = TempDir::new("fake-bad");
    let path = dir.path.join("usage.json");
    fs::write(&path, "not json").unwrap();

    let error =
        read_fake_limits(&path, &ClaudeLimits::new("HOME")).expect_err("not json does not parse");

    assert!(error.contains(&path.display().to_string()), "{error}");
}
