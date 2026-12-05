use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use magic_island_core::update::{ExeSwap, PackageKind, Version};

pub const PACKAGE_KIND: PackageKind = PackageKind::WindowsExe;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const POWERSHELL: &str = "powershell.exe";
const RESTART_SCRIPT: &str = "Wait-Process -Id $env:MAGIC_ISLAND_PID -ErrorAction SilentlyContinue; Start-Process -FilePath $env:MAGIC_ISLAND_EXE";

pub fn install_supported() -> bool {
    true
}

pub fn discard_leftover_update() {
    if let Ok(running) = std::env::current_exe() {
        let _ = fs::remove_file(ExeSwap::for_running(&running).aside);
    }
}

pub fn install_package(package: &[u8], _version: Version) -> Result<(), String> {
    let running =
        std::env::current_exe().map_err(|error| format!("cannot find the app exe: {error}"))?;
    let swap = ExeSwap::for_running(&running);
    fs::write(&swap.staged, package)
        .map_err(|error| format!("cannot write {}: {error}", swap.staged.display()))?;
    let outcome = put_new_exe_in_place(&swap).and_then(|()| restart_after_exit(&swap));
    if outcome.is_err() {
        let _ = fs::remove_file(&swap.staged);
    }
    outcome
}

fn put_new_exe_in_place(swap: &ExeSwap) -> Result<(), String> {
    let [(running, aside), (staged, _)] = swap.renames();
    fs::rename(running, aside)
        .map_err(|error| format!("cannot move {}: {error}", running.display()))?;
    if let Err(error) = fs::rename(staged, running) {
        let _ = fs::rename(aside, running);
        return Err(format!("cannot move {}: {error}", staged.display()));
    }
    Ok(())
}

fn restart_after_exit(swap: &ExeSwap) -> Result<(), String> {
    match start_restart_helper(&swap.running) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::rename(&swap.running, &swap.staged);
            let _ = fs::rename(&swap.aside, &swap.running);
            Err(format!("cannot start the new exe: {error}"))
        }
    }
}

fn start_restart_helper(exe: &Path) -> io::Result<()> {
    Command::new(POWERSHELL)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            RESTART_SCRIPT,
        ])
        .env("MAGIC_ISLAND_PID", std::process::id().to_string())
        .env("MAGIC_ISLAND_EXE", exe)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}
