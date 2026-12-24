use std::fs::{self, DirEntry};
use std::path::Path;

const REPLACED_WHILE_RUNNING: &str = " (deleted)";

pub fn running_process(matches: impl Fn(&str) -> bool) -> Option<bool> {
    running_in(Path::new("/proc"), matches)
}

fn running_in(proc: &Path, matches: impl Fn(&str) -> bool) -> Option<bool> {
    let entries = fs::read_dir(proc).ok()?;
    Some(
        entries
            .flatten()
            .filter(is_process)
            .filter_map(|process| executable_path(&process))
            .any(|path| matches(&path)),
    )
}

fn is_process(entry: &DirEntry) -> bool {
    entry
        .file_name()
        .as_encoded_bytes()
        .iter()
        .all(u8::is_ascii_digit)
}

fn executable_path(process: &DirEntry) -> Option<String> {
    let link = fs::read_link(process.path().join("exe")).ok()?;
    let path = link.to_str()?;
    let path = path.strip_suffix(REPLACED_WHILE_RUNNING).unwrap_or(path);
    Some(path.to_string())
}

#[cfg(test)]
mod tests;
