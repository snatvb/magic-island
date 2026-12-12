use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub fn find_program(
    name: &str,
    path_var: Option<OsString>,
    home: Option<OsString>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let file_name = program_file_name(name);
    for dir in std::env::split_paths(path_var.as_deref().unwrap_or_default()) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(&file_name);
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    let home = home.filter(|value| !value.is_empty())?;
    let candidate = PathBuf::from(home)
        .join(".local")
        .join("bin")
        .join(&file_name);
    exists(&candidate).then_some(candidate)
}

fn program_file_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

#[cfg(test)]
mod tests;
