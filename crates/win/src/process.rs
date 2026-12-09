use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

pub fn running_process(matches: impl Fn(&str) -> bool) -> Option<bool> {
    let snapshot = Snapshot::take()?;
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).ok()?,
        ..Default::default()
    };
    unsafe { Process32FirstW(snapshot.0, &mut entry) }.ok()?;
    loop {
        if matches(&exe_name(&entry)) {
            return Some(true);
        }
        if unsafe { Process32NextW(snapshot.0, &mut entry) }.is_err() {
            return Some(false);
        }
    }
}

struct Snapshot(HANDLE);

impl Snapshot {
    fn take() -> Option<Snapshot> {
        unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .ok()
            .map(Snapshot)
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn exe_name(entry: &PROCESSENTRY32W) -> String {
    let name = &entry.szExeFile;
    let end = name
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end])
}
