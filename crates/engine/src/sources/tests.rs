use chrono::Utc;
use magic_island_store::cli::Options;

use super::clock_from_options;

#[test]
fn a_fixed_now_makes_the_clock_repeat_that_instant() {
    let at = chrono::DateTime::parse_from_rfc3339("2026-11-25T06:20:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let options = Options {
        now: Some(at),
        ..Options::default()
    };
    let clock = clock_from_options(&options);
    assert_eq!(clock(), at);
    assert_eq!(clock(), at);
}
