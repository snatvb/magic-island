use std::cell::RefCell;
use std::path::{Path, PathBuf};

use super::*;

#[derive(Default)]
struct FakeSink {
    os: Option<String>,
    copy_error: Option<String>,
    opened: RefCell<Vec<String>>,
    revealed: RefCell<Vec<PathBuf>>,
    copied: RefCell<Vec<String>>,
}

impl AboutSink for FakeSink {
    fn open_url(&self, url: &str) -> Result<(), String> {
        self.opened.borrow_mut().push(url.to_string());
        Ok(())
    }

    fn reveal_file(&self, path: &Path) -> Result<(), String> {
        self.revealed.borrow_mut().push(path.to_path_buf());
        Ok(())
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        self.copied.borrow_mut().push(text.to_string());
        match &self.copy_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn os_version(&self) -> Option<String> {
        self.os.clone()
    }
}

#[test]
fn version_line_names_the_build_only_when_known() {
    let cases = [
        (Some("a3bee68"), "Version 0.1.0 · build a3bee68"),
        (None, "Version 0.1.0"),
    ];
    for (commit, expected) in cases {
        assert_eq!(version_line("0.1.0", commit), expected);
    }
}

#[test]
fn version_info_lists_the_build_and_the_system_when_known() {
    let cases = [
        (
            Some("a3bee68"),
            Some("macOS 26.0"),
            "Magic Island 0.1.0 (build a3bee68), macOS 26.0 arm64",
        ),
        (
            None,
            Some("macOS 26.0"),
            "Magic Island 0.1.0, macOS 26.0 arm64",
        ),
        (
            Some("a3bee68"),
            None,
            "Magic Island 0.1.0 (build a3bee68), arm64",
        ),
        (None, None, "Magic Island 0.1.0, arm64"),
    ];
    for (commit, os, expected) in cases {
        assert_eq!(version_info("0.1.0", commit, os, "arm64"), expected);
    }
}

#[test]
fn arch_label_writes_apple_silicon_as_arm64() {
    let cases = [("aarch64", "arm64"), ("x86_64", "x86_64")];
    for (arch, expected) in cases {
        assert_eq!(arch_label(arch), expected);
    }
}

#[test]
fn each_link_opens_its_own_url() {
    let cases = [
        (
            AboutLink::Repository,
            "https://github.com/snatvb/magic-island",
        ),
        (
            AboutLink::Issues,
            "https://github.com/snatvb/magic-island/issues/new",
        ),
        (AboutLink::Rust, "https://www.rust-lang.org"),
        (AboutLink::Slint, "https://slint.dev"),
    ];
    for (link, expected) in cases {
        let sink = FakeSink::default();
        open_link(link, &sink);
        assert_eq!(*sink.opened.borrow(), [expected]);
    }
}

#[test]
fn show_log_reveals_the_log_file_and_nothing_without_one() {
    let sink = FakeSink::default();
    show_log(
        Some(Path::new("/Users/me/Library/Logs/magic-island.log")),
        &sink,
    );
    assert_eq!(
        *sink.revealed.borrow(),
        [PathBuf::from("/Users/me/Library/Logs/magic-island.log")]
    );
    show_log(None, &sink);
    assert_eq!(sink.revealed.borrow().len(), 1);
}

#[test]
fn copy_version_copies_the_version_info_with_the_system() {
    let sink = FakeSink {
        os: Some("macOS 26.0".to_string()),
        ..Default::default()
    };
    assert!(copy_version(&sink));
    let copied = sink.copied.borrow();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].starts_with(&format!("Magic Island {VERSION}")));
    let arch = arch_label(std::env::consts::ARCH);
    assert!(copied[0].ends_with(&format!("macOS 26.0 {arch}")));
}

#[test]
fn a_failed_copy_is_not_reported_as_copied() {
    let sink = FakeSink {
        copy_error: Some("the pasteboard refused the text".to_string()),
        ..Default::default()
    };
    assert!(!copy_version(&sink));
}
