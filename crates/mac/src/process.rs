use std::ffi::{CStr, c_int, c_void};

use libc::pid_t;

const PID_SLACK: usize = 64;

pub fn running_process(matches: impl Fn(&str) -> bool) -> Option<bool> {
    let pids = all_pids()?;
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    Some(
        pids.into_iter()
            .any(|pid| executable_path(pid, &mut buffer).is_some_and(&matches)),
    )
}

fn all_pids() -> Option<Vec<pid_t>> {
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let capacity = usize::try_from(count).ok()? + PID_SLACK;
    let mut pids: Vec<pid_t> = vec![0; capacity];
    let bytes = c_int::try_from(capacity * size_of::<pid_t>()).ok()?;
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast::<c_void>(), bytes) };
    pids.truncate(usize::try_from(filled).ok()?);
    Some(pids)
}

fn executable_path(pid: pid_t, buffer: &mut [u8]) -> Option<&str> {
    let length = c_int::try_from(buffer.len()).ok()?;
    let written =
        unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast::<c_void>(), length as u32) };
    if written <= 0 {
        return None;
    }
    CStr::from_bytes_until_nul(buffer).ok()?.to_str().ok()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use super::running_process;

    #[test]
    fn the_running_test_binary_is_listed() {
        let exe = std::env::current_exe().expect("the test binary has a path");
        let file_name = exe.file_name().expect("the test binary has a file name");
        let listed =
            running_process(|path| Path::new(path).file_name() == Some(OsStr::new(file_name)));
        assert_eq!(listed, Some(true));
    }
}
