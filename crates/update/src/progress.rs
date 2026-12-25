use std::fmt;

use serde_json::{Value, json};

use crate::Version;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateProgress {
    pub version: Version,
    pub step: UpdateStep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateStep {
    Downloading,
    Installing,
    Failed(UpdateFailure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateFailure {
    NotPublished,
    NoFile,
    Download,
    Signature,
    Replace,
    DidNotStart,
    NoAnswer,
    Other,
}

impl UpdateFailure {
    pub const ALL: [UpdateFailure; 8] = [
        UpdateFailure::NotPublished,
        UpdateFailure::NoFile,
        UpdateFailure::Download,
        UpdateFailure::Signature,
        UpdateFailure::Replace,
        UpdateFailure::DidNotStart,
        UpdateFailure::NoAnswer,
        UpdateFailure::Other,
    ];

    fn word(self) -> &'static str {
        match self {
            UpdateFailure::NotPublished => "not_published",
            UpdateFailure::NoFile => "no_file",
            UpdateFailure::Download => "download",
            UpdateFailure::Signature => "signature",
            UpdateFailure::Replace => "replace",
            UpdateFailure::DidNotStart => "did_not_start",
            UpdateFailure::NoAnswer => "no_answer",
            UpdateFailure::Other => "other",
        }
    }

    fn of_word(word: &str) -> UpdateFailure {
        let known = UpdateFailure::ALL.into_iter();
        let mut matching = known.filter(|failure| failure.word() == word);
        matching.next().unwrap_or(UpdateFailure::Other)
    }
}

impl fmt::Display for UpdateFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            UpdateFailure::NotPublished => "it is not published",
            UpdateFailure::NoFile => "it has no file for that system",
            UpdateFailure::Download => "it cannot be downloaded",
            UpdateFailure::Signature => "its signature is wrong",
            UpdateFailure::Replace => "the program cannot be replaced",
            UpdateFailure::DidNotStart => "it did not start, the version before is back",
            UpdateFailure::NoAnswer => "no answer",
            UpdateFailure::Other => "see the log there",
        })
    }
}

impl UpdateProgress {
    pub fn to_json(self) -> Value {
        let version = self.version.to_string();
        match self.step {
            UpdateStep::Downloading => json!({"version": version, "step": "downloading"}),
            UpdateStep::Installing => json!({"version": version, "step": "installing"}),
            UpdateStep::Failed(failure) => {
                json!({"version": version, "step": "failed", "failure": failure.word()})
            }
        }
    }

    pub fn of_json(value: &Value) -> Option<UpdateProgress> {
        let step = match value["step"].as_str()? {
            "downloading" => UpdateStep::Downloading,
            "installing" => UpdateStep::Installing,
            "failed" => {
                let word = value["failure"].as_str().unwrap_or_default();
                UpdateStep::Failed(UpdateFailure::of_word(word))
            }
            _ => return None,
        };
        Some(UpdateProgress {
            version: Version::parse(value["version"].as_str()?)?,
            step,
        })
    }
}
