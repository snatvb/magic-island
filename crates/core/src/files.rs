use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct ModifiedFile {
    pub modified: SystemTime,
    pub path: PathBuf,
}

pub fn modified_since(
    root: &Path,
    since: SystemTime,
    extension: &str,
) -> io::Result<Vec<ModifiedFile>> {
    let mut directories = vec![root.to_path_buf()];
    let mut files: Vec<ModifiedFile> = Vec::new();

    while let Some(directory) = directories.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if directory == root => return Err(error),
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push(entry.path());
            } else if let Some(file) = modified_file(&entry, extension, since) {
                files.push(file);
            }
        }
    }

    files.sort_by(|a, b| {
        a.modified
            .cmp(&b.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    Ok(files)
}

fn modified_file(entry: &fs::DirEntry, extension: &str, since: SystemTime) -> Option<ModifiedFile> {
    let path = entry.path();
    if path.extension() != Some(OsStr::new(extension)) {
        return None;
    }
    let modified = entry.metadata().and_then(|meta| meta.modified()).ok()?;
    (modified >= since).then_some(ModifiedFile { modified, path })
}

#[cfg(test)]
mod tests;
