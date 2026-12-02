use std::io;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::PCWSTR;

pub struct InstanceGuard {
    handle: HANDLE,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub fn claim_instance(name: &str) -> io::Result<Option<InstanceGuard>> {
    let name_buffer = wide(name);
    unsafe {
        match CreateMutexW(None, false, PCWSTR(name_buffer.as_ptr())) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(handle);
                    Ok(None)
                } else {
                    Ok(Some(InstanceGuard { handle }))
                }
            }
            Err(error) => Err(io::Error::from_raw_os_error(error.code().0)),
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::claim_instance;

    fn test_name(case: &str) -> String {
        format!("Local\\agent-island-test-{}-{case}", std::process::id())
    }

    #[test]
    fn a_first_claim_is_granted() {
        let name = test_name("first");
        assert!(claim_instance(&name).unwrap().is_some());
    }

    #[test]
    fn a_second_claim_while_the_first_lives_is_refused() {
        let name = test_name("held");
        let first = claim_instance(&name)
            .unwrap()
            .expect("the first claim is granted");
        assert!(claim_instance(&name).unwrap().is_none());
        drop(first);
    }

    #[test]
    fn a_claim_after_the_guard_is_dropped_is_granted() {
        let name = test_name("reclaim");
        let first = claim_instance(&name)
            .unwrap()
            .expect("the first claim is granted");
        drop(first);
        assert!(claim_instance(&name).unwrap().is_some());
    }
}
