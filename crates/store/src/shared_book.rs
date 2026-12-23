use std::io;
use std::path::{Path, PathBuf};

use magic_island_settings::SharedBook;

use super::{ledger_file, write_atomically};
use crate::cli::Options;

const SHARED_BOOK_FILE: &str = "shared-settings.toml";

pub fn shared_book_file(options: &Options) -> Option<PathBuf> {
    ledger_file(options).map(|ledger| ledger.with_file_name(SHARED_BOOK_FILE))
}

pub fn load_shared_book(path: &Path) -> SharedBook {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                log_line!("{SHARED_BOOK_FILE} is not read: {error}");
            }
            return SharedBook::default();
        }
    };
    SharedBook::from_toml(&text).unwrap_or_else(|| {
        log_line!("{SHARED_BOOK_FILE} is not valid, it starts over");
        SharedBook::default()
    })
}

pub fn save_shared_book(path: &Path, book: &SharedBook) -> io::Result<()> {
    let text = book.to_toml().ok_or(io::ErrorKind::InvalidData)?;
    write_atomically(path, &text)
}
