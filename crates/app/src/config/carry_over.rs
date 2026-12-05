use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use crate::cli::Options;

use super::paths::{DATA_FOLDER, LEDGER_FILE, SETTINGS_FILE, data_dirs, environment};

const OLD_DATA_FOLDER: &str = "agent-island";

pub fn carry_over_old_data(options: &Options) {
    for (base, file) in data_bases_to_carry_over(options, environment) {
        if let Err(error) = carry_over(&base.join(OLD_DATA_FOLDER), &base.join(DATA_FOLDER), file) {
            log_line!("carry over {file}: {error}");
        }
    }
}

fn data_bases_to_carry_over(
    options: &Options,
    env: impl Fn(&str) -> Option<OsString>,
) -> Vec<(PathBuf, &'static str)> {
    let mut bases = Vec::new();
    if options.settings.is_some() || !data_dirs::HAS_LEGACY_FOLDER {
        return bases;
    }
    bases.extend(data_dirs::settings_base(&env).map(|base| (base, SETTINGS_FILE)));
    let default_ledger = options.ledger.is_none() && options.logs_dir.is_none();
    if default_ledger {
        bases.extend(data_dirs::ledger_base(&env).map(|base| (base, LEDGER_FILE)));
    }
    bases
}

fn carry_over(old_dir: &Path, new_dir: &Path, file: &str) -> io::Result<bool> {
    let source = old_dir.join(file);
    if !source.is_file() {
        return Ok(false);
    }
    fs::create_dir_all(new_dir)?;
    let mut target = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(new_dir.join(file))
    {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Ok(false);
        }
        Err(error) => {
            return Err(error);
        }
    };
    io::copy(&mut fs::File::open(&source)?, &mut target)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::test_support::{TempDir, env};
    use std::fs;

    #[test]
    fn carry_over_copies_an_old_file_into_a_new_folder() {
        let dir = TempDir::new("carry-copy");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("settings.toml"), "position = 5").unwrap();
        assert!(carry_over(&old, &new, "settings.toml").unwrap());
        assert_eq!(
            fs::read_to_string(new.join("settings.toml")).unwrap(),
            "position = 5"
        );
        assert!(
            old.join("settings.toml").is_file(),
            "the old file must stay, it is copied, not moved"
        );
    }

    #[test]
    fn carry_over_happens_once() {
        let dir = TempDir::new("carry-once");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("days.json"), "first").unwrap();
        assert!(carry_over(&old, &new, "days.json").unwrap());
        fs::write(new.join("days.json"), "edited in the new folder").unwrap();
        fs::write(old.join("days.json"), "second").unwrap();
        assert!(!carry_over(&old, &new, "days.json").unwrap());
        assert_eq!(
            fs::read_to_string(new.join("days.json")).unwrap(),
            "edited in the new folder"
        );
    }

    #[test]
    fn carry_over_never_overwrites_a_new_file() {
        let dir = TempDir::new("carry-keep");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("settings.toml"), "old").unwrap();
        fs::write(new.join("settings.toml"), "new").unwrap();
        assert!(!carry_over(&old, &new, "settings.toml").unwrap());
        assert_eq!(
            fs::read_to_string(new.join("settings.toml")).unwrap(),
            "new"
        );
    }

    #[test]
    fn carry_over_does_nothing_without_the_old_folder() {
        let dir = TempDir::new("carry-absent");
        let old = dir.path.join("agent-island");
        let new = dir.path.join("magic-island");
        assert!(!carry_over(&old, &new, "settings.toml").unwrap());
        assert!(
            !new.exists(),
            "no new folder is made when there is nothing to carry over"
        );
    }

    #[cfg(windows)]
    #[test]
    fn default_run_carries_over_settings_and_ledger() {
        let bases = data_bases_to_carry_over(
            &Options::default(),
            env(&[("APPDATA", "C:\\r"), ("LOCALAPPDATA", "C:\\l")]),
        );
        assert_eq!(
            bases,
            [
                (PathBuf::from("C:\\r"), "settings.toml"),
                (PathBuf::from("C:\\l"), "days.json")
            ]
        );
    }

    #[test]
    fn a_settings_flag_carries_over_nothing() {
        let options = Options {
            settings: Some(PathBuf::from("D:\\s.toml")),
            ..Options::default()
        };
        let bases = data_bases_to_carry_over(
            &options,
            env(&[("APPDATA", "C:\\r"), ("LOCALAPPDATA", "C:\\l")]),
        );
        assert!(bases.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_ledger_or_logs_flag_carries_over_only_settings() {
        for options in [
            Options {
                ledger: Some(PathBuf::from("D:\\days.json")),
                ..Options::default()
            },
            Options {
                logs_dir: Some(PathBuf::from("D:\\logs")),
                ..Options::default()
            },
        ] {
            let bases = data_bases_to_carry_over(
                &options,
                env(&[("APPDATA", "C:\\r"), ("LOCALAPPDATA", "C:\\l")]),
            );
            assert_eq!(bases, [(PathBuf::from("C:\\r"), "settings.toml")]);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_carries_nothing_over_from_the_windows_folders() {
        let bases = data_bases_to_carry_over(
            &Options::default(),
            env(&[
                ("APPDATA", "/r"),
                ("LOCALAPPDATA", "/l"),
                ("HOME", "/Users/u"),
            ]),
        );
        assert!(bases.is_empty());
    }
}
