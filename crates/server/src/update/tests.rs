use std::cell::RefCell;
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::{io, path::PathBuf};

use magic_island_settings::Settings;
use magic_island_update::{
    ALL_RELEASES_URL, HttpReply, LATEST_RELEASE_URL, REQUEST_HEADERS, UpdateProgress,
};

use super::*;
use crate::system::fake::Fake;
use crate::system::{LimitProgram, Reply, update_note};

mod interrupted;
mod refusals;
mod service;
mod told;

const TEST_KEY: &str = include_str!("../../../update/tests/fixtures/update/test.pub");
const NEW_PROGRAM: &str = include_str!("../../../update/tests/fixtures/update/sample.txt");
const SIGNATURE: &str = include_str!("../../../update/tests/fixtures/update/sample.txt.minisig");
const OLD_PROGRAM: &str = "the old program";
const RELEASES_BY_TAG: &str = "https://api.github.com/repos/snatvb/magic-island/releases/tags";
const PACKAGE_URL: &str = "https://example.test/server";
const SIGNATURE_URL: &str = "https://example.test/server.minisig";

fn next() -> Version {
    Version {
        major: current_version().major + 1,
        ..current_version()
    }
}

struct Machine {
    fake: Fake,
    version_reply: Reply,
    lost_at_restart: Option<PathBuf>,
    told_at_restarts: RefCell<Vec<Option<UpdateProgress>>>,
}

impl Machine {
    fn downloaded() -> Machine {
        let fake = Fake::new();
        fs::write(&fake.running, OLD_PROGRAM).unwrap();
        Machine {
            fake,
            version_reply: Reply {
                succeeded: true,
                output: format!("magic-island-server {}\n", next()),
                error: String::new(),
            },
            lost_at_restart: None,
            told_at_restarts: RefCell::default(),
        }
    }

    fn installed(states: &[&'static str]) -> Machine {
        let mut machine = Machine::downloaded();
        let places = machine.fake.places();
        machine.fake.write(&places.program, OLD_PROGRAM);
        machine.fake.write(&places.unit, "");
        machine.fake.answer_states(states);
        machine.fake.running = places.program;
        machine
    }

    fn files(&self) -> ProgramFiles {
        ProgramFiles::of(self.fake.running.canonicalize().unwrap())
    }

    fn program(&self) -> String {
        fs::read_to_string(&self.fake.running).unwrap()
    }

    fn calls(&self, word: &str) -> Vec<String> {
        let calls = self.fake.calls.borrow();
        let matching = calls.iter().filter(|call| call.contains(word));
        matching.cloned().collect()
    }

    fn assert_only_the_old_program(&self, case: &str) {
        assert_eq!(self.program(), OLD_PROGRAM, "{case}");
        self.assert_no_leftovers(case);
    }

    fn assert_no_leftovers(&self, case: &str) {
        let files = self.files();
        assert!(!files.staged.is_file(), "{case}: {:?}", files.staged);
        assert!(!files.previous.is_file(), "{case}: {:?}", files.previous);
    }

    fn assert_the_lock_is_held(&self) {
        assert!(claim_update(&self.files().program).is_err());
    }

    fn assert_a_whole_program_is_in_place(&self) {
        assert!([OLD_PROGRAM, NEW_PROGRAM].contains(&self.program().as_str()));
    }
}

impl System for Machine {
    fn run(&self, program: &str, arguments: &[&str]) -> io::Result<Reply> {
        self.assert_a_whole_program_is_in_place();
        let reply = self.fake.run(program, arguments)?;
        if program == "timeout" {
            self.assert_the_lock_is_held();
            assert_eq!(self.program(), OLD_PROGRAM);
            assert_eq!(fs::read_to_string(arguments[2])?, NEW_PROGRAM);
            return Ok(self.version_reply.clone());
        }
        if arguments.contains(&"restart") {
            self.assert_the_lock_is_held();
            let told = update_note(&self.fake).read();
            self.told_at_restarts.borrow_mut().push(told);
            let previous = self.files().previous;
            if self.program() == NEW_PROGRAM {
                assert_eq!(fs::read_to_string(previous)?, OLD_PROGRAM);
            }
            if let Some(lost) = &self.lost_at_restart {
                fs::remove_file(lost)?;
            }
        }
        Ok(reply)
    }

