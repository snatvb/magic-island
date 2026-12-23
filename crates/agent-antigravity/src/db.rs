use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use rusqlite::ffi;
use rusqlite::{Connection, OpenFlags};

use crate::layout::{shm_path, wal_path};

const BUSY_TIMEOUT: Duration = Duration::from_secs(1);
const HEADER_BYTES: usize = 20;
const WAL_VERSION_OFFSET: usize = 18;
const WAL_VERSION: u8 = 2;

pub fn open(db: &Path) -> rusqlite::Result<Connection> {
    if is_wal_without_shm(db) {
        if wal_has_content(db) {
            return Err(unable_to_open());
        }
        return open_immutable(db);
    }
    open_read_only(db)
}

fn open_read_only(db: &Path) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

fn open_immutable(db: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        immutable_uri(db),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI,
    )
}

fn unable_to_open() -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        ffi::Error::new(ffi::SQLITE_CANTOPEN),
        Some("unable to open database file".to_string()),
    )
}

fn is_wal_without_shm(db: &Path) -> bool {
    !shm_path(db).exists() && is_wal_database(db)
}

fn is_wal_database(db: &Path) -> bool {
    let mut header = [0_u8; HEADER_BYTES];
    let read = File::open(db).and_then(|mut file| file.read_exact(&mut header));
    read.is_ok()
        && header[WAL_VERSION_OFFSET] == WAL_VERSION
        && header[WAL_VERSION_OFFSET + 1] == WAL_VERSION
}

fn wal_has_content(db: &Path) -> bool {
    fs::metadata(wal_path(db)).is_ok_and(|metadata| metadata.len() > 0)
}

pub fn immutable_uri(db: &Path) -> String {
    let text = db.to_string_lossy().replace('\\', "/");
    let rooted = if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    };
    format!("file://{}?immutable=1", percent_encode(&rooted))
}

fn percent_encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if is_plain_path_byte(byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn is_plain_path_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':')
}

#[cfg(test)]
mod tests;
