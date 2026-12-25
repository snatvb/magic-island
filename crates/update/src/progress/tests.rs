use serde_json::json;

use super::{UpdateFailure, UpdateProgress, UpdateStep};
use crate::Version;

fn progress(step: UpdateStep) -> UpdateProgress {
    UpdateProgress {
        version: Version::parse("0.14.1").unwrap(),
        step,
    }
}

#[test]
fn every_step_and_failure_comes_back_as_it_was_told() {
    let failed = UpdateFailure::ALL.map(UpdateStep::Failed);
    let steps = [UpdateStep::Downloading, UpdateStep::Installing];
    for step in steps.into_iter().chain(failed) {
        let told = progress(step);
        assert_eq!(UpdateProgress::of_json(&told.to_json()), Some(told));
    }
}

#[test]
fn the_words_other_versions_read_do_not_change() {
    let failed = progress(UpdateStep::Failed(UpdateFailure::DidNotStart)).to_json();
    let expected = json!({"version": "0.14.1", "step": "failed", "failure": "did_not_start"});
    assert_eq!(failed, expected);
    let installing = progress(UpdateStep::Installing).to_json();
    assert_eq!(
        installing,
        json!({"version": "0.14.1", "step": "installing"})
    );
}

#[test]
fn what_a_newer_version_says_is_read_as_far_as_it_is_known() {
    let other = Some(progress(UpdateStep::Failed(UpdateFailure::Other)));
    for (value, read) in [
        (
            json!({"version": "0.14.1", "step": "failed", "failure": "eclipse"}),
            other,
        ),
        (json!({"version": "0.14.1", "step": "failed"}), other),
        (
            json!({"version": "0.14.1", "step": "downloading", "percent": 5}),
            Some(progress(UpdateStep::Downloading)),
        ),
        (json!({"version": "0.14.1", "step": "dreaming"}), None),
        (json!({"version": "newest", "step": "installing"}), None),
        (json!({"step": "installing"}), None),
        (json!("installing"), None),
        (json!(null), None),
    ] {
        assert_eq!(UpdateProgress::of_json(&value), read, "{value}");
    }
}