    fn pause(&self, duration: Duration) {
        self.assert_a_whole_program_is_in_place();
        self.fake.pause(duration);
    }

    fn say(&self, line: &str) {
        self.fake.say(line);
    }

    fn variable(&self, name: &str) -> Option<OsString> {
        self.fake.variable(name)
    }

    fn running_file(&self) -> io::Result<PathBuf> {
        self.fake.running_file()
    }

    fn host_name(&self) -> Option<String> {
        self.fake.host_name()
    }

    fn tailnet_address(&self) -> Option<Ipv4Addr> {
        self.fake.tailnet_address()
    }

    fn address_of(&self, machine: &str) -> Option<IpAddr> {
        self.fake.address_of(machine)
    }

    fn limit_programs(&self, settings: &Settings) -> Vec<LimitProgram> {
        self.fake.limit_programs(settings)
    }
}

type Answer = Result<(u16, String), &'static str>;

struct GitHub {
    release: Answer,
    package: Answer,
    signature: Answer,
    key: &'static str,
    asked: RefCell<Vec<String>>,
}

impl GitHub {
    fn offering(version: Version) -> GitHub {
        let name = format!("magic-island-server-{version}-linux-x64");
        GitHub::with_files(
            version,
            &[
                (&name, PACKAGE_URL),
                (&format!("{name}.minisig"), SIGNATURE_URL),
            ],
        )
    }

