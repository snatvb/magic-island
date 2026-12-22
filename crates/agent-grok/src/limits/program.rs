use std::ffi::OsString;
use std::path::{Path, PathBuf};

use magic_island_domain::agent::find_program;

const PROGRAM: &str = "grok";
const GROK_HOME_DIR: &str = ".grok";

pub fn grok_program(
    flag: Option<&Path>,
    logs_dir_flag: Option<&Path>,
    home_var: &str,
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = flag {
        return Some(path.to_path_buf());
    }
    if logs_dir_flag.is_some() {
        return None;
    }
    let home = env(home_var).filter(|value| !value.is_empty());
    locate_program(env("PATH"), home, |path| path.is_file())
}

pub fn locate_program(
    path_var: Option<OsString>,
    home: Option<OsString>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    find_program(PROGRAM, path_var, home.clone(), &exists)
        .or_else(|| grok_home_program(home.as_ref(), &exists))
}

fn grok_home_program(home: Option<&OsString>, exists: &impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let file_name = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
    let candidate = PathBuf::from(home?)
        .join(GROK_HOME_DIR)
        .join("bin")
        .join(file_name);
    exists(&candidate).then_some(candidate)
}
