use std::path::{Path, PathBuf};

use super::*;
use crate::UpdateFailure;

pub(crate) struct Folder(PathBuf);

impl Folder {
    pub(crate) fn new(case: &str) -> Folder {
        let name = format!("magic-island-update-{case}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn note(&self) -> UpdateNote {
        UpdateNote::in_file(Some(self.0.join("update.json")))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn failed(text: &str, failure: UpdateFailure) -> UpdateProgress {
    UpdateProgress {
        version: version(text),
        step: UpdateStep::Failed(failure),
    }
}

#[test]
fn a_note_is_read_as_it_was_written_and_the_next_one_replaces_it() {
    let folder = Folder::new("note-round");
    let note = UpdateNote::in_file(Some(folder.path().join("Данные 1").join("update.json")));
    let told = [
        installing(version("0.14.1")),
        failed("0.14.1", UpdateFailure::DidNotStart),
    ];
    for progress in told {
        note.write(progress).unwrap();
        assert_eq!(note.read(), Some(progress));
    }
    let files = fs::read_dir(folder.path().join("Данные 1")).unwrap();
    assert_eq!(files.count(), 1, "no temporary file is left behind");
    note.remove().unwrap();
    assert_eq!(note.read(), None);
    note.remove().expect("there is nothing to remove any more");
}

#[test]
fn a_note_that_cannot_be_read_is_no_note() {
    let folder = Folder::new("note-unreadable");
    for text in [
        "",
        "{",
        "null",
        "{\"version\":\"0.14.1\",\"step\":\"dreaming\"}",
    ] {
        fs::write(folder.path().join("update.json"), text).unwrap();
        assert_eq!(folder.note().read(), None, "{text}");
        assert!(!folder.note().may_say_installing(), "{text}");
    }
}

#[test]
fn a_note_without_a_place_cannot_be_written() {
    let folder = Folder::new("note-no-place");
    fs::write(folder.path().join("file"), "").unwrap();
    let under_a_file = folder.path().join("file").join("update.json");
    for note in [
        UpdateNote::default(),
        UpdateNote::in_file(Some(under_a_file)),
    ] {
        assert!(note.write(installing(version("0.14.1"))).is_err());
        assert_eq!(note.read(), None);
    }
}

#[test]
fn a_version_proves_only_itself_and_only_while_the_note_says_installing() {
    let running = version("0.14.1");
    let cases = [
        (installing(running), true),
        (installing(version("0.14.2")), false),
        (installing(version("0.14.0")), false),
        (failed("0.14.1", UpdateFailure::Replace), false),
    ];
    let folder = Folder::new("note-prove");
    for (told, is_removed) in cases {
        folder.note().write(told).unwrap();
        folder.note().prove(running).unwrap();
        let expected = (!is_removed).then_some(told);
        assert_eq!(folder.note().read(), expected);
    }
}

#[test]
fn a_note_that_is_held_by_another_program_is_not_a_proof_yet() {
    let folder = Folder::new("note-held");
    fs::create_dir(folder.path().join("update.json")).unwrap();
    assert!(folder.note().prove(version("0.14.1")).is_err());
}

#[test]
fn the_start_tells_a_failure_of_a_newer_version_and_drops_what_is_outdated() {
    let newer = failed("0.14.2", UpdateFailure::DidNotStart);
    let cases = [
        (newer, Some(newer), Some(newer)),
        (failed("0.14.1", UpdateFailure::DidNotStart), None, None),
        (failed("0.14.0", UpdateFailure::Replace), None, None),
        (installing(version("0.14.0")), None, None),
        (
            installing(version("0.14.1")),
            None,
            Some(installing(version("0.14.1"))),
        ),
        (
            installing(version("0.14.2")),
            None,
            Some(installing(version("0.14.2"))),
        ),
    ];
    let folder = Folder::new("note-start");
    for (written, told, left) in cases {
        folder.note().write(written).unwrap();
        let found = folder.note().failure_at_start(version("0.14.1"));
        assert_eq!((found, folder.note().read()), (told, left), "{written:?}");
    }
}
