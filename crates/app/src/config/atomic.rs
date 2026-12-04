use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let temporary = temporary_sibling(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Err(error) = fs::write(&temporary, text) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

fn temporary_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("settings.toml"));
    name.push(".tmp");
    path.with_file_name(name)
}