    fn with_files(version: Version, files: &[(&str, &str)]) -> GitHub {
        let assets: Vec<String> = files
            .iter()
            .map(|(name, url)| format!(r#"{{"name":"{name}","browser_download_url":"{url}"}}"#))
            .collect();
        let release = format!(
            r#"{{"tag_name":"v{version}","html_url":"https://example.test","assets":[{}]}}"#,
            assets.join(",")
        );
        GitHub {
            release: Ok((200, release)),
            package: Ok((200, NEW_PROGRAM.to_string())),
            signature: Ok((200, SIGNATURE.to_string())),
            key: TEST_KEY,
            asked: RefCell::default(),
        }
    }

    fn update(&self, machine: &Machine, prerelease: bool) -> Result<Report, String> {
        self.answer(machine, Wanted::Newest { prerelease })
    }

    fn update_to(&self, machine: &Machine, version: Version) -> Result<Report, String> {
        self.answer(machine, Wanted::Exactly(version))
    }

    fn answer(&self, machine: &Machine, wanted: Wanted) -> Result<Report, String> {
        let get = |url: &str, headers: &[(&str, &str)], _: Duration| {
            assert!(!machine.files().previous.is_file(), "{url}");
            let staged = fs::read_to_string(machine.files().staged);
            assert_ne!(staged.ok().as_deref(), Some(NEW_PROGRAM), "{url}");
            self.reply(url, headers)
        };
        let source = ReleaseSource {
            get: &get,
            public_key: self.key,
        };
        update_from(&source, machine, wanted)
    }

    fn reply(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpReply, String> {
        for header in headers {
            assert!(REQUEST_HEADERS.contains(header), "{header:?}");
        }
        self.asked.borrow_mut().push(url.to_string());
        let (status, body) = match url {
            LATEST_RELEASE_URL => self.release.clone()?,
            ALL_RELEASES_URL => {
                let (status, release) = self.release.clone()?;
                (status, format!("[{release}]"))
            }
            PACKAGE_URL => self.package.clone()?,
            SIGNATURE_URL => self.signature.clone()?,
            tag => {
                assert_eq!(tag, format!("{RELEASES_BY_TAG}/v{}", next()));
                self.release.clone()?
            }
        };
        Ok(HttpReply {
            status,
            body: body.into_bytes(),
        })
    }
}

#[test]
fn a_version_that_is_not_newer_is_the_latest_and_changes_nothing() {
    let older = Version {
        major: 0,
        minor: 0,
        patch: 1,
    };
    let mut no_releases = GitHub::offering(next());
    no_releases.release = Ok((404, String::new()));
    let latest = format!("{PACKAGE_VERSION} is the latest");
    let stable_only = "only stable releases were checked; to get pre-releases too: magic-island-server update --prerelease";
    for (case, github) in [
        ("older", GitHub::offering(older)),
        ("same", GitHub::offering(current_version())),
        ("none", no_releases),
    ] {
        for (prerelease, lines) in [
            (false, vec![latest.as_str(), stable_only]),
            (true, vec![latest.as_str()]),
        ] {
            let machine = Machine::installed(&["active"]);
            let report = github.update(&machine, prerelease).unwrap();
            assert_eq!(report.lines, lines, "{case}");
            assert!(!report.has_problems, "{case}");
            machine.assert_only_the_old_program(case);
            assert!(machine.calls("restart").is_empty(), "{case}");
            assert!(machine.fake.said.borrow().is_empty(), "{case}");
        }
    }
}

#[test]
fn the_channel_comes_from_the_settings_unless_the_flag_asks_for_pre_releases() {
    for (settings, prerelease, url) in [
        ("", false, LATEST_RELEASE_URL),
        ("update_channel = \"stable\"", false, LATEST_RELEASE_URL),
        ("update_channel = \"prerelease\"", false, ALL_RELEASES_URL),
        ("update_channel = \"stable\"", true, ALL_RELEASES_URL),
    ] {
        let machine = Machine::downloaded();
        machine
            .fake
            .write(&machine.fake.places().settings, settings);
        let github = GitHub::offering(current_version());
        github.update(&machine, prerelease).unwrap();
        assert_eq!(*github.asked.borrow(), [url], "{settings} {prerelease}");
    }
}

#[test]
fn broken_settings_mean_the_stable_channel_and_a_warning() {
    let machine = Machine::downloaded();
    let settings = machine.fake.places().settings;
    machine
        .fake
        .write(&settings, "update_channel = \"prerelease\"\n[[[");
    let github = GitHub::offering(next());
    let report = github.update(&machine, false).unwrap();
    assert_eq!(github.asked.borrow()[0], LATEST_RELEASE_URL);
    let warning = &report.lines[0];
    assert!(
        warning.starts_with(&format!("settings: {}: ", settings.display())),
        "{warning}"
    );
    assert!(
        warning.ends_with("fix the file or remove it; only stable releases are checked until then"),
        "{warning}"
    );
    assert_eq!(machine.program(), NEW_PROGRAM);
    assert!(!report.has_problems);
}

#[test]
fn a_program_outside_the_install_folder_updates_only_itself() {
    let mut machine = Machine::installed(&["active"]);
    let installed = machine.fake.places().program;
    let elsewhere = machine.fake.root.join("downloaded");
    machine.fake.running = elsewhere.clone();
    let report = GitHub::offering(next()).update(&machine, false).unwrap();
    assert_eq!(machine.program(), NEW_PROGRAM);
    assert_eq!(fs::read_to_string(installed).unwrap(), OLD_PROGRAM);
    assert_eq!(
        report.lines,
        [
            format!("updated from {PACKAGE_VERSION} to {}", next()),
            format!(
                "this file does not run as a service; to install it: {} install",
                elsewhere.canonicalize().unwrap().display()
            ),
        ]
    );
    assert!(!report.has_problems);
    assert!(machine.calls("systemctl").is_empty());
    machine.assert_no_leftovers("downloaded");
}

#[cfg(unix)]
#[test]
fn the_new_program_may_be_run_by_everyone_and_written_by_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let machine = Machine::downloaded();
    GitHub::offering(next()).update(&machine, false).unwrap();
    let mode = fs::metadata(&machine.fake.running).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o755);
}
