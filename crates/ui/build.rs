use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    slint_build::compile("ui/island.slint").expect("island.slint compiles");
    emit_commit();
}

fn emit_commit() {
    let manifest_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets the manifest dir"));
    let git_dir = manifest_dir.join("../../.git");
    watch_head(&git_dir);
    if let Some(commit) = short_head(&manifest_dir) {
        println!("cargo:rustc-env=MAGIC_ISLAND_COMMIT={commit}");
    }
}

fn short_head(dir: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let commit = String::from_utf8(output.stdout).ok()?;
    let commit = commit.trim();
    (!commit.is_empty()).then(|| commit.to_string())
}

fn watch_head(git_dir: &Path) {
    let head = git_dir.join("HEAD");
    println!("cargo:rerun-if-changed={}", head.display());
    let Ok(text) = fs::read_to_string(&head) else {
        return;
    };
    let Some(reference) = text.strip_prefix("ref: ") else {
        return;
    };
    let reference = git_dir.join(reference.trim());
    if reference.exists() {
        println!("cargo:rerun-if-changed={}", reference.display());
    }
}
