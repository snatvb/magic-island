use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const CURSOR_KEY_FILE: &str = "cursor-api-key";

pub fn cursor_key_file(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name(CURSOR_KEY_FILE)
}

pub fn usable_cursor_key(text: &str) -> Option<&str> {
    let key = text.trim();
    let printable = key.chars().all(|character| character.is_ascii_graphic());
    (printable && !key.is_empty()).then_some(key)
}

pub fn load_cursor_key(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    usable_cursor_key(&text).map(str::to_string)
}

pub fn save_cursor_key(path: &Path, key: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    remove_if_present(&temporary)?;
    write_new_private(&temporary, key)
        .and_then(|()| fs::rename(&temporary, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
}

pub fn remove_cursor_key(path: &Path) -> io::Result<()> {
    remove_if_present(path)
}

fn write_new_private(path: &Path, text: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    only_for_the_owner(&mut options);
    options.open(path)?.write_all(text.as_bytes())
}

#[cfg(unix)]
fn only_for_the_owner(options: &mut OpenOptions) {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600);
}

// On Windows the file inherits the access list of the user's own profile folder.
#[cfg(not(unix))]
fn only_for_the_owner(_options: &mut OpenOptions) {}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn a_saved_key_is_read_back_replaced_and_removed() {
        let dir = TempDir::new("cursor-key");
        let settings = dir.write("settings.toml", "");
        let file = cursor_key_file(&settings);
        assert_eq!(load_cursor_key(&file), None);
        for key in ["first", "second"] {
            save_cursor_key(&file, key).unwrap();
            assert_eq!(load_cursor_key(&file).as_deref(), Some(key));
        }
        remove_cursor_key(&file).unwrap();
        assert_eq!(load_cursor_key(&file), None);
        remove_cursor_key(&file).expect("removing a missing key is not an error");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_the_key_file() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new("cursor-key-mode");
        let file = cursor_key_file(&dir.write("settings.toml", ""));
        save_cursor_key(&file, "secret").unwrap();
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_key_that_would_break_a_header_is_not_usable() {
        let rows = [
            (" crsr_1 \n", Some("crsr_1")),
            ("", None),
            ("  ", None),
            ("one two", None),
            ("one\r\nHost: evil", None),
            ("ключ", None),
        ];
        for (text, usable) in rows {
            assert_eq!(usable_cursor_key(text), usable, "{text:?}");
        }
    }
}
