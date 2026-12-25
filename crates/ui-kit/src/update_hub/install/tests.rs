use std::cell::{Cell, RefCell};
use std::fs;

use super::*;

const TEST_KEY: &str = include_str!("../../../../update/tests/fixtures/update/test.pub");
const PACKAGE: &str = include_str!("../../../../update/tests/fixtures/update/sample.txt");
const SIGNATURE: &str = include_str!("../../../../update/tests/fixtures/update/sample.txt.minisig");
const VERSION: Version = Version {
    major: 0,
    minor: 99,
    patch: 0,
};

pub(in crate::update_hub) struct Folder(pub PathBuf);

impl Folder {
    pub(in crate::update_hub) fn new(case: &str) -> Folder {
        let name = format!("magic-island-hub-{case}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    pub(in crate::update_hub) fn note_file(&self) -> PathBuf {
        self.0.join("update.json")
    }

    fn note(&self) -> UpdateNote {
        UpdateNote::in_file(Some(self.note_file()))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

type Answer = Result<(u16, String), String>;

fn answer(status: u16, body: &str) -> Answer {
    Ok((status, body.to_string()))
}

fn release_json(tag: &str, files: &[&str]) -> String {
    let assets: Vec<String> = files
        .iter()
        .map(|name| {
            let url = if name.ends_with(".minisig") {
                "https://example.test/signature"
            } else {
                "https://example.test/package"
            };
            format!("{{\"name\":\"{name}\",\"browser_download_url\":\"{url}\"}}")
        })
        .collect();
    let assets = assets.join(",");
    format!("{{\"tag_name\":\"{tag}\",\"html_url\":\"\",\"assets\":[{assets}]}}")
}

struct Site {
    release: Answer,
    package: Answer,
    signature: Answer,
}

impl Site {
    fn good() -> Site {
        let package = platform::PACKAGE_KIND.file_name(VERSION);
        let signature = format!("{package}.minisig");
        Site {
            release: answer(200, &release_json("v0.99.0", &[&package, &signature])),
            package: answer(200, PACKAGE),
            signature: answer(200, SIGNATURE),
        }
    }

    fn get(&self, url: &str) -> Result<HttpReply, String> {
        let answer = match url {
            "https://api.github.com/repos/snatvb/magic-island/releases/tags/v0.99.0" => {
                &self.release
            }
            "https://example.test/package" => &self.package,
            "https://example.test/signature" => &self.signature,
            other => panic!("nobody asks for {other}"),
        };
        let (status, body) = answer.clone()?;
        Ok(HttpReply {
            status,
            body: body.into_bytes(),
        })
    }
}

fn install_from(
    site: Site,
    note: UpdateNote,
    replace_program: &Replace,
) -> Result<(), InstallError> {
    let get: Box<Get> = Box::new(move |url, _, _| site.get(url));
    let installer = Installer {
        get: &*get,
        public_key: TEST_KEY,
        replace_program,
        note,
    };
    installer.install(Wanted::Tagged(VERSION), &|_| {})
}

#[test]
fn the_note_says_installing_before_the_files_change_and_stays_for_the_supervisor() {
    let folder = Folder::new("install-good");
    let note = folder.note();
    let replaced = Cell::new(false);
    let replace = |package: &[u8], version: Version| {
        assert_eq!(package, PACKAGE.as_bytes());
        assert_eq!(version, VERSION);
        assert_eq!(note.read(), Some(installing(VERSION)));
        replaced.set(true);
        Ok(())
    };
    install_from(Site::good(), note.clone(), &replace).unwrap();
    assert!(replaced.get());
    assert_eq!(note.read(), Some(installing(VERSION)));
}

#[test]
fn a_note_that_cannot_be_written_does_not_stop_the_update() {
    let replaced = Cell::new(false);
    let replace = |_: &[u8], _: Version| {
        replaced.set(true);
        Ok(())
    };
    install_from(Site::good(), UpdateNote::default(), &replace).unwrap();
    assert!(replaced.get());
}

#[test]
fn files_that_cannot_be_replaced_leave_no_note() {
    let folder = Folder::new("install-files");
    let refused = InstallError::new(UpdateFailure::Replace, "cannot write C:\\x");
    let outcome = install_from(Site::good(), folder.note(), &|_, _| Err(refused.clone()));
    assert_eq!(outcome, Err(refused));
    assert_eq!(folder.note().read(), None);
}

#[test]
fn a_release_that_cannot_be_installed_names_why_and_changes_nothing() {
    let package = platform::PACKAGE_KIND.file_name(VERSION);
    let released = |tag: &str, files: &[&str]| answer(200, &release_json(tag, files));
    type Change<'a> = &'a dyn Fn(&mut Site);
    let cases: [(Change, UpdateFailure, &str); 11] = [
        (
            &|site| site.release = answer(404, ""),
            UpdateFailure::NotPublished,
            "0.99.0 is not published",
        ),
        (
            &|site| site.release = released("v0.98.0", &[]),
            UpdateFailure::NotPublished,
            "0.99.0 is not published",
        ),
        (
            &|site| site.release = Err("offline".to_string()),
            UpdateFailure::Download,
            "cannot reach GitHub: offline",
        ),
        (
            &|site| site.release = answer(403, ""),
            UpdateFailure::Download,
            "GitHub answered HTTP 403",
        ),
        (
            &|site| site.release = answer(200, "[]"),
            UpdateFailure::Other,
            "release cannot be read",
        ),
        (
            &|site| site.release = released("v0.99.0", &["other"]),
            UpdateFailure::NoFile,
            "the release has no file for this platform",
        ),
        (
            &|site| site.release = released("v0.99.0", &[&package]),
            UpdateFailure::Signature,
            SIGNATURE_FAILED,
        ),
        (
            &|site| site.package = answer(200, "another file"),
            UpdateFailure::Signature,
            SIGNATURE_FAILED,
        ),
        (
            &|site| site.package = Err("offline".to_string()),
            UpdateFailure::Download,
            "download failed: offline",
        ),
        (
            &|site| site.signature = answer(500, ""),
            UpdateFailure::Download,
            "download failed: https://example.test/signature answered HTTP 500",
        ),
        (
            &|site| site.signature = answer(200, "garbage"),
            UpdateFailure::Signature,
            SIGNATURE_FAILED,
        ),
    ];
    let folder = Folder::new("install-refused");
    for (change, failure, reason) in cases {
        let mut site = Site::good();
        change(&mut site);
        let replace = |_: &[u8], _: Version| panic!("nothing is replaced");
        let error = install_from(site, folder.note(), &replace).unwrap_err();
        assert_eq!(error.failure, failure, "{reason}");
        assert!(error.reason.starts_with(reason), "{error:?}");
        assert_eq!(folder.note().read(), None, "{reason}");
    }
}

#[test]
fn the_new_version_proves_itself_after_fifteen_seconds_and_then_sweeps_until_nothing_is_left() {
    let folder = Folder::new("first-minute");
    let note = folder.note();
    note.write(installing(VERSION)).unwrap();
    let sweeps = RefCell::new(0);
    let sweep = || {
        *sweeps.borrow_mut() += 1;
        *sweeps.borrow() == 2
    };
    let start = Instant::now();
    let mut first_minute = FirstMinute::default();
    let cases = [
        (0, true, 0),
        (14_999, true, 0),
        (15_000, false, 1),
        (16_000, false, 2),
        (17_000, false, 2),
    ];
    for (milliseconds, is_noted, swept) in cases {
        let now = start + Duration::from_millis(milliseconds);
        first_minute.tick(now, &note, VERSION, &sweep);
        assert_eq!(note.read().is_some(), is_noted, "{milliseconds}");
        assert_eq!(*sweeps.borrow(), swept, "{milliseconds}");
    }
}

#[test]
fn an_update_without_a_note_is_swept_at_the_start_and_given_up_after_a_minute() {
    let sweeps = Cell::new(0);
    let sweep = || {
        sweeps.set(sweeps.get() + 1);
        false
    };
    let start = Instant::now();
    let mut first_minute = FirstMinute::default();
    for (seconds, swept) in [(0, 1), (60, 2), (61, 2)] {
        let now = start + Duration::from_secs(seconds);
        first_minute.tick(now, &UpdateNote::default(), VERSION, &sweep);
        assert_eq!(sweeps.get(), swept, "{seconds}");
    }
}

#[test]
fn a_failure_told_by_the_note_reads_as_what_happened() {
    let running = Version {
        minor: 98,
        ..VERSION
    };
    let cases = [
        (
            UpdateFailure::DidNotStart,
            "0.99.0 did not start, 0.98.0 is back",
        ),
        (UpdateFailure::Replace, "0.99.0 could not be installed"),
        (UpdateFailure::Other, "0.99.0 could not be installed"),
    ];
    for (failure, text) in cases {
        let told = UpdateProgress {
            version: VERSION,
            step: UpdateStep::Failed(failure),
        };
        assert_eq!(failure_text(told, running), text);
    }
}
