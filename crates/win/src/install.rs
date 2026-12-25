use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use magic_island_update::{
    InstallError, PackageKind, ProgramSwap, UPDATED_PROGRAM_VARIABLE, UpdateFailure, UpdateHost,
    Version, supervisor_command, write_whole_file,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::core::PWSTR;

use crate::instance::claim_instance;

#[cfg(test)]
mod tests;

pub const PACKAGE_KIND: PackageKind = PackageKind::WindowsExe;

const LONGEST_PATH: usize = 32_768;

pub fn install_supported() -> bool {
    true
}

pub fn discard_leftover_update() -> bool {
    std::env::current_exe()
        .is_ok_and(|running| discard_leftovers(&ProgramSwap::for_running(&running)))
}

pub fn install_package(package: &[u8], version: Version) -> Result<(), InstallError> {
    let running = std::env::current_exe().map_err(|error| {
        InstallError::new(
            UpdateFailure::Other,
            format!("cannot find the app exe: {error}"),
        )
    })?;
    let swap = ProgramSwap::for_running(&running);
    install_over(&swap, package, &|| {
        supervisor_command(&swap.aside, &swap.running, version)
            .spawn()
            .map(drop)
    })
}

fn install_over(
    swap: &ProgramSwap,
    package: &[u8],
    start_supervisor: &dyn Fn() -> io::Result<()>,
) -> Result<(), InstallError> {
    write_whole_file(&swap.staged, package)
        .map_err(|error| {
            InstallError::new(
                UpdateFailure::Replace,
                format!("cannot write {}: {error}", swap.staged.display()),
            )
        })
        .and_then(|()| swap.hand_over(start_supervisor))
        .inspect_err(|_| {
            let _ = fs::remove_file(&swap.staged);
        })
}

fn discard_leftovers(swap: &ProgramSwap) -> bool {
    [&swap.aside, &swap.staged].map(|file| is_removed(file)) == [true, true]
}

fn is_removed(file: &Path) -> bool {
    match fs::remove_file(file) {
        Ok(()) => true,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

pub struct UpdateHandover {
    old_app: Option<OldApp>,
    swap: ProgramSwap,
    instance: String,
    program: Option<Child>,
}

impl UpdateHandover {
    pub fn new(old_app: u32, program: PathBuf, instance: String) -> Result<UpdateHandover, String> {
        let swap = ProgramSwap::for_running(&program);
        Ok(UpdateHandover {
            old_app: OldApp::find(old_app, &swap),
            swap,
            instance,
            program: None,
        })
    }
}

impl UpdateHost for UpdateHandover {
    fn old_app_is_gone(&mut self) -> bool {
        self.old_app.as_ref().is_none_or(OldApp::has_ended)
    }

    fn start_program(&mut self) -> Result<(), String> {
        let started = Command::new(&self.swap.running)
            .env_remove(UPDATED_PROGRAM_VARIABLE)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?;
        self.program = Some(started);
        Ok(())
    }

    fn program_is_running(&mut self) -> bool {
        self.program
            .as_mut()
            .is_some_and(|program| matches!(program.try_wait(), Ok(None)))
    }

    fn another_copy_runs(&mut self) -> bool {
        matches!(claim_instance(&self.instance), Ok(None))
    }

    fn put_old_program_back(&mut self) -> Result<(), String> {
        self.swap.put_back()?;
        let _ = fs::remove_file(&self.swap.staged);
        Ok(())
    }
}

struct OldApp(HANDLE);

impl OldApp {
    fn find(id: u32, swap: &ProgramSwap) -> Option<OldApp> {
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let process = OldApp(unsafe { OpenProcess(access, false, id) }.ok()?);
        let is_ours = process.program().is_none_or(|program| {
            [&swap.running, &swap.aside]
                .into_iter()
                .any(|ours| has_same_name(&program, ours))
        });
        is_ours.then_some(process)
    }

    fn has_ended(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }

    fn program(&self) -> Option<PathBuf> {
        let mut path = vec![0u16; LONGEST_PATH];
        let mut length = u32::try_from(path.len()).ok()?;
        unsafe {
            QueryFullProcessImageNameW(
                self.0,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut length,
            )
        }
        .ok()?;
        let path = path.get(..usize::try_from(length).ok()?)?;
        Some(PathBuf::from(String::from_utf16_lossy(path)))
    }
}

impl Drop for OldApp {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn has_same_name(one: &Path, other: &Path) -> bool {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    name(one) == name(other)
}
