use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    refuse_read_only(path)?;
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

fn refuse_read_only(path: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.permissions().readonly() => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is read-only", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn temporary_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("settings.toml"));
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;

    use super::*;
    use crate::config::test_support::TempDir;

    #[test]
    fn a_read_only_target_is_refused_and_keeps_its_text() {
        let dir = TempDir::new("atomic-read-only");
        let file = dir.write("settings.toml", "kept");
        let writable = fs::metadata(&file).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&file, read_only).unwrap();
        let error = write_atomically(&file, "replaced").expect_err("a read-only file is kept");
        fs::set_permissions(&file, writable).unwrap();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&file).unwrap(), "kept");
        assert!(
            !temporary_sibling(&file).exists(),
            "no temporary file is left behind"
        );
    }
}
